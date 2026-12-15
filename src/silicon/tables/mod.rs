//! 四种激光台共用 WP24 的能量、位置索引、写回与休眠。
use super::*;
use table_base::RESERVED_TABLES as IDS;
mod logic;

pub const CELL: &str = "buildcraftcompat:test_cell";
static KEYS: OnceLock<Vec<BlockKey>> = OnceLock::new();
static CHARGE: Layout = Layout {
    slots: 1,
    handlers: &[HandlerSpec { name:"charge",first:0,slots:1,access:Access::Both,parts:&PARTS,limit:1,filter:None }],
};
pub(super) fn registered(block:BlockKey)->bool { KEYS.get().is_some_and(|v|v.contains(&block)) }
pub(super) fn kind(host:&dyn Host,level:LevelRef,pos:Pos)->Option<usize>{
    let block=level.block_state(host,pos)?.block();
    KEYS.get()?.iter().position(|k|*k==block)
}
#[derive(Clone,Default)]
pub(super) struct Machine { kind:usize }
impl Machine {
    pub(super) fn save(&self,_:&dyn Host,_:&mut Compound){}
}
pub(super) fn load(kind:usize,nbt:&Compound)->TableRuntime{
    let mut r=TableRuntime::new();
    r.other=Some(Machine{kind});
    r.base=LaserTableBase::from_power(util::long(nbt,"power"));
    r.inventory_dirty=true;
    r.nbt_states_dirty=false;
    r
}
pub(super) fn open(_host:&mut dyn ServerHost,_level:LevelRef,_pos:Pos,_r:&TableRuntime){}
fn charge(host:&mut dyn ServerHost,level:LevelRef,pos:Pos,r:&mut TableRuntime){
    let place=ItemPlace::BlockEntity{level,pos,slot:0,side:None};
    let Some(cell)=place.capability(host,&ITEM_ENERGY) else {r.base.set_target(0);return};
    let capacity=cell.capacity(host);
    let stored=cell.amount(host);
    let need=logic::demand(capacity,stored);
    r.base.set_target(need);
    let offer=logic::available(r.base.power.min(need));
    if offer>0 {
        let accepted=host.transaction(|h,tx|{
            let got=cell.insert(h,tx,offer);
            if got>offer || got==0 {Err(())} else {Ok(got)}
        }).unwrap_or(0);
        let spent=i64::from(accepted)*logic::COST;
        r.base.power-=spent;
        r.base.set_target(need-spent);
        r.nbt_power_dirty|=spent>0;
    }
}
pub(super) fn tick(host:&mut dyn ServerHost,level:LevelRef,pos:Pos,r:&mut TableRuntime,_open:bool)->TableOutcome{
    let Some(entity)=host.block_entity(level,pos) else{return TableOutcome::Gone};
    if r.inventory_dirty {
        if entity.item_slot(host,0).is_err(){return TableOutcome::Active}
        r.inventory_dirty=false;
    }
    let old=r.base.power;
    charge(host,level,pos,r);
    r.base.tick();
    r.nbt_power_dirty|=r.base.power!=old;
    if r.nbt_power_dirty||r.nbt_states_dirty {
        r.nbt_write_timer+=1;
        if r.base.target==0||r.nbt_write_timer>=NBT_SAVE_TICKS||r.nbt_force{
            write_table_nbt(host,level,pos,r);
        }
    }
    if r.base.target>0||r.nbt_power_dirty||r.nbt_states_dirty{TableOutcome::Active}else{TableOutcome::Idle}
}

struct Entity(usize);
#[mod_api::horizon_part]
impl BlockPart for Entity {
    fn contents_changed(&self,host:&mut dyn ServerHost,event:&mut ContentsChangedEvent){
        TableEntity.contents_changed(host,event);
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self,side:HostSide<'_>,event:&mut BlockEntityOnLoadEvent){
        let HostSide::Server(host)=side else{return};
        let (Some(level),Some(pos))=(event.entity.level(host),event.entity.position(host)) else{return};
        let Some(name)=level.dimension().id(host) else{return};
        let Some(nbt)=event.entity.data(host) else{return};
        let runtime=load(self.0,&nbt);
        if let Some(lasers)=LASERS.lock().unwrap().get_mut(&name){lasers.changed(pos)}
        let mut map=TABLES.lock().unwrap();
        let entry=map.entry(name).or_default();
        entry.tables.insert(pos,runtime);
        entry.active.insert(pos);
    }
}
pub(super) fn register(r:&mut dyn Registrar)->Result<(),String>{
    // 仅带显式测试组件的转换器物品提供测试电池。普通转换器不受影响。
    r.item_capability(&ITEM_ENERGY,crate::compat::BLOCK,|host,place|{
        crate::core::data::component(&place.stack(host)?,CELL)?;
        Some(Box::new(ItemComponentEnergy::new(place.clone(), ComponentId::new(CELL)?,32,4,3)) as Box<dyn EnergyHandler>)
    });
    let mut keys=vec![];
    for (i,layout) in [&CHARGE].into_iter().enumerate(){
        let id=IDS[i];
        let key=r.block_key(id);
        keys.push(key);
        let entity=r.block_entity_type(id.split_once(':').unwrap().1).blocks(&[id]).build();
        r.block_entity_part(&entity,Entity(i)).map_err(|e|format!("{e:?}"))?;
        r.block_part(key,TableBlock);
        r.block_container(&key,layout.container());
        host::expose(r,&entity,layout);
        r.block_capability(&energy::MJ,&key,|_,at,_,_|Some(Box::new(TablePort{at}) as Box<dyn MjHandler>));
        r.block_capability(&HAS_WORK,&key,|_,at,_,_|Some(Box::new(TableWorkAt{at}) as Box<dyn Work>));
    }
    let _=KEYS.set(keys);
    Ok(())
}
