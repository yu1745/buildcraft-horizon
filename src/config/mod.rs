//! WP30。客户端设置由 Horizon 持有，安装级服务端配置在开世界时发布。
mod model;
mod runtime;
mod network;
mod screen;
use mod_api::*;
use model::*;
pub use runtime::{Runtime, get, oil, robot_costs, robot_work};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
const MOD: &str = "buildcraft";
const FILE: &str = "buildcraft/server-defaults.properties";
thread_local! {
 static RUNNING:RefCell<Arc<Values>>=RefCell::new(Arc::new(defaults()));
 static INTEGRATED:Cell<bool>=const{Cell::new(false)};
 static WORLD:RefCell<Option<String>>=const{RefCell::new(None)};
 static ACTIVE_OVERRIDES:RefCell<Values>=RefCell::new(Values::new());
 static INITIALIZED:Cell<bool>=const{Cell::new(false)};
}
pub fn snapshot() -> Arc<Values> {
    RUNNING.with_borrow(Arc::clone)
}
fn publish(values: Values) {
    runtime::publish(&values);
    RUNNING.set(Arc::new(values));
}
pub fn register(r: &mut dyn Registrar) {
    for d in DEFS.iter().filter(|d| d.client()) {
        let lang = d.lang();
        let label = format!("{lang}.name");
        let key = d.host_key();
        let spec = match d.kind {
            Kind::Bool => SettingSpec::toggle(key, label, d.default == "true"),
            Kind::Int(min, max) => SettingSpec::range(
                key,
                label,
                min as f64,
                max as f64,
                1.,
                d.default.parse().unwrap_or(min as f64),
            ),
            Kind::Choice(c) => SettingSpec::choice(
                key,
                label,
                c.split_whitespace()
                    .map(|option| format!("{lang}.name.choice.{}", option.to_lowercase())),
                c.split_whitespace()
                    .position(|v| v == d.default)
                    .unwrap_or_default(),
            ),
            _ => continue,
        };
        if let Err(e) = r.register_setting(spec.tooltip(format!("{lang}.description"))) {
            panic!("{}: {e:?}", d.key)
        }
        let category = d.category.split('/').next().unwrap_or(d.category);
        let category = category.to_lowercase().replace(' ', "_");
        r.categorize_setting(&d.host_key(), &format!("gui.buildcraft.configuration.category.{category}"))
            .expect("BuildCraft settings category");
    }
    network::register(r);
    r.register_key_mapping(
        KeyRegistration::new("open_configuration", "key.keyboard.unknown")
            .label("key.buildcraft.open_configuration"),
    );
}
fn file(host: &dyn Host, path: &str) -> Result<String, String> {
    let path = ConfigPath::new(path).map_err(|e| e.to_string())?;
    match host.config_files().read(&path) {
        Ok(b) => String::from_utf8(b).map_err(|e| e.to_string()),
        Err(ConfigFileError::NotFound) => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn write(host: &dyn Host, path: &str, s: &str) -> Result<(), String> {
    let path = ConfigPath::new(path).map_err(|e| e.to_string())?;
    host.config_files()
        .write(&path, s.as_bytes())
        .map_err(|e| e.to_string())
}
fn server_file(host: &dyn Host) -> Values {
    parse(&file(host, FILE).unwrap_or_default(), false)
}
const WORLD_FILE: &str = "buildcraft/world.properties";
pub fn allow_ticket(hard: bool) -> bool {
    get().tickets(hard, INTEGRATED.get())
}
pub fn register_world(side: HostSide<'_>, e: &mut RegisterConfigsEvent<'_>) {
    if matches!(side, HostSide::Client(_)) {
        INTEGRATED.set(true);
    }
    e.configs.push(
        Config::new(MOD, ConfigKind::Server, "# BuildCraft world overrides\n").file(WORLD_FILE),
    );
}
pub fn world_loaded(file: &ConfigFile) {
    if file.mod_id == MOD && file.file == WORLD_FILE && file.kind == ConfigKind::Server {
        WORLD.set(Some(file.text.clone()));
    }
}
pub fn setting_at(index: i32) -> Result<String, String> {
    let d = DEFS.get(index as usize).ok_or("无此配置")?;
    Ok(format!("{}={}", d.key, snapshot()[d.key]))
}
pub fn start(host: &mut dyn ServerHost) {
    let mut next = (*snapshot()).clone();
    let raw = file(host, FILE);
    let saved = parse(raw.as_deref().unwrap_or_default(), false);
    if matches!(raw, Err(_)) {
        crate::util::log(host, format_args!("BCCE 配置不可读，使用默认值"));
    }
    if matches!(raw.as_deref(), Ok("")) {
        let _ = write(host, FILE, &serialize(&saved, false));
    }
    let world = WORLD.take().unwrap_or_default();
    let saved = if INTEGRATED.get() {
        ACTIVE_OVERRIDES.set(Values::new());
        saved
    } else {
        let combined = overlay(&saved, &world);
        ACTIVE_OVERRIDES.set(world_entries(&world));
        combined
    };
    next.extend(effective(&saved));
    crate::transport::power::set_loss(
        host,
        next["buildcrafttransport:general/pipes/energyLossEnabled"] == "true",
    );
    publish(next);
    if get().logging >= 2 {
        crate::util::log(
            host,
            format_args!(
                "[BCCE/Config] {FILE} 读取 {} 项，机器平衡={} 机器人平衡={}",
                saved.len(),
                saved[MACHINE],
                saved[ROBOT]
            ),
        );
    }
    if get().logging >= 3 {
        for d in DEFS
            .iter()
            .filter(|d| !d.client() && saved[d.key] != d.default)
        {
            crate::util::log(
                host,
                format_args!("[BCCE/Config] {} 自定义，生效策略 {:?}", d.key, d.policy),
            );
        }
    }
    if get().logging >= 1 {
        crate::util::log(
            host,
            format_args!(
                "[BCCE/Config] profile={} 已加载服务端设置",
                snapshot()["buildcraftcore:debug/loggingProfile"]
            ),
        );
    }
}
pub fn status() -> String {
    let v = snapshot();
    format!(
        "profile={} loss={} distiller={} auto={} notify={}",
        v["buildcraftcore:debug/loggingProfile"],
        crate::transport::power::loss_enabled(),
        get().distiller_battery,
        v[AUTO],
        v[NOTIFY]
    )
}
fn client_file(host: &dyn ClientHost) -> Values {
    let legacy = parse(
        &file(host, "buildcraft/client.properties").unwrap_or_default(),
        true,
    );
    DEFS.iter()
        .filter(|d| d.client())
        .map(|d| {
            let value = host
                .setting(MOD, &d.host_key())
                .map(|s| d.decode(&s).unwrap_or_else(|| d.default.into()))
                .unwrap_or_else(|| legacy[d.key].clone());
            (d.key, value)
        })
        .collect()
}
pub fn load(host: &dyn ClientHost) {
    let first = !INITIALIZED.replace(true);
    let mut next = (*snapshot()).clone();
    let saved = client_file(host);
    for d in DEFS
        .iter()
        .filter(|d| d.client() && (first || d.policy == Policy::Live))
    {
        next.insert(d.key, saved[d.key].clone());
    }
    publish(next);
}
fn saved(host: &dyn ClientHost) -> Values {
    let mut v = server_file(host);
    v.extend(client_file(host));
    v
}
fn commit(host: &dyn ClientHost, original: &Values, draft: &Values, local_server: bool) -> Result<(), String> {
    let mut changed = Vec::new();
    let mut next = original.clone();
    for d in DEFS {
        if (!d.client() && !local_server) || draft[d.key] == original[d.key] {
            continue;
        }
        let v = d
            .validate(&draft[d.key])
            .ok_or_else(|| format!("{} ?", d.key))?;
        if v != original[d.key] {
            next.insert(d.key, v);
            changed.push(d)
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    let current = if local_server { saved(host) } else { client_file(host) };
    if changed.iter().any(|d| current[d.key] != original[d.key]) {
        return Err("Configuration changed".into());
    }
    let server = changed.iter().any(|d| !d.client());
    if server {
        write(host, FILE, &serialize(&next, false))?
    }
    for d in changed.iter().filter(|d| d.client()) {
        let value = d.encode(&next[d.key]);
        host.set_setting(MOD, &d.host_key(), &value);
        if host.setting(MOD, &d.host_key()).as_deref() != Some(&value) {
            for old in changed.iter().filter(|d| d.client()) {
                host.set_setting(MOD, &old.host_key(), &old.encode(&original[old.key]));
            }
            if server {
                write(host, FILE, &serialize(original, false))?
            }
            return Err(format!("{} !", d.key));
        }
    }
    load(host);
    Ok(())
}
pub use screen::{click, command, draw, entering, key, scroll, tick, typed, world_frame};
