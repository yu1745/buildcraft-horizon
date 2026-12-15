use super::hot::{self,MINERS};
use crate::{energy::MjHandler,fluid::store::{self,GameStack,MachineSpec,TankSpec},util::Pos};
use mod_api::*;
use std::{collections::BTreeMap,sync::{LazyLock,Mutex,OnceLock}};
const PUMP:&str="buildcraftfactory:pump";
const TUBE:&str="buildcraftfactory:tube";
const AIR:&str="minecraft:air";
const WATER:&str="minecraft:water";
static KEYS:OnceLock<[BlockKey;3]>=OnceLock::new();
#[derive(Clone,Default,PartialEq)]
pub(super) struct State {energy:i64,progress:i64,len:i32}
pub(super) static STATE:AttachmentType<State>=AttachmentType{
namespace:"buildcraftfactory",name:"miner_state",default:State::default,copy_on_death:false,sync:false,
codec:Some(AttachmentCodec{encode:|s|Ok(Compound::from([("Work".into(),Tag::LongArray(vec![s.energy,s.progress,s.len as i64]))])),decode:|d|{
let mut s=State::default();if let Some(Tag::LongArray(v))=d.get(&"Work".into()) && let [e,p,l]=v[..]{s.energy=e;s.progress=p;s.len=l as i32;}Ok(s)}})};
struct Receiver(Pos);
impl MjHandler for Receiver {
fn amount(&self,h:&mut dyn ServerHost)->i64{MINERS.read(h,self.0).energy}
fn capacity(&self,_:&mut dyn ServerHost)->i64{50_000_000}
fn pulsed(&self)->bool{true}
fn insert(&self,h:&mut dyn ServerHost,_:&Transaction,n:i64)->i64{
let mut s=(*MINERS.read(h,self.0)).clone();
let got=n.min(self.capacity(h)-s.energy).max(0);
s.energy+=got;
if got>0 && MINERS.external(h,self.0,s).is_some(){got}else{0}
}
}
#[derive(Default)]
struct Job{checked:bool}
type Jobs=BTreeMap<Pos,Job>;
static JOBS:LazyLock<Mutex<BTreeMap<String,Jobs>>>=LazyLock::new(Default::default);
fn add(name:&str,p:Pos){JOBS.lock().unwrap().entry(name.into()).or_default().entry(p).or_default();}
struct Entity;
#[mod_api::horizon_part]
impl BlockPart for Entity{}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity{
fn block_entity_on_load(&self,side:HostSide<'_>,e:&mut BlockEntityOnLoadEvent){
if let HostSide::Server(h)=side && let Some(p)=e.entity.position(h) && let Some(name)=e.entity.level(h).and_then(|l|l.dimension().id(h)){
hot::restore(h,e.entity,p);add(&name,p);
}}
fn block_entity_render_bounding_box(&self,_:&dyn ClientHost,e:&mut BlockEntityRenderBoundingBoxEvent<'_>){e.bounds[3..].fill(f32::INFINITY);}
}
pub fn register(r:&mut dyn Registrar)->Result<(),String>{
let b=r.block_key(PUMP);
let _=KEYS.set([b,r.block_key(TUBE),r.block_key(WATER)]);
let k=r.block_entity_type("pump").blocks(&[PUMP]).build();
r.block_entity_part(&k,Entity).map_err(|e|format!("{e:?}"))?;
store::declare(r,k,b,MachineSpec::new(vec![TankSpec::new("tank",16000).io(false,true)]));
r.block_capability(&crate::energy::MJ,&b,|_,at,_,_|Some(Box::new(Receiver(at.pos)) as Box<dyn MjHandler>));
Ok(())
}
pub fn changed(name:&str,p:Pos,old:BlockState,new:BlockState){
let Some(&[b,_,_])=KEYS.get() else{return};
if old.block()==new.block(){return}
if old.block()==b{hot::miner_removed(name,p);if let Some(m)=JOBS.lock().unwrap().get_mut(name){m.remove(&p);}}
if new.block()==b{add(name,p)}
}
pub fn forget(name:Option<&str>,c:Option<[i32;2]>){
hot::miner_forget(name,c);
let mut all=JOBS.lock().unwrap();
let Some(n)=name else{all.clear();return};
let Some(c)=c else{all.remove(n);return};
if let Some(m)=all.get_mut(n){m.retain(|p,_|[p[0]>>4,p[2]>>4]!=c);}
}
fn set(h:&mut dyn ServerHost,l:LevelRef,p:Pos,id:&str)->bool{
let Some(s)=crate::builders::place::resolve_state(h,id) else{return false};
l.set_block(h,p,s,BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS|BlockUpdateFlags::SUPPRESS_DROPS).unwrap_or(false)
}
const DIR:[Pos;6]=[[0,-1,0],[0,1,0],[0,0,-1],[0,0,1],[-1,0,0],[1,0,0]];
fn near(p:Pos,i:usize)->Pos{std::array::from_fn(|a|p[a]+DIR[i][a])}
fn push(h:&mut dyn ServerHost,l:LevelRef,p:Pos){
let Some(from)=l.capability(h,&FLUIDS,p,None) else{return};
for i in 0..6{
let n=from.amount(h,0);if n==0{break}
if let Some(to)=l.capability(h,&FLUIDS,near(p,i),Some(Direction::ALL[i^1])){
let _=h.transaction(|h,tx|move_resources(h,&from,&to,|_|true,n,tx));
}
}
}
fn step(h:&mut dyn ServerHost,l:LevelRef,p:Pos,j:&mut Job,s:&mut State){
let [_,tube,water]=*KEYS.get().unwrap();
let mut q=near(p,0);
while q[1]>=p[1]-16{
let Some(st)=l.block_state(h,q) else{return};
if st.block()==water{
if !j.checked{
for y in q[1]+1..p[1]{set(h,l,[p[0],y,p[2]],TUBE);}
s.len=p[1]-q[1];j.checked=true;
}
if s.energy>=10_000_000 && set(h,l,q,AIR){
s.energy-=10_000_000;
store::produced(h,p,store::Stored{tanks:vec![("tank".into(),Some(GameStack{fluid:store::FluidId::new(WATER),amount:1000,components:None}))]});
}
break
}
if st.block()!=tube && Some(st.block())!=h.block_key(AIR){break}
q=near(q,0)
}
if !hot::TANKS.read(h,p).tanks.is_empty(){push(h,l,p)}
}
pub fn tick(h:&mut dyn ServerHost,l:LevelRef,name:&str){
let Some(mut jobs)=JOBS.lock().unwrap().remove(name) else{return};
hot::miner_save(h,false);
for (&p,j) in &mut jobs{
let before=MINERS.read(h,p);
let mut s=(*before).clone();step(h,l,p,j,&mut s);
if s!=*before{MINERS.put(h.dimension(),p,s);}
}
let flush=l.game_time(h).unwrap_or(0)%20==0;hot::miner_save(h,flush);
if !jobs.is_empty(){JOBS.lock().unwrap().entry(name.into()).or_default().append(&mut jobs);}
}
