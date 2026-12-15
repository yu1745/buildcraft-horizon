//! BlockSpring 的判定时间存在泉自己的 NBT。每次装载都预约会叠加永久 tick 链。
use crate::util;
use mod_api::*;

pub const BLOCK: &str = "buildcraftcore:spring";
pub const ENTITY: &str = "buildcraftenergy:entity_spring";

pub struct Spring;

#[mod_api::horizon_part]
impl BlockPart for Spring {}

#[mod_api::horizon_part]
impl BlockEntityPart for Spring {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        // 相位只供服务端使用。客户端外观完全由方块状态决定。
        let mut tag = Compound::new();
        util::put(
            &mut tag,
            "totalSources",
            Tag::Int(util::int(&e.entity.nbt, "totalSources")),
        );
        Some(tag)
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else {
            return;
        };
        let Some(now) = level.game_time(host) else {
            return;
        };
        let nbt = &mut e.entity.nbt;
        let next = util::long(nbt, "nextSpringTick");
        if now < next {
            return;
        }
        let Some(kind) = util::property(host, level, e.pos, "type") else {
            return;
        };
        let oil = kind == "oil";
        util::put(
            nbt,
            "nextSpringTick",
            Tag::Long(now.saturating_add(super::oil::oilgen::interval(oil))),
        );
        *e.reply = BlockEntityTickReply::Changed;
        if next == 0 {
            return;
        }
        let [x, y, z] = e.pos;
        let above = [x, y + 1, z];
        let Some(state) = level.block_state(host, above) else {
            return;
        };
        if !matches!(
            host.block_state_string(state).as_deref(),
            Some("minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
        ) {
            return;
        }
        if oil
            && level.with_random(host, |r| r.next_int_bound(super::oil::oilgen::CHANCE).ok())
                != Some(Some(0))
        {
            return;
        }
        let source = if oil {
            "buildcraftenergy:oil[level=0]"
        } else {
            "minecraft:water[level=0]"
        };
        if let Some(state) = host.block_state_id(source) {
            let _ = level.set_block(
                host,
                above,
                state,
                BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
            );
        }
    }
}

pub struct Item(pub &'static str);
#[mod_api::horizon_part]
impl ItemPart for Item {
    fn use_on(&self, host: HostSide<'_>, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = host.player(e.player)?;
        let level = player.level(host)?;
        let i = util::NORMAL.iter().position(|&s| s == e.face)?;
        let face = [
            BlockFace::Down,
            BlockFace::Up,
            BlockFace::North,
            BlockFace::South,
            BlockFace::West,
            BlockFace::East,
        ][i];
        let pos = std::array::from_fn(|i| e.pos[i] + e.face[i]);
        if host
            .block_states()
            .replaceable(level.block_state(host, pos)?)
            != Some(true)
        {
            return Some(InteractionResult::Fail);
        }
        let state = host.block_state_id(&format!("{BLOCK}[type={}]", self.0))?;
        Some(super::place(
            host, player, level, e.hand, e.stack, pos, face, state,
        ))
    }
}

/// 对应 ITileOilSpring.onPumpOil。泵在抽取事务成功后传入所有者 UUID、泉和油源坐标。
pub fn on_pump_oil(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spring: util::Pos,
    owner: u128,
    source: util::Pos,
) -> Option<i32> {
    if util::property(host, level, spring, "type")?.as_str() != "oil"
        || level.block_state(host, spring)?.block() != host.block_key(BLOCK)?
    {
        return None;
    }
    let entity = host.block_entity(level, spring)?;
    let data = entity.data(host)?;
    let total = util::int(&data, "totalSources");
    let mut list = match data.get(&"pumpProgress".into()) {
        Some(Tag::List(entries)) => entries.clone(),
        _ => Vec::new(),
    };
    let key = owner.to_string();
    let mut record = Compound::new();
    if let Some(i)=list.iter().position(|v|matches!(v,Tag::Compound(row) if util::text(row,"profile").as_deref()==Some(key.as_str())))
        && let Tag::Compound(row)=list.swap_remove(i){record=row;}
    let count = util::int(&record, "sourcesPumped").saturating_add(1);
    util::put(&mut record, "profile", Tag::String(key.as_str().into()));
    util::put(
        &mut record,
        "lastPumpTick",
        Tag::Long(level.game_time(host)?),
    );
    util::put(&mut record, "sourcesPumped", Tag::Int(count));
    list.push(Tag::Compound(record));
    let mut patch = Compound::new();
    util::put(&mut patch, "pumpProgress", Tag::List(list));
    if entity.merge_data(host, patch).ok() != Some(true) {
        return None;
    }
    if count >= total.saturating_mul(7) / 8
        && source == [spring[0], spring[1] + 1, spring[2]]
        && let Some(player) = host.player(owner)
    {
        crate::energy::advance::grant_player(host, player, "buildcraftfactory:black_gold");
    }
    Some(count)
}

/// 只读，不会唤醒区块。供核对自然泉生成量、区块卸载和重载相位。
pub fn info(host: &dyn ServerHost, pos: util::Pos) -> Result<String, String> {
    let level = host.level(host.dimension()).ok_or("当前维度不可用")?;
    if !level.is_loaded(host, pos) {
        return Ok("loaded=false".into());
    }
    let state = level.block_state(host, pos).ok_or("读取方块失败")?;
    if state.block() != host.block_key(BLOCK).ok_or("未注册泉")? {
        return Ok("loaded=true spring=false".into());
    }
    let data = host
        .block_entity(level, pos)
        .and_then(|e| e.data(host))
        .ok_or("泉实体不可用")?;
    let time = level.game_time(host).ok_or("无法读取游戏时间")?;
    Ok(format!(
        "loaded=true total={} next={} time={time}",
        util::int(&data, "totalSources"),
        util::long(&data, "nextSpringTick")
    ))
}
