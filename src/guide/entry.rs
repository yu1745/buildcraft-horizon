//! 不拿书也能打开指南：长按指南键、机器界面上的“?”和 `/bcguide`。
use super::book;
use crate::gui::{guide, pos::Rect};
use mod_api::*;
use std::sync::Mutex;

const ID: &str = "buildcraft";
const KEY: &str = "guide";
const COMMAND: &str = "bcguide";
pub const CONTENTS: &str = "buildcraft:contents";
/// 长按多少客户端刻后打开，与 AE2、IC2 的指南相同。
const TICKS: u8 = 10;
const TICK_MS: f32 = 50.;

pub fn register(r: &mut dyn Registrar) {
    r.register_key_mapping(KeyRegistration::new(KEY, "key.keyboard.g").label("key.buildcraft.guide"));
}

/// 指南键在同一目标上按住了多久。
struct Hold {
    target: Option<String>,
    ticks: u8,
    held: bool,
    /// 这次按下已经打开过，松手后才能再次打开。
    spent: bool,
    at: u64,
}
impl Hold {
    const NEW: Self = Self {
        target: None,
        ticks: 0,
        held: false,
        spent: false,
        at: 0,
    };
    /// 推进一个客户端刻，返回现在要打开的目标。松手时读条每刻退两格。
    fn tick(&mut self, down: bool, target: Option<String>, now: u64) -> Option<String> {
        self.at = now;
        self.held = down && !self.spent;
        if !down {
            self.spent = false;
            self.ticks = self.ticks.saturating_sub(2);
            return None;
        }
        if self.spent {
            return None;
        }
        if self.target != target {
            self.target = target;
            self.ticks = 0;
        }
        self.target.as_ref()?;
        self.ticks += 1;
        if self.ticks < TICKS {
            return None;
        }
        let opened = self.target.take();
        *self = Self {
            spent: true,
            at: now,
            ..Self::NEW
        };
        opened
    }
    fn progress(&self, target: &str, now: u64) -> f32 {
        if self.target.as_deref() != Some(target) || self.ticks == 0 {
            return 0.;
        }
        let part = (now.saturating_sub(self.at) as f32 / TICK_MS).min(1.);
        let ticks = f32::from(self.ticks) + if self.held { part } else { -part };
        (ticks / f32::from(TICKS)).clamp(0., 1.)
    }
}
static HOLD: Mutex<Hold> = Mutex::new(Hold::NEW);
static SCREEN: Mutex<Option<ScreenIdentity>> = Mutex::new(None);

pub fn reset() {
    *HOLD.lock().unwrap() = Hold::NEW;
    *SCREEN.lock().unwrap() = None;
}

/// 方块对应的索引键。引擎和管道共用一个方块，种类写在状态里。
fn block_key(host: &dyn ClientHost, state: BlockState) -> String {
    let id = state.block().id(host).to_string();
    let property = match id.as_str() {
        "buildcraftcore:engine" => "type",
        "buildcrafttransport:pipe_holder" => "kind",
        _ => return id,
    };
    match state.property(&host.block_states(), property) {
        Ok(Some(kind)) => format!("{id}[{kind}]"),
        _ => id,
    }
}

/// 玩家指着的东西，以及它的页面。对准天空和原版方块时是目录，其他模组的方块留给它们自己。
fn pointed(host: &dyn ClientHost) -> Option<String> {
    if !host.playing() {
        let id = host.screen_hovered_item()?.id(host).to_string();
        return book::topic(&id).map(|_| id);
    }
    let Some(CrosshairTarget::Block { state, .. }) = host.crosshair_target() else {
        return Some(CONTENTS.into());
    };
    let key = block_key(host, state);
    if book::topic(&key).is_some() {
        Some(key)
    } else {
        key.starts_with("minecraft:").then(|| CONTENTS.into())
    }
}

/// 每个客户端刻。`reading` 表示指南已经打开。
pub fn tick(host: &dyn ClientHost, reading: bool) {
    let Some((key, modifiers)) = host.mod_key(ID, KEY) else {
        return;
    };
    let down = !key.starts_with("key.mouse.")
        && host.is_key_down(&key)
        && host.modifiers().bits & 7 == modifiers.bits & 7;
    let mut hold = HOLD.lock().unwrap();
    // 没按键也没有读条要退时，不做任何查询。
    if !down && hold.ticks == 0 && !hold.spent {
        return;
    }
    let screen = host.current_screen();
    let changed = std::mem::replace(&mut *SCREEN.lock().unwrap(), screen.clone()) != screen;
    let focus = host.window_focused();
    if changed || !focus || reading {
        hold.target = None;
        hold.ticks = 0;
    }
    // 聊天、书和告示牌界面里 G 是普通字母，这些界面没有悬停物品，不会走到打开。
    let target = (down && focus && !reading).then(|| pointed(host)).flatten();
    if let Some(target) = hold.tick(down, target, host.millis()) {
        let _ = guide::show(&target);
    }
}

fn hint(host: &dyn ClientHost) -> Option<Text> {
    let (key, modifiers) = host.mod_key(ID, KEY)?;
    if key == "key.keyboard.unknown" {
        return None;
    }
    let name = |key: &str| {
        host.translate(key)
            .unwrap_or_else(|| key.rsplit('.').next().unwrap_or(key).to_uppercase())
    };
    let mut keys = Vec::new();
    for (down, modifier) in [
        (modifiers.control(), "key.keyboard.left.control"),
        (modifiers.shift(), "key.keyboard.left.shift"),
        (modifiers.alt(), "key.keyboard.left.alt"),
    ] {
        if down {
            keys.push(name(modifier));
        }
    }
    keys.push(name(&key));
    Some(Text::translate(
        "gui.buildcraft.guide.hint",
        vec![Text::literal(keys.join(" + "))],
    ))
}

fn bars(total: usize, progress: f32) -> String {
    let current = ((progress * total as f32) as usize).min(total);
    format!("§7{}§8{}", "|".repeat(current), "|".repeat(total - current))
}

/// 物品提示末尾的按键说明，按住时换成等宽的读条。
pub fn tooltip(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    let id = event.stack.item().id(host).to_string();
    if !id.starts_with(ID) || book::topic(&id).is_none() {
        return;
    }
    let Some(hint) = hint(host) else { return };
    let progress = HOLD.lock().unwrap().progress(&id, host.millis());
    let line = if progress > 0. {
        let width = |text: &Text| host.text_width(text).unwrap_or(0);
        let total = (width(&hint) / width(&Text::literal("|")).max(1)).max(10) as usize;
        Text::literal(bars(total, progress))
    } else {
        hint
    };
    event.lines.push((line, 0xff9b9b9b));
}

/// “?”按钮在面板右上角外侧。左侧是账本标签，面板过高时贴住屏幕上沿。
fn help(screen: &ScreenView<'_>) -> Option<(Rect, &'static str)> {
    let menu = screen.menu?;
    if !menu.starts_with(ID) {
        return None;
    }
    let page = book::topic(menu)?;
    let [x, y, w, _] = screen.rect;
    Some((Rect::new((x + w - 16.).floor(), (y - 17.).floor().max(1.), 16., 16.), page))
}

/// 按钮占的地方，供配方浏览器避让。
pub fn button(screen: &ScreenView<'_>) -> Option<[f32; 4]> {
    help(screen).map(|(rect, _)| rect.array())
}

pub fn draw_help(event: &mut ScreenRenderPostEvent<'_>) {
    let Some((rect, _)) = help(&event.screen) else {
        return;
    };
    let hover = rect.contains(event.screen.mouse);
    event.draw.fill(rect.array(), 0xff373737);
    event.draw.fill(rect.grow(-1.).array(), if hover { 0xff7f86b9 } else { 0xffc6c6c6 });
    event.draw.text(
        "?",
        [rect.x + 5.5, rect.y + 4.],
        if hover { 0xffffffff } else { 0xff303030 },
        false,
    );
    if hover {
        let text = Text::translate("gui.buildcraft.guide.open", vec![]);
        let _ = event.draw.gui_tooltip(&[text], event.screen.mouse);
    }
}

pub fn press_help(screen: &ScreenView<'_>, button: i32) -> bool {
    let Some((rect, page)) = help(screen) else {
        return false;
    };
    button == 0 && rect.contains(screen.mouse) && guide::show(page)
}

pub fn commands(event: &mut RegisterClientCommandsEvent<'_>) {
    event.commands.push(Command::new(COMMAND));
    event.commands.push(Command::new("bcguide <page:text>"));
}

/// `/bcguide [页面]`。页面可以是条目 id、物品或方块 id，省略命名空间时在 BuildCraft 里找。
pub fn command(line: &str) -> Flow {
    let Some(rest) = line.strip_prefix(COMMAND) else {
        return Flow::Continue;
    };
    if !rest.is_empty() && !rest.starts_with(' ') {
        return Flow::Continue;
    }
    let page = match rest.trim() {
        "" => CONTENTS.to_owned(),
        "audit" => {
            super::audit::start();
            return Flow::Cancel;
        }
        page => book::find(page),
    };
    let _ = guide::show(&page);
    Flow::Cancel
}

#[cfg(test)]
mod tests {
    use super::*;
    fn press(hold: &mut Hold, target: &str, ticks: u64) -> Option<String> {
        (0..ticks).find_map(|at| hold.tick(true, Some(target.into()), at * 50))
    }
    #[test]
    fn opens_after_ten_ticks_and_once_per_press() {
        let mut state = Hold::NEW;
        assert_eq!(press(&mut state, "a", 9), None);
        assert_eq!(state.progress("a", 400), 0.9);
        assert_eq!(state.progress("a", 425), 0.95);
        assert_eq!(state.progress("b", 425), 0.);
        assert_eq!(press(&mut state, "a", 1).as_deref(), Some("a"));
        assert_eq!(press(&mut state, "a", 30), None);
        state.tick(false, None, 0);
        assert_eq!(press(&mut state, "a", 10).as_deref(), Some("a"));
    }
    #[test]
    fn another_target_starts_over_and_release_drains() {
        let mut state = Hold::NEW;
        press(&mut state, "a", 8);
        assert_eq!(press(&mut state, "b", 9), None);
        state.tick(false, None, 1000);
        assert_eq!(state.progress("b", 1000), 0.7);
        assert_eq!(state.progress("b", 1050), 0.6);
        for _ in 0..4 {
            state.tick(false, None, 1000);
        }
        assert_eq!(state.progress("b", 1000), 0.);
        assert_eq!(bars(4, 0.5), "§7||§8||");
        assert_eq!(bars(4, 1.), "§7||||§8");
    }
}
