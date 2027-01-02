//! 指南书为非暂停屏幕。WP03 转交打开请求，点击只使用上次绘制的命中区域。
//! 打开方式：手持指南书、长按指南键、机器界面的“?”和 `/bcguide`（见 `entry`）。
mod audit;
pub mod book;
mod entry;
mod render;
mod scene;
mod wire;
pub use entry::{button, command, commands, tooltip};
use crate::gui::{guide, pos::Rect};
use book::*;
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
const ITEM: &str = "buildcraftlib:guide";
struct Guide;
pub fn register(r: &mut dyn Registrar) {
    let key = r.item_key(ITEM);
    r.item_part(key, Guide);
    guide::register(open);
    entry::register(r);
    wire::register(r);
}
#[mod_api::horizon_part]
impl ItemPart for Guide {
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if let HostSide::Client(_) = host {
            *PENDING.lock().unwrap() = Some((event.hand, wire::read(event.stack)));
            guide::show(entry::CONTENTS);
        } else if let HostSide::Server(h) = host
            && let Some(player) = h.player(event.player)
        {
            crate::energy::advance::grant_player(h, player, "buildcraftcore:guide");
        }
        Some(InteractionResult::Success)
    }
}
static PENDING: Mutex<Option<(Hand, Bookmark)>> = Mutex::new(None);
// 排版和输入只在客户端使用。关书时读空槽直接返回，无需每 tick 上锁。
thread_local! {
    static CURRENT: std::cell::RefCell<Option<ScreenState>> = const { std::cell::RefCell::new(None) };
}
struct ScreenState {
    reader: Reader,
    hand: Option<Hand>,
    saved: Bookmark,
    tick: usize,
    hits: Vec<(Rect, Action)>,
    report: Option<String>,
    close: bool,
    /// 从物品栏打开时，指南画在物品栏之上，关闭后回到物品栏。
    overlay: Option<ScreenIdentity>,
    /// 已经建好的立体图，按场景编号。
    scenes: BTreeMap<usize, Option<scene::Model>>,
    /// 上次画出的立体图范围。
    views: Vec<(Rect, usize)>,
    drag: Option<Drag>,
}
struct Drag {
    scene: usize,
    button: i32,
    mouse: [f32; 2],
}
impl ScreenState {
    /// 指针下的立体图。
    fn view(&mut self, mouse: [f32; 2]) -> Option<(usize, &mut scene::Model)> {
        let i = self.views.iter().find(|(rect, _)| rect.contains(mouse))?.1;
        Some((i, self.scenes.get_mut(&i)?.as_mut()?))
    }
}
/// `zh_cn`、`zh_tw` 等中文语言都用简体中文正文，其余语言用英文。
fn chinese(host: &dyn ClientHost) -> bool {
    host.client_session()
        .client_language()
        .is_some_and(|lang| lang.starts_with("zh"))
}
fn open(host: &mut dyn ClientHost, page: &str) -> bool {
    // 已经打开时只翻到那一页。
    if CURRENT.with_borrow_mut(|current| {
        let Some(s) = current.as_mut() else {
            return false;
        };
        s.reader.act(if page == entry::CONTENTS {
            Action::Contents
        } else {
            Action::Link(page.into())
        });
        true
    }) {
        return true;
    }
    let book = Book::load(chinese(host));
    let (hand, mark) = if page == entry::CONTENTS {
        PENDING
            .lock()
            .unwrap()
            .take()
            .map(|(h, m)| (Some(h), m))
            .unwrap_or_default()
    } else if let Some(id) = book.target(page) {
        (
            None,
            Bookmark {
                id,
                ..Bookmark::default()
            },
        )
    } else {
        // 演示菜单等有自己的页面，交给下一个打开者。命令写错时给玩家提示。
        if !page.starts_with("buildcraftlib:gui_demo") {
            let _ = host.chat_line(Text::translate(
                "gui.buildcraft.guide.unknown",
                vec![Text::literal(page.to_owned())],
            ));
        }
        return false;
    };
    let mut overlay = None;
    if !host.mod_screen_open("buildcraft") && !host.mod_screen_open_over_menu("buildcraft") {
        overlay = host
            .current_screen()
            .filter(|screen| matches!(screen.id.as_str(), "inventory" | "creative"));
        if overlay.is_none() {
            return false;
        }
    }
    CURRENT.set(Some(ScreenState {
        reader: Reader::new(book, mark.clone()),
        hand,
        saved: mark,
        tick: 0,
        hits: vec![],
        report: None,
        close: false,
        overlay,
        scenes: BTreeMap::new(),
        views: vec![],
        drag: None,
    }));
    true
}
pub fn reset() {
    close();
    entry::reset();
    audit::stop();
    *PENDING.lock().unwrap() = None;
}
fn close() {
    CURRENT.set(None);
}
pub fn tick(host: &mut dyn ClientHost) {
    audit::step(host);
    let reading = CURRENT.with_borrow(Option::is_some);
    entry::tick(&*host, reading);
    if !reading {
        return;
    }
    let zh = chinese(&*host);
    let Some((save, report, closing, overlay)) = CURRENT.with_borrow_mut(|current| {
        let s = current.as_mut()?;
        s.tick = s.tick.wrapping_add(1);
        if s.reader.book.zh != zh {
            s.reader.relocalize(Book::load(zh));
            s.scenes.clear();
        }
        let save = if s.reader.mark != s.saved {
            let mark = s.reader.saved();
            if mark != s.saved {
                s.saved = mark.clone();
                s.hand.map(|h| (h, mark))
            } else {
                None
            }
        } else {
            None
        };
        Some((save, s.report.take(), s.close, s.overlay.clone()))
    }) else {
        return;
    };
    if let Some((hand, mark)) = save {
        wire::send(host, hand, mark);
    }
    if let Some(report) = report {
        let _ = host.chat_line(Text::literal(report));
    }
    let open = match overlay {
        Some(screen) => !closing && host.current_screen() == Some(screen),
        None => {
            if closing {
                host.mod_screen_close("buildcraft");
            }
            host.mod_screen() == Some("buildcraft")
        }
    };
    if !open {
        close();
    }
}
fn input(screen: &ScreenView<'_>, f: impl FnOnce(&mut ScreenState) -> bool) -> bool {
    CURRENT.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.shown_on(screen) && f(s)))
}
impl ScreenState {
    fn shown_on(&self, screen: &ScreenView<'_>) -> bool {
        match &self.overlay {
            Some(under) => under.id == screen.id,
            None => screen.id == "mod",
        }
    }
}
pub fn click(screen: &ScreenView<'_>, button: i32) -> bool {
    input(screen, |s| {
        s.reader.focus = false;
        let hit = s
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(screen.mouse))
            .map(|(_, action)| action.clone());
        match (button, hit) {
            (0, Some(Action::Reset(i))) => {
                if let Some(Some(model)) = s.scenes.get_mut(&i) {
                    model.reset();
                }
            }
            (0, Some(action)) => s.reader.act(action),
            (1, Some(Action::Search)) => {
                s.reader.query.clear();
                s.reader.filter(None);
            }
            // 鼠标侧键。
            (3, _) => s.reader.act(Action::Back),
            (4, _) => s.reader.act(Action::Forward),
            (0 | 1, _) => {
                s.drag = s.view(screen.mouse).map(|(scene, _)| Drag {
                    scene,
                    button,
                    mouse: screen.mouse,
                });
            }
            _ => {}
        }
        true
    }) || (CURRENT.with_borrow(Option::is_none) && entry::press_help(screen, button))
}
pub fn drag(screen: &ScreenView<'_>) -> bool {
    input(screen, |s| {
        if let Some(drag) = &mut s.drag
            && let Some(Some(model)) = s.scenes.get_mut(&drag.scene)
        {
            let delta = [screen.mouse[0] - drag.mouse[0], screen.mouse[1] - drag.mouse[1]];
            drag.mouse = screen.mouse;
            if drag.button == 1 {
                model.pan(delta);
            } else {
                model.rotate(delta);
            }
        }
        true
    })
}
pub fn release(screen: &ScreenView<'_>) -> bool {
    input(screen, |s| {
        s.drag = None;
        true
    })
}
pub fn scroll(screen: &ScreenView<'_>, dy: f64) -> bool {
    dy != 0.
        && input(screen, |s| {
            if let Some((_, model)) = s.view(screen.mouse) {
                model.zoom(dy as f32);
            } else {
                s.reader.act(Action::Turn(if dy < 0. { 1 } else { -1 }));
            }
            true
        })
}
pub fn character(screen: &ScreenView<'_>, c: char) -> bool {
    input(screen, |s| {
        if s.reader.focus {
            s.reader.filter(Some(c));
            true
        } else {
            s.overlay.is_some()
        }
    })
}
pub fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    input(screen, |s| {
        let overlay = s.overlay.is_some();
        let r = &mut s.reader;
        match key.trim_start_matches("key.keyboard.") {
            "escape" if overlay => s.close = true,
            "escape" => return false,
            "f4" => {
                static REPORT_ID: std::sync::atomic::AtomicU32 =
                    std::sync::atomic::AtomicU32::new(0);
                let id = REPORT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                s.report = Some(format!("[{id}] {}", render::describe(s)));
            }
            "backspace" if r.focus => r.filter(None),
            "enter" if r.focus => r.focus = false,
            _ if r.focus => return true,
            "backspace" if r.doc.is_some() => r.act(Action::Back),
            "left" => r.act(Action::Turn(-1)),
            "right" => r.act(Action::Turn(1)),
            "e" => s.close = true,
            // 物品栏还在下面，别让数字键和丢弃键作用到它。
            _ => return overlay,
        }
        true
    })
}
/// 从物品栏打开时，先盖住物品栏再画书。返回真时原界面不再绘制。
pub fn cover(event: &mut ScreenRenderPreEvent<'_>) -> bool {
    let covered = CURRENT.with_borrow(|current| {
        current
            .as_ref()
            .is_some_and(|s| s.overlay.is_some() && s.shown_on(&event.screen))
    });
    if covered {
        let [w, h] = event.draw.size();
        event.draw.fill([0., 0., w, h], 0xc8101010);
    }
    covered
}
pub fn draw(host: &dyn ClientHost, e: &mut ScreenRenderPostEvent<'_>) {
    let Some(mut s) = CURRENT.take() else {
        entry::draw_help(e);
        return;
    };
    if s.shown_on(&e.screen) && (s.overlay.is_some() || host.mod_screen() == Some("buildcraft")) {
        render::paint(host, e.draw, e.screen.mouse, &mut s);
    }
    CURRENT.set(Some(s));
}

/// 取本次短窗口内每种回调的最大耗时。取满表示窗口不完整，验收必须拒绝。
pub fn peak(host: &mut dyn ServerHost, stop: bool) -> Result<String, String> {
    let entries = host.event_trace_take();
    if stop {
        host.event_trace_stop();
    }
    let mut peaks = std::collections::BTreeMap::<String, u64>::new();
    for e in &entries {
        if e.mod_id == "buildcraft" {
            let p = peaks.entry(e.hook_name.clone()).or_default();
            *p = (*p).max(e.nanos);
        }
    }
    Ok(format!("samples={} ns={peaks:?}", entries.len()))
}
