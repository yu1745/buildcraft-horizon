//! PipeBehaviourStripes 的六个门方向动作。
use crate::statement::core::*;
use crate::transport::plug::Fittings;
struct Face(usize);
static ALL: [&dyn Statement; 6] = [&Face(0), &Face(1), &Face(2), &Face(3), &Face(4), &Face(5)];
pub fn register() {
    for s in ALL {
        register_statement(s)
    }
}
pub fn choices(f: &Fittings, class: StatementClass, out: &mut Vec<Wrapper>) {
    if class != StatementClass::Action || f.kind != "stripes_item" {
        return;
    }
    for (side, s) in ALL.into_iter().enumerate() {
        if (f.joined | f.blocking()) & (1 << side) == 0 {
            out.extend(Wrapper::wrap(s, None))
        }
    }
}
impl Statement for Face {
    fn id(&self) -> &'static str {
        [
            "buildcraft:pipe.dir.down",
            "buildcraft:pipe.dir.up",
            "buildcraft:pipe.dir.north",
            "buildcraft:pipe.dir.south",
            "buildcraft:pipe.dir.west",
            "buildcraft:pipe.dir.east",
        ][self.0]
    }
    fn class(&self) -> StatementClass {
        StatementClass::Action
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn description_key(&self) -> &'static str {
        [
            "gate.action.pipe.direction.down",
            "gate.action.pipe.direction.up",
            "gate.action.pipe.direction.north",
            "gate.action.pipe.direction.south",
            "gate.action.pipe.direction.west",
            "gate.action.pipe.direction.east",
        ][self.0]
    }
    fn icon(&self) -> &'static str {
        [
            "buildcraftcore:triggers/trigger_dir_down",
            "buildcraftcore:triggers/trigger_dir_up",
            "buildcraftcore:triggers/trigger_dir_north",
            "buildcraftcore:triggers/trigger_dir_south",
            "buildcraftcore:triggers/trigger_dir_west",
            "buildcraftcore:triggers/trigger_dir_east",
        ][self.0]
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        &ALL
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn rotate_left(&self) -> Option<&'static dyn Statement> {
        Some(ALL[[0, 1, 5, 4, 2, 3][self.0]])
    }
    fn activate(&self, w: &mut dyn World, _: StmtCtx, _: &[Option<Parameter>]) {
        w.stripes_direction(self.0 as u8)
    }
}
