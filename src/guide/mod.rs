//! 指南书为非暂停屏幕。WP03 转交打开请求，点击只使用上次绘制的命中区域。
pub mod book;
mod render;
mod wire;
use crate::gui::{guide, pos::Rect};
use book::*;
use mod_api::*;
use std::sync::Mutex;
const ITEM: &str = "buildcraftlib:guide";
struct Guide;
pub fn register(r: &mut dyn Registrar) {
    let key = r.item_key(ITEM);
    r.item_part(key, Guide);
    guide::register(open);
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
            guide::show("buildcraft:contents");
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
}
fn open(host: &mut dyn ClientHost, page: &str) -> bool {
    let zh = host.client_session().client_language().as_deref() == Some("zh_cn");
    let book = Book::load(zh);
    let (hand, mark) = if page == "buildcraft:contents" {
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
        return false;
    };
    if !host.mod_screen_open("buildcraft") {
        return false;
    }
    CURRENT.set(Some(ScreenState {
        reader: Reader::new(book, mark.clone()),
        hand,
        saved: mark,
        tick: 0,
        hits: vec![],
        report: None,
        close: false,
    }));
    true
}
pub fn reset() {
    CURRENT.set(None);
    *PENDING.lock().unwrap() = None;
}
pub fn tick(host: &mut dyn ClientHost) {
    let Some((save, report, close)) = CURRENT.with_borrow_mut(|current| {
        let s = current.as_mut()?;
        s.tick = s.tick.wrapping_add(1);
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
        Some((save, s.report.take(), s.close))
    }) else {
        return;
    };
    if let Some((hand, mark)) = save {
        wire::send(host, hand, mark);
    }
    if let Some(report) = report {
        let _ = host.chat_line(Text::literal(report));
    }
    if close {
        host.mod_screen_close("buildcraft");
    }
    if host.mod_screen() != Some("buildcraft") {
        reset();
    }
}
fn input(screen: &ScreenView<'_>, f: impl FnOnce(&mut ScreenState) -> bool) -> bool {
    screen.id == "mod" && CURRENT.with_borrow_mut(|slot| slot.as_mut().is_some_and(f))
}
pub fn click(screen: &ScreenView<'_>, button: i32) -> bool {
    input(screen, |s| {
        s.reader.focus = false;
        if let Some((_, a)) = s
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(screen.mouse))
        {
            if button == 0 {
                s.reader.act(a.clone());
            } else if button == 1 && *a == Action::Search {
                s.reader.query.clear();
                s.reader.filter(None);
            }
        }
        true
    })
}
pub fn scroll(screen: &ScreenView<'_>, dy: f64) -> bool {
    dy != 0.
        && input(screen, |s| {
            s.reader.act(Action::Turn(if dy < 0. { 1 } else { -1 }));
            true
        })
}
pub fn character(screen: &ScreenView<'_>, c: char) -> bool {
    input(screen, |s| {
        if s.reader.focus {
            s.reader.filter(Some(c));
            true
        } else {
            false
        }
    })
}
pub fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    input(screen, |s| {
        let r = &mut s.reader;
        match key.trim_start_matches("key.keyboard.") {
            "escape" => return false,
            "f4" => {
                static REPORT_ID: std::sync::atomic::AtomicU32 =
                    std::sync::atomic::AtomicU32::new(0);
                let id = REPORT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                s.report = Some(format!("[{id}] {}", render::describe(r)));
            }
            "backspace" if r.focus => r.filter(None),
            "enter" if r.focus => r.focus = false,
            _ if r.focus => return true,
            "backspace" if r.doc.is_some() => r.act(Action::Back),
            "left" => r.act(Action::Turn(-1)),
            "right" => r.act(Action::Turn(1)),
            "e" => s.close = true,
            _ => return false,
        }
        true
    })
}
pub fn draw(host: &dyn ClientHost, e: &mut ScreenRenderPostEvent<'_>) {
    if e.screen.id != "mod" || host.mod_screen() != Some("buildcraft") {
        return;
    }
    let Some(mut s) = CURRENT.take() else {
        return;
    };
    render::paint(host, e.draw, e.screen.mouse, &mut s);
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
