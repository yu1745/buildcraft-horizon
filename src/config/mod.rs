//! 客户端设置只在打开、保存和宿主通知时读取。
use mod_api::*;
use std::cell::Cell;
const MOD: &str = "buildcraft";
const KEY: &str = "buildcraftcore.display.updates.automaticcheck";
thread_local! {
    static AUTO: Cell<bool> = const {Cell::new(true)};
    static OPEN: Cell<bool> = const {Cell::new(false)};
}
pub fn register(r: &mut dyn Registrar) {
    let _ = r.register_setting(SettingSpec::toggle(
        KEY,
        "config.buildcraftcore.display.updates.automaticCheck.name",
        true,
    ));
}
pub fn load(host: &dyn ClientHost) {
    AUTO.set(host.setting(MOD, KEY).as_deref() != Some("false"));
}
pub fn command(msg: &str) -> bool {
    if msg.trim() != "bc updates" {
        return false;
    }
    OPEN.set(true);
    true
}
pub fn tick(host: &mut dyn ClientHost) {
    if OPEN.replace(false) {
        host.mod_screen_open(MOD);
    }
}
pub fn click(host: &dyn ClientHost, s: &ScreenView<'_>) -> bool {
    if s.id != "mod" || host.mod_screen() != Some(MOD) {
        return false;
    }
    let [x, y] = s.mouse;
    if (140.0..500.0).contains(&x) && (148.0..168.0).contains(&y) {
        host.set_setting(MOD, KEY, if AUTO.get() { "false" } else { "true" });
        load(host);
    }
    true
}
pub fn draw(host: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    if s.id != "mod" || host.mod_screen() != Some(MOD) {
        return;
    }
    d.fill([140., 148., 360., 20.], 0xff444444);
    d.text(
        if AUTO.get() {
            "Automatic checks: ON"
        } else {
            "Automatic checks: OFF"
        },
        [260., 154.],
        0xffffffff,
        true,
    );
}
