//! DockingStationPipe.providesPower 只认能流管。充电占用临时站，不改主站。
use super::{
    ai::distance,
    core::StationKey,
    entity::{self, RobotState},
};
use mod_api::*;

fn powered(h: &dyn Host, l: LevelRef, dim: &str, key: StationKey) -> bool {
    l.is_loaded(h, key.pos)
        && crate::transport::plug::fittings(dim, key.pos).is_some_and(|f| {
            f.kind.ends_with("_power")
                && key.side().is_some_and(|i| {
                    f.plugs[i as usize]
                        .as_ref()
                        .is_some_and(|p| p.def.id() == super::station::ID)
                })
        })
}

/// 返回本次返航的目的地。已经停在充电站且尚未充满时不运行板。
pub fn destination(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    s: &mut RobotState,
    now: i64,
    dirty: &mut bool,
) -> Option<StationKey> {
    let home = s.linked_station?;
    if let Some(key) = s.charger {
        let owns = entity::station_owner(dim, key) == Some((s.robot_id, false));
        if owns && powered(&*h, l, dim, key) {
            if s.current_station != Some(key) {
                s.job.returning = true;
                return Some(key);
            }
            if s.battery.stored < s.battery.capacity - (s.battery.capacity / 20).min(crate::config::robot_costs().margin) {
                return None;
            }
        }
        if owns {
            entity::with_book_in(h, dim, |b| b.release_dock(key, s.robot_id));
        }
        s.charger = None;
        s.current_station = None;
        s.target = None;
        s.job.abort();
        *dirty = true;
        return Some(home);
    }
    if s.current_station != Some(home)
        || s.battery.stored > crate::config::robot_costs().safety
        || s.job.work.is_some()
        || (now + s.robot_id).rem_euclid(20) != 0
        || powered(&*h, l, dim, home)
    {
        return Some(home);
    }
    let candidates = entity::vacant_stations(dim);
    if let Some(key) = candidates
        .into_iter()
        .filter(|&key| {
            distance(home.pos, key.pos) <= 64
                && !super::logistics::forbidden(h, dim, now, key.pos, s)
                && powered(&*h, l, dim, key)
        })
        .min_by_key(|key| distance(home.pos, key.pos))
        && entity::with_book_in(h, dim, |b| b.take_reserved(key, s.robot_id))
    {
        s.charger = Some(key);
        s.current_station = None;
        s.job.abort();
        s.asleep = false;
        *dirty = true;
        return Some(key);
    }
    Some(home)
}
