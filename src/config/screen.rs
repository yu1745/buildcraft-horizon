//! BCCE 的三个全屏 Screen。没有方块、容器或槽位，复用 WP03 的 Rect 和原版按钮。
use super::*;
use crate::gui::pos::Rect;
use std::collections::BTreeSet;
const RELEASE: &str = "buildcraft/update.properties";
const IGNORE: &str = "buildcraft/ignored-version.txt";
const WHITE: u32 = 0xffffffff;
const GREY: u32 = 0xffbbbbbb;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Config,
    Updates,
    Warning,
}
#[derive(Clone)]
enum Action {
    Tab(usize),
    Branch(String),
    Leaf(String),
    Search,
    Edit(usize),
    Reset(usize),
    ResetAll(bool),
    Accept,
    Cancel,
    Save,
    Close,
    Updates,
    Check,
    Ignore,
    Clear,
    Auto,
    Copy,
}
thread_local! {
 static OPEN:Cell<Option<Page>>=const{Cell::new(None)};
 static CLOSE:Cell<bool>=const{Cell::new(false)};
 static UI:Cell<Option<Editor>>=const{Cell::new(None)};
 static ENTERED:Cell<bool>=const{Cell::new(false)};
 static SEQUENCE:Cell<i32>=const{Cell::new(0)};
 static REQUEST_SAVE:Cell<bool>=const{Cell::new(false)};
 static SHOWN:Cell<bool>=const{Cell::new(false)};
}
pub fn command(msg: &str) -> bool {
    let page = match msg.trim() {
        "bc config" | "bc logging" => Page::Config,
        "bc updates" => Page::Updates,
        "bc warning" => Page::Warning,
        _ => return false,
    };
    OPEN.set(Some(page));
    true
}
fn version(s: &str) -> Option<(u64, u64, u64)> {
    let parts = s
        .split('.')
        .map(|x| x.parse::<u64>())
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if !(2..=4).contains(&parts.len()) || parts[0] == 0 {
        return None;
    }
    let n = parts[1]
        .checked_mul(100)?
        .checked_add(parts.get(2).copied().unwrap_or(0))?;
    (n > 0).then_some((parts[0], n, parts.get(3).copied().unwrap_or(0)))
}
fn release(host: &dyn ClientHost) -> Option<[String; 3]> {
    let raw = file(host, RELEASE).ok()?;
    let read = |k: &str| {
        raw.lines()
            .find_map(|s| s.strip_prefix(k))
            .map(str::to_owned)
    };
    let info = [
        read("currentVersion=")?,
        read("latestVersion=")?,
        read("target=")?,
    ];
    let latest = version(&info[1])?;
    if latest <= version(&info[0])?
        || info[2] != "1.21.1-neoforge"
        || version(file(host, IGNORE).unwrap_or_default().trim()).is_some_and(|v| v >= latest)
    {
        return None;
    }
    Some(info)
}
pub fn entering() {
    REQUEST_SAVE.set(false);
    UI.set(None);
    ENTERED.set(!SHOWN.get());
}
/// 加载画面有遮罩，宿主不允许打开模组屏幕。只在第一帧世界内容出现后请求一次。
pub fn world_frame() {
    if ENTERED.replace(false) {
        OPEN.set(Some(Page::Warning));
    }
}
fn automatic() -> bool {
    let v = snapshot();
    !SHOWN.get() && v[AUTO] == "true" && v[NOTIFY] == "true"
}
pub fn tick(host: &mut dyn ClientHost) {
    if CLOSE.replace(false) {
        host.mod_screen_close(MOD);
        UI.set(None)
    }
    if REQUEST_SAVE.replace(false) && let Some(mut editor) = UI.take() {
        editor.saving = network::request(host, editor.session, Some((&editor.original, &editor.draft)));
        if !editor.saving {
            editor.notice = tr(host, "server_unavailable");
        }
        UI.set(Some(editor));
    }
    let Some(page) = OPEN.take() else { return };
    if page == Page::Warning && !automatic() {
        return;
    }
    let info = release(host);
    if (page == Page::Warning && info.is_none()) || !host.mod_screen_open(MOD) {
        return;
    }
    if page == Page::Warning {
        SHOWN.set(true)
    }
    let connected = host.local_player().is_some();
    let mut original = defaults();
    original.extend(if connected { client_file(host) } else { saved(host) });
    let session = SEQUENCE.get().wrapping_add(1);
    SEQUENCE.set(session);
    let requested = page == Page::Config && connected && network::request(host, session, None);
    let mut e = Editor {
        page,
        session,
        connected,
        server: None,
        saving: false,
        info,
        original: original.clone(),
        draft: original,
        tab: 0,
        expanded: BTreeSet::new(),
        cat: String::new(),
        query: String::new(),
        focus: None,
        replace: false,
        hits: vec![],
        notice: if page == Page::Config && connected {
            tr(host, if requested { "server_loading" } else { "server_unavailable" })
        } else { String::new() },
        confirm: None,
        tree: vec![],
        rows: vec![],
        offset: [0; 2],
        max: [0; 2],
        left: 0.,
        dirty: false,
        invalid: BTreeSet::new(),
        back: None,
    };
    e.rebuild();
    UI.set(Some(e));
}
struct ServerValues {
    editable: bool,
    active: Values,
    overrides: BTreeSet<String>,
}
pub(super) fn server_reply(reply: network::Reply) {
    let Some(mut editor) = UI.take() else { return };
    if editor.session != reply.session {
        UI.set(Some(editor));
        return;
    }
    let was_saving = editor.saving;
    editor.saving = false;
    let active = parse(&reply.active.concat(), false);
    let overrides: BTreeSet<_> = reply.overrides.concat().lines().map(str::to_owned).collect();
    if !was_saving || reply.status == 2 {
        let saved = parse(&reply.saved.concat(), false);
        for d in DEFS.iter().filter(|d| !d.client()) {
            let value = if !reply.editable || overrides.contains(d.key) {
                &active[d.key]
            } else {
                &saved[d.key]
            };
            editor.original.insert(d.key, value.clone());
            editor.draft.insert(d.key, value.clone());
        }
    }
    editor.server = Some(ServerValues { editable: reply.editable, active, overrides });
    editor.notice = match reply.status {
        1 => "server_denied",
        3 => "server_conflict",
        _ => "",
    }.into();
    if was_saving && reply.status == 2 {
        CLOSE.set(true);
    }
    editor.rebuild();
    UI.set(Some(editor));
}

struct Editor {
    page: Page,
    session: i32,
    connected: bool,
    server: Option<ServerValues>,
    saving: bool,
    info: Option<[String; 3]>,
    original: Values,
    draft: Values,
    tab: usize,
    expanded: BTreeSet<String>,
    cat: String,
    query: String,
    focus: Option<usize>,
    replace: bool,
    hits: Vec<(Rect, Action)>,
    notice: String,
    confirm: Option<Action>,
    tree: Vec<(String, bool, bool)>,
    rows: Vec<usize>,
    offset: [usize; 2],
    max: [usize; 2],
    left: f32,
    dirty: bool,
    invalid: BTreeSet<usize>,
    back: Option<Page>,
}
fn with_ui(host: &dyn ClientHost, s: &ScreenView<'_>, f: impl FnOnce(&mut Editor)) -> bool {
    if s.id != "mod" || host.mod_screen() != Some(MOD) {
        return false;
    }
    let Some(mut e) = UI.take() else { return false };
    f(&mut e);
    UI.set(Some(e));
    true
}
fn tr(host: &dyn ClientHost, k: &str) -> String {
    let key = if k.starts_with("gui.") || k.starts_with("options.") || k.starts_with("config.") {
        k.into()
    } else if let Some(part) = k.strip_prefix("u.") {
        format!("gui.buildcraftlib.update.{part}")
    } else {
        format!("gui.buildcraft.configuration.{k}")
    };
    host.translate(&key).unwrap_or_else(|| k.into())
}
fn on(host: &dyn ClientHost, v: &str) -> String {
    tr(
        host,
        if v == "true" {
            "options.on"
        } else {
            "options.off"
        },
    )
}
fn name(host: &dyn ClientHost, k: &str) -> String {
    host.translate(&format!(
        "gui.buildcraft.configuration.category.{}",
        k.to_lowercase().replace(' ', "_")
    ))
    .unwrap_or_else(|| k.into())
}
impl Editor {
    fn editable(&self, d: &Def) -> bool {
        !self.saving && (d.client() || !self.connected || self.server.as_ref()
            .is_some_and(|server| server.editable && !server.overrides.contains(d.key)))
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.tree.clear();
        self.invalid.clear();
        let q = self.query.to_lowercase();
        let mut paths = BTreeSet::new();
        let mut direct = BTreeSet::new();
        for (i, d) in DEFS.iter().enumerate() {
            if self.draft[d.key] != self.original[d.key] && d.validate(&self.draft[d.key]).is_none()
            {
                self.invalid.insert(i);
            }
            if self.tab == 3 || (!d.client() && self.connected && self.server.is_none())
                || d.switch().is_some_and(|k| self.draft[k] != "true") {
                continue;
            }
            if d.tab() == self.tab {
                direct.insert(d.category);
                let mut p = d.category;
                loop {
                    paths.insert(p);
                    let Some((parent, _)) = p.rsplit_once('/') else {
                        break;
                    };
                    p = parent
                }
            }
            if d.key.ends_with("/customGenerationRate")
                && self.draft["buildcraftenergy:worldgen/oil/generationProfile"] != "CUSTOM"
            {
                continue;
            }
            if if q.is_empty() {
                d.tab() == self.tab && d.category == self.cat
            } else {
                d.key.to_lowercase().contains(&q) || d.category.to_lowercase().contains(&q)
            } {
                self.rows.push(i)
            }
        }
        if self.tab == 0 {
            paths.insert("Updates/Actions");
        }
        for path in &paths {
            if path
                .rsplit_once('/')
                .is_some_and(|(p, _)| !self.expanded.contains(p))
            {
                continue;
            }
            let branch = paths
                .iter()
                .any(|other| other.strip_prefix(path).is_some_and(|s| s.starts_with('/')));
            self.tree.push((path.to_string(), branch, false));
            if branch && direct.contains(path) && self.expanded.contains(*path) {
                self.tree.push((path.to_string(), false, true))
            }
        }
        self.dirty = self.original != self.draft;
    }
    fn change(&mut self, host: &dyn ClientHost, a: Action) {
        if self.saving {
            return;
        }
        self.focus = None;
        self.notice.clear();
        match a {
            Action::Tab(t) => {
                self.tab = t;
                self.expanded.clear();
                self.cat.clear();
                self.offset = [0; 2]
            }
            Action::Branch(p) => {
                if !self.expanded.remove(&p) {
                    self.expanded.insert(p);
                }
            }
            Action::Leaf(p) => {
                self.cat = p;
                self.query.clear();
                self.offset[1] = 0
            }
            Action::Search => {
                self.focus = Some(DEFS.len());
                self.replace = true
            }
            Action::Edit(i) => {
                let d = &DEFS[i];
                if !self.editable(d) { return; }
                let val = &self.draft[d.key];
                match d.kind {
                    Kind::Bool => {
                        self.draft.insert(d.key, (val != "true").to_string());
                    }
                    Kind::Choice(c) => {
                        let mut choices = c.split_whitespace().cycle();
                        let next = choices
                            .by_ref()
                            .take(c.split_whitespace().count())
                            .position(|v| v == val)
                            .and_then(|_| choices.next())
                            .unwrap_or(d.default);
                        self.draft.insert(d.key, next.into());
                    }
                    _ => {
                        self.focus = Some(i);
                        self.replace = true
                    }
                }
            }
            Action::Reset(i) => {
                let d = &DEFS[i];
                if self.editable(d) {
                    self.draft.insert(d.key, d.default.into());
                }
            }
            Action::ResetAll(all) => self.confirm = Some(Action::ResetAll(all)),
            Action::Cancel => self.confirm = None,
            Action::Accept => match self.confirm.take() {
                Some(Action::Save) => self.save(host),
                Some(Action::ResetAll(all)) => {
                    for d in DEFS {
                        if self.editable(d) && (all
                            || (d.tab() == self.tab
                                && (self.cat.is_empty() || d.category == self.cat)))
                        {
                            self.draft.insert(d.key, d.default.into());
                        }
                    }
                }
                _ => {}
            },
            Action::Save => {
                if !self.invalid.is_empty() {
                    self.notice = tr(host, "invalid_number")
                } else if DEFS.iter().any(|d| {
                    d.policy != Policy::Live
                        && self.draft[d.key] != self.original[d.key]
                        && self.draft[d.key] != *self.server.as_ref().and_then(|s| s.active.get(d.key))
                            .unwrap_or(&snapshot()[d.key])
                }) {
                    self.confirm = Some(Action::Save)
                } else {
                    self.save(host)
                }
            }
            Action::Updates => {
                self.back = Some(self.page);
                self.page = Page::Updates
            }
            Action::Close => {
                if let Some(back) = self.back.take() {
                    self.page = back
                } else {
                    CLOSE.set(true)
                }
            }
            Action::Check => {
                self.info = release(host);
                if self.info.is_some() && self.draft[NOTIFY] == "true" {
                    self.page = Page::Warning;
                    self.back = None;
                    SHOWN.set(true)
                } else {
                    self.notice = tr(host, "offline")
                }
            }
            Action::Clear => {
                if write(host, IGNORE, "").is_ok() {
                    self.notice = tr(host, "u.settings.reset_done")
                } else {
                    self.notice = tr(host, "update_reset_failed")
                }
            }
            Action::Ignore => {
                if let Some(info) = &self.info {
                    if write(host, IGNORE, &info[1]).is_ok() {
                        CLOSE.set(true)
                    } else {
                        self.notice = tr(host, "update_reset_failed")
                    }
                }
            }
            Action::Auto => {
                let mut next = self.original.clone();
                next.insert(AUTO, (next[AUTO] != "true").to_string());
                match commit(host, &self.original, &next, false) {
                    Ok(()) => {
                        self.draft.insert(AUTO, next[AUTO].clone());
                        self.original = next
                    }
                    Err(e) => self.notice = e,
                }
            }
            Action::Copy => {
                if let Some(info) = &self.info {
                    self.notice = format!(
                        "https://github.com/BCCE-team/BuildCraft/releases/tag/{}",
                        info[1]
                    );
                }
            }
        }
        self.rebuild()
    }
    fn save(&mut self, host: &dyn ClientHost) {
        if let Err(e) = commit(host, &self.original, &self.draft, !self.connected) {
            self.notice = e;
            return;
        }
        if self.connected && DEFS.iter().any(|d| !d.client() && self.original[d.key] != self.draft[d.key]) {
            for d in DEFS.iter().filter(|d| d.client()) {
                self.original.insert(d.key, self.draft[d.key].clone());
            }
            REQUEST_SAVE.set(true);
        } else {
            CLOSE.set(true);
        }
    }
    fn edit(&mut self, c: Option<char>) {
        let Some(i) = self.focus else { return };
        let text = if let Some(d) = DEFS.get(i) {
            self.draft.entry(d.key).or_default()
        } else {
            &mut self.query
        };
        if self.replace {
            text.clear();
            self.replace = false
        }
        if let Some(ch) = c {
            if text.len() < 4096 && !ch.is_control() {
                text.push(ch)
            }
        } else {
            text.pop();
        }
        if i == DEFS.len() {
            self.offset[1] = 0
        }
        self.rebuild()
    }
}
pub fn click(host: &dyn ClientHost, s: &ScreenView<'_>) -> bool {
    with_ui(host, s, |e| {
        if let Some((_, a)) = e.hits.iter().rev().find(|(r, _)| r.contains(s.mouse)) {
            e.change(host, a.clone());
            e.hits.clear()
        } else {
            e.focus = None
        }
    })
}
pub fn key(host: &dyn ClientHost, s: &ScreenView<'_>, k: &str) -> bool {
    let mut taken = true;
    with_ui(host, s, |e| match k.rsplit('.').next().unwrap_or(k) {
        "escape" => {
            if e.confirm.is_some() {
                e.confirm = None
            } else {
                taken = false
            }
        }
        "backspace" => e.edit(None),
        "enter" => e.focus = None,
        _ => {}
    }) && taken
}
pub fn typed(host: &dyn ClientHost, s: &ScreenView<'_>, c: char) -> bool {
    with_ui(host, s, |e| e.edit(Some(c)))
}
pub fn scroll(host: &dyn ClientHost, s: &ScreenView<'_>, dy: f64) -> bool {
    with_ui(host, s, |e| {
        if e.confirm.is_none() {
            let i = usize::from(s.mouse[0] > e.left);
            e.offset[i] = e.offset[i]
                .saturating_add_signed((-dy) as isize)
                .min(e.max[i]);
        }
    })
}
fn center(d: &mut dyn DrawContext, text: &str, x: f32, y: f32, color: u32) {
    let x = (x - d.text_width(text) / 2.).ceil();
    d.text(text, [x, y], color, true)
}
fn label(d: &mut dyn DrawContext, text: &str, x: f32, y: f32, w: f32, color: u32) {
    if d.text_width(text) <= w {
        d.text(text, [x, y], color, true);
        return;
    }
    let mut end = text.len().min(w.max(0.) as usize);
    while !text.is_char_boundary(end) {
        end -= 1
    }
    while end > 0 && d.text_width(&text[..end]) > w - 9. {
        end = text[..end].char_indices().next_back().map_or(0, |(i, _)| i)
    }
    d.text(&format!("{}...", &text[..end]), [x, y], color, true)
}
fn frame(d: &mut dyn DrawContext, r: Rect, outer: u32, inner: u32) {
    d.fill(r.array(), outer);
    d.fill(r.grow(-1.).array(), inner)
}
pub fn draw(host: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    with_ui(host, s, |e| {
        e.hits.clear();
        let [w, h] = d.size();
        let (x, y) = ((w / 2.).floor(), (h / 2.).floor());
        let m = s.mouse;
        if e.page == Page::Config {
            e.config(host, d, m, w, h);
            return;
        }
        host.apply_screen_blur();

        if e.page == Page::Updates {
            let bw = 360f32.min(w - 40.);
            center(d, &tr(host, "u.settings.title"), x, y - 82., WHITE);
            center(
                d,
                &tr(host, "u.settings.description"),
                x,
                y - 62.,
                0xffc0c0c0,
            );
            for (i, (k, a)) in [
                ("u.settings.automatic", Action::Auto),
                ("u.settings.check_now", Action::Check),
                ("u.settings.reset_ignored", Action::Clear),
                ("gui.done", Action::Close),
            ]
            .into_iter()
            .enumerate()
            {
                let text = tr(host, k).replace("%s", &on(host, &e.draft[AUTO]));
                e.button(
                    d,
                    m,
                    Rect::new(x - bw / 2., y - 32. + 26. * i as f32, bw, 20.),
                    &text,
                    a,
                );
            }
        } else if let Some(info) = e.info.clone() {
            d.fill([0., 0., w, h], 0x66000000);
            for (k, dy, color, arg) in [
                ("title", 0., WHITE, ""),
                ("description", 26., 0xffc0c0c0, ""),
                ("installed", 58., WHITE, &info[0][..]),
                ("latest", 76., 0xffffff55, &info[1]),
                ("target", 96., 0xffa0a0a0, &info[2]),
            ] {
                center(
                    d,
                    &tr(host, &format!("u.{k}")).replace("%s", arg),
                    x,
                    y - 105. + dy,
                    color,
                )
            }
            let bw = ((w - 32.).min(600.) - 8.) / 2.;
            for (i, (k, a)) in [
                ("open", Action::Copy),
                ("settings", Action::Updates),
                ("ignore", Action::Ignore),
                ("continue", Action::Close),
            ]
            .into_iter()
            .enumerate()
            {
                e.button(
                    d,
                    m,
                    Rect::new(
                        if i % 2 == 0 { x - bw - 4. } else { x + 4. },
                        y + 10. + 26. * (i / 2) as f32,
                        bw,
                        20.,
                    ),
                    &tr(host, &format!("u.{k}")),
                    a,
                )
            }
        }
        center(d, &e.notice, x, h - 28., 0xff55ff55);
    });
}
impl Editor {
    fn button(&mut self, d: &mut dyn DrawContext, m: [f32; 2], r: Rect, label: &str, a: Action) {
        let _ = d.widget_button(r.array(), &Text::literal(label), true, r.contains(m));
        // 保留原版控件的悬停、无障碍标签和窄屏滚动。BCCE 字形经光照后为 252/62。
        let width = d.text_width(label);
        if width <= r.w - 4. {
            let x = r.x + (r.w / 2.).floor() - (width / 2.).floor();
            let y = r.y + ((r.h - 8.) / 2.).floor();
            d.text(label, [x + 1., y + 1.], 0xff3e3e3e, false);
            d.text(label, [x, y], 0xfffcfcfc, false);
        }
        self.hits.push((r, a));
    }
    fn config(
        &mut self,
        host: &dyn ClientHost,
        d: &mut dyn DrawContext,
        m: [f32; 2],
        w: f32,
        h: f32,
    ) {
        let left = (w / 4.).floor().clamp(78., 180.);
        self.left = left + 10.;
        let x = left + 15.;
        let bottom = h - 48.;
        let right = w - 19.;
        let tw = ((w - 23.) / 4.).floor();
        let bw = ((w - 40.) / 4.).floor().clamp(48., 116.);
        let tabs = [
            "client",
            "world",
            "balance",
            if self.tab == 3 { "bcce" } else { "addons" },
        ];
        d.fill([0., 0., w, h], 0xa8000000);
        center(
            d,
            &tr(
                host,
                if self.tab == 3 {
                    "addons_title"
                } else {
                    "title"
                },
            ),
            w / 2.,
            7.,
            WHITE,
        );
        for (i, k) in tabs.iter().enumerate() {
            let r = Rect::new(8. + (tw + 2.) * i as f32, 22., tw, 20.);
            let (outer, inner) = if i == self.tab {
                (0xff8a8a8a, 0xe01c1c1c)
            } else if r.contains(m) {
                (0xff666666, 0xdd202020)
            } else {
                (0xff4f4f4f, 0xd8121212)
            };
            frame(d, r, outer, inner);
            center(
                d,
                &tr(host, k),
                r.center()[0],
                28.,
                if i == self.tab { WHITE } else { 0xffe0e0e0 },
            );
            self.hits
                .push((r, Action::Tab(if i == 3 && self.tab == 3 { 0 } else { i })));
        }
        let r = Rect::new(8., 47., w - 16., 18.);
        frame(
            d,
            r,
            if self.focus == Some(DEFS.len()) {
                WHITE
            } else {
                0xffa0a0a0
            },
            0xff000000,
        );
        self.hits.push((r, Action::Search));
        if self.query.is_empty() && self.focus != Some(DEFS.len()) {
            d.text(&tr(host, "search"), [12., 52.], 0xff868686, true)
        } else {
            label(d, &self.query, 12., 52., w - 24., WHITE)
        }
        frame(
            d,
            Rect::new(6., 70., left + 4., bottom - 70.),
            0xff555555,
            0xed080808,
        );
        d.fill([x - 3., 70., w - x - 3., bottom - 70.], 0xb51b1b1b);
        let title = if !self.query.is_empty() {
            tr(host, "search_results")
        } else if self.cat.is_empty() {
            tr(host, tabs[self.tab])
        } else {
            self.cat
                .split('/')
                .map(|s| name(host, s))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        label(d, &title, x, 76., right - x, WHITE);
        let visible = [
            ((bottom - 78.) / 20.) as usize,
            ((bottom - 98.) / 32.) as usize,
        ];
        for (i, total) in [self.tree.len(), self.rows.len()].into_iter().enumerate() {
            self.max[i] = total.saturating_sub(visible[i]);
            self.offset[i] = self.offset[i].min(self.max[i]);
            if self.max[i] > 0 {
                let (a, t) = if i == 0 {
                    (left, 74.)
                } else {
                    (right + 3., 94.)
                };
                let height = bottom - 4. - t;
                let thumb = (height * visible[i] as f32 / total as f32).round().max(12.);
                d.fill([a, t, 6., height], 0xff080808);
                d.fill(
                    [
                        a,
                        t + ((height - thumb) * self.offset[i] as f32 / self.max[i] as f32).round(),
                        6.,
                        thumb,
                    ],
                    0xff777777,
                )
            }
        }
        for (i, (path, branch, general)) in self
            .tree
            .iter()
            .skip(self.offset[0])
            .take(visible[0])
            .enumerate()
        {
            let depth = path.matches('/').count() + usize::from(*general);
            let a = 9. + depth as f32 * 14.;
            let y = 74. + 20. * i as f32;
            let r = Rect::new(a, y, left - 3. - a, 19.);
            let selected = !branch && self.cat == *path && self.query.is_empty();
            d.fill(
                r.array(),
                if selected {
                    0xff373737
                } else if r.contains(m) {
                    0xff282828
                } else {
                    0xff141414
                },
            );
            if *branch {
                for j in 0..4 {
                    let j = j as f32;
                    if self.expanded.contains(path) {
                        for dx in [j, 6. - j] {
                            d.fill([a + 5. + dx, y + 6. + j, 1., 2.], GREY)
                        }
                    } else {
                        for dy in [j, 6. - j] {
                            d.fill([a + 5. + j, y + 6. + dy, 2., 1.], GREY)
                        }
                    }
                }
            }
            let title = if *general {
                tr(host, "general")
            } else {
                name(host, path.rsplit('/').next().unwrap_or(path))
            };
            label(
                d,
                &title,
                a + 17.,
                y + 6.,
                r.w - 20.,
                if selected { WHITE } else { 0xffe0e0e0 },
            );
            self.hits.push((
                r,
                if *branch {
                    Action::Branch(path.clone())
                } else {
                    Action::Leaf(path.clone())
                },
            ));
        }
        if self.cat == "Updates/Actions" && self.query.is_empty() {
            self.button(
                d,
                m,
                Rect::new(x, 94., right - x, 20.),
                &tr(host, "u.settings.title"),
                Action::Updates,
            )
        } else if self.rows.is_empty() {
            d.text(
                &tr(
                    host,
                    if self.tab == 3 {
                        "empty_section"
                    } else if self.query.is_empty() {
                        "select_category"
                    } else {
                        "empty"
                    },
                ),
                [x, 102.],
                GREY,
                true,
            )
        }
        let vw = ((right - x) / 3.).floor().clamp(48., 118.);
        let vx = right - 32. - vw;
        let mut hover = None;
        for row in 0..visible[1] {
            let Some(&i) = self.rows.get(self.offset[1] + row) else {
                break;
            };
            let def = &DEFS[i];
            let y = 94. + row as f32 * 32.;
            let r = Rect::new(x, y, right - x, 30.);
            let val = &self.draft[def.key];
            let lang = def.lang();
            let title = host
                .translate(&format!("{lang}.name"))
                .unwrap_or_else(|| {
                    let suffix = def.key.rsplit('/').next().unwrap_or(def.key);
                    if def.key.starts_with("buildcraft:balance/") {
                        tr(host, &format!("balance.{suffix}"))
                    } else {
                        suffix.into()
                    }
                });
            let desc = if let Some(server) = self.server.as_ref().filter(|_| !def.client()) {
                if server.overrides.contains(def.key) {
                    tr(host, "server_world_override")
                } else if let Some(active) = server.active.get(def.key).filter(|v| *v != val) {
                    tr(host, "server_active").replace("%s", active)
                } else {
                    host.translate(&format!("{lang}.description")).unwrap_or_else(||
                        tr(host, "balance_default").replace("%s", def.default))
                }
            } else {
                host.translate(&format!("{lang}.description")).unwrap_or_else(||
                        tr(host, "balance_default").replace("%s", def.default))
            };
            let editable = self.editable(def);
            d.fill(r.array(), 0x702f302e);
            let color = if self.invalid.contains(&i) {
                0xffff7777
            } else if *val != self.original[def.key] {
                0xffffd475
            } else {
                WHITE
            };
            label(d, &title, x + 4., y + 4., vx - x - 8., color);
            label(d, &desc, x + 4., y + 16., vx - x - 8., 0xffaaaaaa);
            let reset = Rect::new(right - 19., y + 4., 19., 20.);
            let _ = d.widget_button(
                reset.array(),
                &Text::literal("R"),
                editable && val != def.default,
                reset.contains(m),
            );
            if editable { self.hits.push((reset, Action::Reset(i))); }
            let box_r = Rect::new(vx, y + 4., vw, 20.);
            match def.kind {
                Kind::Bool | Kind::Choice(_) => {
                    let text = if matches!(def.kind, Kind::Bool) {
                        on(host, val)
                    } else {
                        host.translate(&format!("{lang}.name.choice.{}", val.to_lowercase()))
                            .unwrap_or_else(|| val.clone())
                    };
                    let _ = d.widget_button(
                        box_r.array(),
                        &Text::literal(text),
                        editable,
                        box_r.contains(m),
                    );
                }
                _ => {
                    frame(
                        d,
                        box_r,
                        if self.focus == Some(i) { WHITE } else { GREY },
                        0xff000000,
                    );
                    label(d, val, vx + 4., y + 10., vw - 8., color)
                }
            }
            if editable { self.hits.push((box_r, Action::Edit(i))); }
            if r.contains(m) {
                hover = Some((i, title, desc))
            }
        }
        let hint = if self.notice.is_empty() {
            tr(host, "dialog.editor_hint")
        } else {
            tr(host, &self.notice)
        };
        label(
            d,
            &hint,
            8.,
            h - 40.,
            w - 16.,
            if self.notice.is_empty() {
                GREY
            } else {
                0xffff8888
            },
        );
        for (a, k, action) in [
            (8., "reset_all", Action::ResetAll(true)),
            (
                16. + bw,
                if self.cat.is_empty() {
                    "reset_section"
                } else {
                    "reset_category"
                },
                Action::ResetAll(false),
            ),
            (w - 2. * bw - 12., "gui.cancel", Action::Close),
            (w - bw - 8., "gui.done", Action::Save),
        ] {
            self.button(d, m, Rect::new(a, h - 25., bw, 20.), &tr(host, k), action)
        }
        if let Some(a) = self.confirm.clone() {
            self.hits.clear();
            d.fill([0., 0., w, h], 0x99000000);
            let ww = (w - 16.).min(340.);
            let l = (w - ww) / 2.;
            let top = h / 2. - 50.;
            frame(d, Rect::new(l, top, ww, 100.), 0xff767676, 0xff161616);
            let save = matches!(a, Action::Save);
            label(
                d,
                &tr(
                    host,
                    if save {
                        "dialog.restart.title"
                    } else {
                        "reset_confirm"
                    },
                ),
                l + 12.,
                top + 10.,
                ww - 24.,
                WHITE,
            );
            for (j, p, k) in [(0., Policy::World, "world"), (1., Policy::Restart, "game")] {
                let count = DEFS
                    .iter()
                    .filter(|d| d.policy == p && self.original[d.key] != self.draft[d.key])
                    .count();
                if save && count > 0 {
                    label(
                        d,
                        &tr(host, &format!("dialog.restart.{k}")).replace("%s", &count.to_string()),
                        l + 12.,
                        top + 30. + 15. * j,
                        ww - 24.,
                        0xffffd475,
                    )
                }
            }
            self.button(
                d,
                m,
                Rect::new(l + 10., top + 72., ww / 2. - 15., 20.),
                &tr(host, "gui.cancel"),
                Action::Cancel,
            );
            self.button(
                d,
                m,
                Rect::new(w / 2. + 5., top + 72., ww / 2. - 15., 20.),
                &tr(host, if save { "dialog.save" } else { "dialog.reset" }),
                Action::Accept,
            )
        } else if let Some((i, title, desc)) = hover {
            let def = &DEFS[i];
            let width = (w - 12.).min(320.);
            let a = if m[0] + width + 13. < w {
                m[0] + 9.
            } else {
                (m[0] - width - 9.).max(4.)
            };
            let top = (m[1] + 10.).min(h - 88.);
            frame(d, Rect::new(a, top, width, 84.), 0xff767676, 0xff161616);
            let policy = match def.policy {
                Policy::World => "world_restart",
                Policy::Restart => "restart",
                Policy::Live => "live",
            };
            let limits = match def.kind {
                Kind::Int(a, b) => format!("{a}..{b}"),
                Kind::Decimal(a, b) => format!("{a}..{b}"),
                Kind::Choice(c) => c.into(),
                _ => String::new(),
            };
            for (j, text) in [
                title,
                desc,
                format!("{}: {}", tr(host, "default"), def.default),
                format!("{}: {}", tr(host, "effective"), snapshot()[def.key]),
                limits,
                tr(host, &format!("policy.{policy}")),
            ]
            .iter()
            .enumerate()
            {
                label(
                    d,
                    text,
                    a + 6.,
                    top + 5. + 13. * j as f32,
                    width - 12.,
                    if j == 5 { 0xffffd475 } else { WHITE },
                )
            }
        }
    }
}
