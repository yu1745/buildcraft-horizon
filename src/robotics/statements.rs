use crate::statement::core::*;
use crate::transport::plug::Fittings;
use mod_api::ServerHost;
struct Robot(&'static str, &'static str, &'static str);
static ALL: [&dyn Statement; 9] = [
    &Robot(
        "buildcraft:robot.in.station",
        "gate.trigger.robot.inStation",
        "buildcraftrobotics:triggers/trigger_robot_in_station",
    ),
    &Robot(
        "buildcraft:robot.sleep",
        "gate.trigger.robot.sleep",
        "buildcraftrobotics:triggers/trigger_robot_sleep",
    ),
    &Robot(
        "buildcraft:robot.linked",
        "gate.trigger.robot.linked",
        "buildcraftrobotics:triggers/trigger_robot_linked",
    ),
    &Robot(
        "buildcraft:robot.reserved",
        "gate.trigger.robot.reserved",
        "buildcraftrobotics:triggers/trigger_robot_reserved",
    ),
    &Robot(
        "buildcraft:robot.wakeup",
        "gate.action.robot.wakeUp",
        "buildcraftrobotics:triggers/action_robot_wakeup",
    ),
    &Robot(
        super::logistics::PROVIDE,
        "gate.action.station.provideItems",
        "buildcraftrobotics:triggers/action_station_provide_items",
    ),
    &Robot(
        super::logistics::ACCEPT,
        "gate.action.station.acceptItems",
        "buildcraftrobotics:triggers/action_station_accept_items",
    ),
    &Robot(
        super::logistics::FILL,
        "gate.action.station.provideFluids",
        "buildcraftrobotics:triggers/action_station_provide_fluids",
    ),
    &Robot(
        super::logistics::DRAIN,
        "gate.action.station.acceptFluids",
        "buildcraftrobotics:triggers/action_station_accept_fluids",
    ),
];
pub fn register() {
    for s in ALL {
        register_statement(s)
    }
}
pub fn choices(f: &Fittings, class: StatementClass, out: &mut Vec<Wrapper>) {
    if f.plugs
        .iter()
        .flatten()
        .any(|p| p.def.id() == super::station::ID)
    {
        for s in ALL {
            if s.class() == class {
                out.extend(Wrapper::wrap(s, None))
            }
        }
    }
}
impl Statement for Robot {
    fn id(&self) -> &'static str {
        self.0
    }
    fn class(&self) -> StatementClass {
        if self.0 == "buildcraft:robot.wakeup" || self.0.starts_with("buildcraft:station.") {
            StatementClass::Action
        } else {
            StatementClass::Trigger
        }
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn description_key(&self) -> &'static str {
        self.1
    }
    fn icon(&self) -> &'static str {
        self.2
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        match self.0 {
            "buildcraft:robot.in.station" => &ALL[0..1],
            "buildcraft:robot.sleep" => &ALL[1..2],
            "buildcraft:robot.wakeup" => &ALL[4..5],
            super::logistics::PROVIDE => &ALL[5..6],
            super::logistics::ACCEPT => &ALL[6..7],
            super::logistics::FILL => &ALL[7..8],
            super::logistics::DRAIN => &ALL[8..],
            _ => &ALL[2..4],
        }
    }
    fn min_parameters(&self) -> usize {
        usize::from(self.0.starts_with("buildcraft:station."))
    }
    fn max_parameters(&self) -> usize {
        3 * self.min_parameters()
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        if index >= self.max_parameters() {
            return None;
        }
        match self.0 {
            super::logistics::PROVIDE | super::logistics::ACCEPT => {
                Some(Parameter::StackExact(StackParam::empty()))
            }
            _ => Some(Parameter::Stack(StackParam::empty())),
        }
    }
    fn is_active(&self, w: &mut dyn World, _: StmtCtx, _: &[Option<Parameter>]) -> bool {
        w.robot_station(self.0, &[])
    }
    fn activate(&self, w: &mut dyn World, _: StmtCtx, args: &[Option<Parameter>]) {
        w.robot_station(self.0, args);
    }
}
pub fn evaluate(
    host: &mut dyn ServerHost,
    dim: &str,
    pos: Pos,
    op: &str,
    args: &[Option<Parameter>],
) -> bool {
    let Some(f) = crate::transport::plug::fittings(dim, pos) else {
        return false;
    };
    let Some(side) = f
        .plugs
        .iter()
        .position(|v| v.as_ref().is_some_and(|p| p.def.id() == super::station::ID))
    else {
        return false;
    };
    if op.starts_with("buildcraft:station.") {
        return host
            .level(dim)
            .and_then(|l| l.game_time(&*host))
            .is_some_and(|now| super::logistics::publish(dim, pos, now as i64, op, args));
    }
    let key = super::core::StationKey::new(pos, Some(side as u8));
    let Some((id, main)) = super::entity::station_owner(dim, key) else {
        return false;
    };
    if id <= 0 || id == super::core::NULL_ROBOT_ID {
        return false;
    }
    if op == "buildcraft:robot.linked" {
        return main;
    }
    if op == "buildcraft:robot.reserved" {
        return true;
    }
    let Some(e) = super::entity::loaded_in(dim, id) else {
        return false;
    };
    let Some(s) = super::entity::state_of_in(host, dim, e) else {
        return false;
    };
    match op {
        "buildcraft:robot.in.station" => s.current_station == Some(key),
        "buildcraft:robot.sleep" => s.current_station == Some(key) && s.asleep,
        "buildcraft:robot.wakeup" => {
            if s.asleep {
                super::entity::with_state_in(host, dim, e, |s| s.asleep = false)
            }
            true
        }
        _ => false,
    }
}
