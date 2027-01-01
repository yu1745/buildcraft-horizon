//! 与宿主无关。表内每行独立，正文延迟到第一次访问该条目时解析。
use std::collections::{BTreeMap, BTreeSet};
type S = &'static str;
#[derive(Debug)]
pub struct Entry {
    pub id: S,
    pub kind: S,
    pub group: S,
    pub listed: bool,
    pub item: S,
    pub statement: S,
    pub nbt: S,
    pub title: S,
    pub body: S,
}
#[derive(Debug)]
pub struct Stack {
    pub id: S,
    pub count: u32,
    pub nbt: S,
}
impl Stack {
    fn parse(s: S) -> Option<Self> {
        let mut f = s.splitn(3, '*');
        let id = f.next()?;
        let count = f.next()?.parse().ok()?;
        (count > 0 && id.contains(':')).then_some(Self {
            id,
            count,
            nbt: f.next()?,
        })
    }
    pub fn choices(&self) -> Vec<&'static str> {
        let values = include_str!("tags.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .find_map(|(tag, values)| (tag == self.id).then_some(values))
            .unwrap_or(self.id);
        values.split('|').collect()
    }
}
#[derive(Debug)]
pub struct Recipe {
    pub id: S,
    /// 两列布局，带能量读数：组装、编程和集成。
    pub assembly: bool,
    /// 只由 `<recipe_id>` 点名。编程和集成的产物共用物品 id，自动列出会混在一起。
    pub explicit: bool,
    pub energy: i64,
    pub result: Stack,
    pub slots: Vec<Option<Stack>>,
}
impl Recipe {
    fn parse(line: S) -> Option<Self> {
        let mut f = line.split('\t');
        let id = f.next()?;
        let kind = f.next()?;
        let explicit = matches!(kind, "buildcraftsilicon:programming" | "buildcraftsilicon:integration");
        let assembly = explicit || kind == "buildcraftsilicon:assembly";
        let energy = f.next()?.parse().ok()?;
        let result = Stack::parse(f.next()?)?;
        let slots = f
            .map(|s| {
                if s == "-" {
                    Some(None)
                } else {
                    Stack::parse(s).map(Some)
                }
            })
            .collect::<Option<Vec<_>>>()?;
        (slots.len() <= 9 && !slots.is_empty()).then_some(Self {
            id,
            assembly,
            explicit,
            energy,
            result,
            slots,
        })
    }
}
/// 立体图里的一个编号：方块坐标下的范围和说明。
#[derive(Debug)]
pub struct Note {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub text: S,
}
#[derive(Debug)]
pub struct Scene {
    pub id: S,
    pub yaw: f32,
    pub pitch: f32,
    pub blocks: Vec<([i32; 3], S)>,
    pub notes: Vec<Note>,
}
fn triple<T: std::str::FromStr>(words: &mut std::str::SplitWhitespace<'_>) -> Option<[T; 3]> {
    Some([
        words.next()?.parse().ok()?,
        words.next()?.parse().ok()?,
        words.next()?.parse().ok()?,
    ])
}
impl Scene {
    fn parse(line: S, zh: bool) -> Option<Self> {
        let mut f = line.split('\t');
        let id = f.next()?;
        let yaw = f.next()?.parse().ok()?;
        let pitch = f.next()?.parse().ok()?;
        let blocks = f
            .next()?
            .split(';')
            .map(|block| {
                let (_, state) = block.rsplit_once(' ')?;
                Some((triple(&mut block.split_whitespace())?, state))
            })
            .collect::<Option<Vec<_>>>()?;
        let notes = f
            .nth(usize::from(zh))?
            .split('|')
            .map(|note| {
                let mut words = note.split_whitespace();
                let (from, to) = (triple(&mut words)?, triple(&mut words)?);
                let text = note.splitn(7, ' ').nth(6)?;
                Some(Note { from, to, text })
            })
            .collect::<Option<Vec<_>>>()?;
        (!blocks.is_empty()).then_some(Self {
            id,
            yaw,
            pitch,
            blocks,
            notes,
        })
    }
}
/// 立体图在页面上的高度，含上下边。
pub const SCENE_HEIGHT: i32 = 112;
/// 物品、方块（引擎和管道带 `[种类]`）或界面 id 对应的页面。所有语言共用，首次使用时建立。
pub fn topic(key: &str) -> Option<S> {
    static TOPICS: std::sync::LazyLock<BTreeMap<S, S>> = std::sync::LazyLock::new(|| {
        include_str!("topics.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .collect()
    });
    TOPICS.get(key).copied()
}
pub struct Book {
    pub entries: Vec<Entry>,
    pub recipes: Vec<Recipe>,
    pub scenes: Vec<Scene>,
    pub zh: bool,
    labels: BTreeMap<S, S>,
    by_id: BTreeMap<S, usize>,
    by_item: BTreeMap<S, usize>,
}
impl Book {
    pub fn load(zh: bool) -> Self {
        let (pages, lang) = if zh {
            (include_str!("zh_cn.tsv"), include_str!("zh_cn-labels.tsv"))
        } else {
            (include_str!("en_us.tsv"), include_str!("en_us-labels.tsv"))
        };
        let mut book = Self {
            zh,
            entries: vec![],
            recipes: include_str!("recipes.tsv")
                .lines()
                .filter_map(Recipe::parse)
                .collect(),
            scenes: include_str!("scenes.tsv")
                .lines()
                .filter_map(|line| Scene::parse(line, zh))
                .collect(),
            labels: lang.lines().filter_map(|s| s.split_once('\t')).collect(),
            by_id: BTreeMap::new(),
            by_item: BTreeMap::new(),
        };
        for row in pages.lines() {
            let mut fields = row.splitn(9, '\t');
            let [id, kind, group, listed, item, statement, nbt, title, body] =
                std::array::from_fn(|_| fields.next().unwrap_or(""));
            if id.is_empty() || book.by_id.contains_key(id) {
                continue;
            }
            let i = book.entries.len();
            book.by_id.insert(id, i);
            if !item.is_empty() {
                book.by_item.entry(item).or_insert(i);
            }
            book.entries.push(Entry {
                id,
                kind,
                group,
                listed: listed == "1",
                item,
                statement,
                nbt,
                title,
                body,
            });
        }
        book
    }
    pub fn label(&self, k: &str) -> S {
        self.labels.get(k).copied().unwrap_or("")
    }
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.by_id
            .get(id)
            .or_else(|| self.by_item.get(id))
            .and_then(|i| self.entries.get(*i))
    }
    pub fn target(&self, id: &str) -> Option<String> {
        if let Some(e) = self.entry(id).or_else(|| self.entry(topic(id)?)) {
            return Some(e.id.into());
        }
        self.recipes
            .iter()
            .any(|r| {
                r.result.id == id || r.slots.iter().flatten().any(|s| s.choices().contains(&id))
            })
            .then(|| id.to_string())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Turn(i32),
    Jump(usize),
    Link(String),
    Back,
    Forward,
    Contents,
    /// 复位当前布局里的第几个立体图。
    Reset(usize),
    Toggle(u8),
    Sort(u8),
    Search,
}
#[derive(Debug)]
pub enum Kind {
    Text,
    Rich(Vec<(String, u8)>),
    Code,
    Heading(u32, i32),
    Sub,
    Entry(S),
    Link(S),
    Recipe(usize),
    Scene(usize),
    /// 立体图下的编号说明。续行为 0。
    Caption(u32),
    Error,
}
#[derive(Debug)]
pub struct Line {
    pub kind: Kind,
    pub y: i32,
    pub x: i32,
    pub text: String,
    pub action: Option<Action>,
}
#[derive(Default, Debug)]
pub struct Layout {
    pub pages: Vec<Vec<Line>>,
    pub tabs: Vec<(String, u32, usize)>,
    pub title: String,
    y: i32,
    /// 本页末尾还没有内容跟随的标题：首行下标和纵坐标。
    head: Option<(usize, i32)>,
}
pub const COLORS: [u32; 3] = [0xff9dd5c0, 0xfffac174, 0xff27a4dd];
impl Layout {
    fn new_page(&mut self) {
        if self.pages.last().is_none_or(|p| !p.is_empty()) {
            self.pages.push(vec![]);
        }
        self.y = 0;
        self.head = None;
    }
    fn ensure(&mut self, h: i32) {
        if self.pages.is_empty() || self.y + h > 190 {
            self.new_page();
        }
    }
    /// 后面的内容放不下时，把页末的标题一起带到下一页。
    fn carry(&mut self, h: i32) {
        let Some((first, top)) = self.head.take() else {
            return;
        };
        if first == 0 || self.y + h <= 190 {
            return;
        }
        let Some(page) = self.pages.last_mut() else {
            return;
        };
        let old = self.y;
        let mut moved = page.split_off(first);
        for line in &mut moved {
            line.y -= top;
        }
        self.pages.push(moved);
        let last = self.pages.len() - 1;
        if let Some(tab) = self.tabs.last_mut().filter(|tab| tab.2 + 1 == last)
            && self.pages[last].first().is_some_and(|line| tab.0.starts_with(&line.text))
        {
            tab.2 = last;
        }
        self.y = old - top;
    }
    /// 让接下来总高 `h` 的几行留在同一页，连同前面的标题。
    fn reserve(&mut self, h: i32) {
        let head = self.head.map_or(0, |(_, top)| self.y - top);
        let h = h.min(190 - head);
        self.carry(h);
        self.ensure(h);
    }
    fn add(&mut self, kind: Kind, x: i32, text: &str, h: i32, action: Option<Action>) {
        self.carry(h);
        self.ensure(h);
        if let Some(page) = self.pages.last_mut() {
            page.push(Line {
                kind,
                y: self.y,
                x,
                text: text.into(),
                action,
            });
        }
        self.y += h;
    }
    pub fn last(&self) -> usize {
        self.pages.len().saturating_sub(1) / 2
    }
}
fn order(keys: &str, k: &str) -> usize {
    keys.split_whitespace().position(|v| v == k).unwrap_or(100)
}
fn group(e: &Entry) -> usize {
    order(
        match e.kind {
            "action" => "basic automation pipe_plug pipe_item robot robot_station",
            "block" => "engine mining fluid refining automation construction laser robot_control",
            "guide" => "tutorial robot_control",
            "item" => {
                "gear component tool area blueprint robot_control robot_station robot fluid pipe_plug"
            }
            "pipe" => "pipe_item pipe_fluid pipe_power",
            "trigger" => "basic item fluid engine automation pipe_item pipe_fluid pipe_plug robot",
            _ => "",
        },
        e.group,
    )
}
fn module(e: &Entry) -> &str {
    e.id.split(':')
        .next()
        .unwrap_or("")
        .trim_start_matches("buildcraft")
}
impl Book {
    pub fn contents(&self, sort: u8, query: &str) -> Layout {
        let mut layout = Layout {
            pages: vec![vec![], vec![], vec![]],
            ..Layout::default()
        };
        let mut entries: Vec<_> = self.entries.iter().filter(|e| e.listed).collect();
        if !query.is_empty() {
            let q = query.to_lowercase();
            entries.retain(|e| {
                let s = format!("{} {} {} {} {}", e.title, e.id, e.kind, e.group, e.body)
                    .to_lowercase();
                q.split_whitespace().all(|word| s.contains(word))
            });
        }
        if sort == 2 {
            entries.sort_by_cached_key(|e| e.title.to_lowercase());
        } else {
            entries.sort_by_key(|e| {
                (
                    if sort == 1 {
                        order(
                            "core builders energy factory robotics silicon transport compat",
                            module(e),
                        )
                    } else {
                        0
                    },
                    order("guide action block item pipe trigger", e.kind),
                    group(e),
                )
            })
        }
        let mut prev = ("", "");
        for e in entries {
            let (chapter, sub) = if sort == 1 {
                (module(e), e.kind)
            } else {
                (e.kind, e.group)
            };
            if sort != 2 && chapter != prev.0 {
                layout.new_page();
                let label = self.label(&format!(
                    "chapter.{}.{chapter}",
                    if sort == 1 { "submod" } else { "type" }
                ));
                let color = if sort == 1 {
                    COLORS[layout.tabs.len() % 3]
                } else {
                    match chapter {
                        "action" | "pipe" => COLORS[0],
                        "block" | "trigger" => COLORS[1],
                        "item" | "guide" => COLORS[2],
                        _ => {
                            let hash = chapter
                                .encode_utf16()
                                .fold(0u32, |h, v| h.wrapping_mul(31).wrapping_add(v as u32));
                            0xff707070 + (hash & 0x3f3f3f)
                        }
                    }
                };
                layout
                    .tabs
                    .push((label.into(), color, layout.pages.len() - 1));
                layout.add(Kind::Heading(color, 16), 16, label, 19, None);
            }
            if sort != 2 && prev != (chapter, sub) {
                let label = self.label(&format!(
                    "chapter.{}.{sub}",
                    if sort == 1 { "type" } else { "subtype" }
                ));
                layout.ensure(32);
                layout.add(
                    Kind::Sub,
                    32,
                    if label.is_empty() { sub } else { label },
                    15,
                    None,
                );
            }
            layout.add(
                Kind::Entry(e.id),
                32,
                e.title,
                17,
                Some(Action::Link(e.id.into())),
            );
            prev = (chapter, sub);
        }
        if prev.0.is_empty() {
            layout.add(Kind::Text, 0, self.label("contents.no_results"), 17, None);
        }
        layout
    }
}
fn attr<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.split_once(&format!("{k}=\""))?
        .1
        .split_once('"')
        .map(|v| v.0)
}
fn legacy(s: &str) -> String {
    let s = s
        .trim_matches(['{', '}', '(', ')'])
        .split(',')
        .next()
        .unwrap_or("")
        .trim();
    match s {
        "buildcraftcore:engine" => "buildcraftcore:engine_redstone".into(),
        "buildcraftcore:paintbrush" => "buildcraftcore:paintbrush/clean".into(),
        "buildcrafttransport:wire" => "buildcrafttransport:wire/white".into(),
        "buildcraftsilicon:plug_filter" => "buildcraftsilicon:plug/lens".into(),
        _ => s
            .replace("buildcraftcore:gear_", "buildcraftcore:gears/gear_")
            .replace("buildcraftsilicon:plug_", "buildcraftsilicon:plug/")
            .replace("buildcrafttransport:pipe_", "buildcrafttransport:")
            .replace(":cobble_", ":cobblestone_"),
    }
}
fn width(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            'i' | '!' | '.' | ',' | ':' | ';' | '\'' | '|' => 2.,
            'l' | '`' => 3.,
            ' ' | '"' | '*' | '{' | '}' | 'I' | '[' | ']' | 't' | '(' | ')' => 4.,
            'f' | 'k' | '<' | '>' => 5.,
            '@' | '~' => 7.,
            c if c.is_ascii() => 6.,
            _ => 9.,
        })
        .sum()
}
/// 中日韩文字和全角标点之间可以换行。行首不放收尾标点，行尾不放起始标点。
fn breakable(a: char, b: char) -> bool {
    let wide = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}' | '“' | '”');
    (wide(a) || wide(b))
        && !"（《「“【(".contains(a)
        && !"，。、；：？！）》」”】,.;:?!)%".contains(b)
}
fn wrapped(s: &str, w: i32) -> Vec<String> {
    // Font.split 在恰好填满一行时仍保留最后一个完整单词。
    let mut rest = s;
    let mut lines = vec![];
    while !rest.is_empty() {
        let mut used = 0.;
        let mut space = None;
        let mut prev = None;
        let mut end = rest.len();
        for (i, c) in rest.char_indices() {
            if i > 0 && (c == ' ' || prev.is_some_and(|p| breakable(p, c))) {
                space = Some(i);
            }
            prev = Some(c);
            used += width(&rest[i..i + c.len_utf8()]);
            if used > w as f32 {
                end = space
                    .unwrap_or(i)
                    .max(rest.chars().next().unwrap().len_utf8());
                break;
            }
        }
        lines.push(rest[..end].to_owned());
        rest = rest[end..].trim_start();
    }
    lines
}
impl Layout {
    fn heading(&mut self, s: &str, level: usize, color: &mut usize) {
        let indent = (level.min(3) as i32 * 7).min(20);
        let lines = wrapped(s, 144 - indent);
        self.ensure(36.max(lines.len() as i32 * 11 + 6).min(190));
        let c = COLORS[*color % 3];
        *color += 1;
        if level == 0 {
            self.tabs.push((s.into(), c, self.pages.len() - 1));
        }
        let top = (self.pages.last().map_or(0, Vec::len), self.y);
        for (i, line) in lines.iter().enumerate() {
            self.add(
                if i == 0 {
                    Kind::Heading(c, (lines.len() as i32 * 11 + 6).clamp(16, 190 - self.y))
                } else {
                    Kind::Sub
                },
                12 + indent,
                line,
                11,
                None,
            );
        }
        self.y += 7;
        self.head = Some(top);
    }
}
fn inline(mut raw: &str) -> (String, Vec<u8>) {
    let mut plain = String::new();
    let mut styles = vec![];
    let mut style = 0;
    while !raw.is_empty() {
        if let Some((tag, bit)) = [("<bold>", 1), ("</bold>", 1), ("<code>", 2), ("</code>", 2)]
            .into_iter()
            .find(|(t, _)| raw.starts_with(t))
        {
            if tag.starts_with("</") {
                style &= !bit
            } else {
                style |= bit
            }
            raw = &raw[tag.len()..];
        } else if let Some(c) = raw.chars().next() {
            plain.push(c);
            styles.resize(plain.len(), style);
            raw = &raw[c.len_utf8()..];
        }
    }
    (plain, styles)
}
struct Document<'a> {
    book: &'a Book,
    layout: Layout,
    color: usize,
    seen: BTreeSet<usize>,
}
impl Document<'_> {
    fn heading(&mut self, s: &str, level: usize) {
        self.layout.heading(s, level, &mut self.color)
    }
    fn recipes(&mut self, tag: &str, item: &str, level: usize) {
        if item.is_empty() {
            return;
        }
        let mut direct = vec![];
        let mut uses = vec![];
        for (i, r) in self.book.recipes.iter().enumerate() {
            if self.seen.contains(&i) || (r.explicit && tag != "recipe_id") {
                continue;
            }
            if tag == "recipe_id" {
                if r.id == item {
                    direct.push(i)
                }
            } else if r.result.id == item && tag != "usages" {
                direct.push(i)
            } else if matches!(tag, "usages" | "recipes_usages" | "auto")
                && r.slots.iter().flatten().any(|s| {
                    s.id == item
                        || ((s.id.starts_with('#') || s.id.contains('|'))
                            && s.choices().contains(&item))
                })
            {
                uses.push(i)
            }
        }
        if tag == "recipe" {
            direct.truncate(1);
        }
        for (creating, list) in [(true, &direct), (false, &uses)] {
            if list.is_empty() {
                continue;
            }
            if matches!(tag, "recipes_usages" | "auto") {
                if creating
                    || (if tag == "auto" {
                        uses.len() != 1
                    } else {
                        direct.len() != 1
                    })
                {
                    self.layout.new_page();
                }
                let key = format!(
                    "recipe.{}{}",
                    if creating { "create" } else { "use" },
                    if list.len() == 1 { "" } else { ".plural" }
                );
                self.heading(self.book.label(&key), level);
            }
            for &i in list {
                if self.seen.insert(i) {
                    self.layout
                        .add(Kind::Recipe(i), 0, self.book.recipes[i].id, 60, None);
                }
            }
        }
    }
    fn parse(&mut self, body: &str, flags: u8) -> Option<()> {
        let mut sections = vec![];
        let mut code = None;
        for raw in body.split(r"\n") {
            let mut s = raw.trim();
            if let Some(end) = code {
                if s == end {
                    code = None
                } else if !sections.contains(&false) {
                    for line in wrapped(raw, 164) {
                        self.layout.add(Kind::Code, 2, &line, 10, None);
                    }
                }
                continue;
            }
            if s == "<guide_md>" || s == "<json_insn>" {
                code = Some(if s == "<guide_md>" {
                    "</guide_md>"
                } else {
                    "</json_insn>"
                });
                continue;
            }
            if let Some((tag, rest)) = s.strip_prefix('<').and_then(|s| s.split_once('>')) {
                let key = tag
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if matches!(
                    key,
                    "lore" | "hint" | "detail" | "no_lore" | "no_hint" | "no_detail" | "note"
                ) {
                    if tag.starts_with('/') {
                        sections.pop()?;
                    } else {
                        sections.push(match key {
                            "lore" => flags & 1 != 0,
                            "no_lore" => flags & 1 == 0,
                            "hint" => flags & 2 != 0,
                            "no_hint" => flags & 2 == 0,
                            "detail" => false,
                            _ => true,
                        });
                    }
                    s = rest.trim();
                    if s.is_empty() {
                        continue;
                    }
                }
            }
            if sections.contains(&false) || s.starts_with("//") {
                continue;
            }
            if s.is_empty() {
                if self.layout.y > 0 {
                    self.layout.y += 6;
                }
                continue;
            }
            if s.starts_with('#') {
                let title = s.trim_start_matches('#');
                self.heading(title.trim(), s.len() - title.len() - 1);
                continue;
            }
            if s.starts_with("<chapter ") {
                self.heading(
                    attr(s, "name")?,
                    attr(s, "level").and_then(|v| v.parse().ok()).unwrap_or(0),
                );
                continue;
            }
            if s == "<invalid/>" {
                return None;
            }
            if s == "<new_page/>" || s.starts_with("$[special.new_page]") {
                self.layout.new_page();
                continue;
            }
            if s.starts_with("<scene ") {
                let id = attr(s, "id")?;
                let i = self.book.scenes.iter().position(|scene| scene.id == id)?;
                self.layout.y += i32::from(self.layout.y > 0) * 4;
                let notes = self.book.scenes[i].notes.iter();
                let notes: Vec<_> = notes.map(|note| wrapped(note.text, 154)).collect();
                let rows: usize = notes.iter().map(Vec::len).sum();
                self.layout.reserve(SCENE_HEIGHT + rows as i32 * 11);
                self.layout.add(Kind::Scene(i), 0, id, SCENE_HEIGHT, None);
                for (n, lines) in notes.iter().enumerate() {
                    for (row, line) in lines.iter().enumerate() {
                        let number = if row == 0 { n as u32 + 1 } else { 0 };
                        self.layout.add(Kind::Caption(number), 14, line, 11, None);
                    }
                }
                self.layout.y += 4;
                continue;
            }
            if s.starts_with("<link ") {
                let target = attr(s, "to")?;
                let id = if attr(s, "type") == Some("item_stack") {
                    legacy(target)
                } else {
                    target.to_string()
                };
                let e = self.book.entry(&id);
                self.layout.add(
                    Kind::Link(e.map_or("", |e| e.item)),
                    21,
                    e.map_or(id.as_str(), |e| e.title),
                    21,
                    Some(Action::Link(id.clone())),
                );
                continue;
            }
            if let Some(tag) = s
                .strip_prefix('<')
                .and_then(|s| s.split_whitespace().next())
                .filter(|t| {
                    matches!(
                        *t,
                        "recipe" | "recipes" | "usages" | "recipes_usages" | "recipe_id"
                    )
                })
            {
                // 配方 id 不是物品 id，不能套用旧物品名的改写。
                let item = if tag == "recipe_id" {
                    attr(s, "id")?.to_string()
                } else {
                    legacy(attr(s, "stack")?)
                };
                self.recipes(
                    tag,
                    &item,
                    attr(s, "chapter_level")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                );
                continue;
            }
            let mut text = s.replace("&lt;", "<").replace("&gt;", ">");
            let mut target = None;
            if let Some((pre, tail)) = text.split_once('[')
                && let Some((label, tail)) = tail.split_once("](")
                && let Some((to, post)) = tail.split_once(')')
            {
                target = Some(Action::Link(to.into()));
                text = format!("{pre}{label}{post}");
            }
            // 两种正文实际使用的行内样式。按字节保留格式边界，换行后切回 UTF-8 片段。
            let (plain, styles) = inline(&text);
            let mut cursor = 0;
            for line in wrapped(&plain, 168) {
                let start = cursor + plain.get(cursor..)?.find(&line)?;
                cursor = start + line.len();
                let mut runs = Vec::<(String, u8)>::new();
                for (i, c) in line.char_indices() {
                    let style = *styles.get(start + i)?;
                    if let Some((s, last)) = runs.last_mut()
                        && *last == style
                    {
                        s.push(c)
                    } else {
                        runs.push((c.to_string(), style))
                    }
                }
                let kind = if runs.iter().any(|r| r.1 != 0) {
                    Kind::Rich(runs)
                } else {
                    Kind::Text
                };
                self.layout.add(kind, 0, &line, 10, target.clone());
            }
            self.layout.y += 2;
        }
        (sections.is_empty() && code.is_none()).then_some(())
    }
}
impl Book {
    pub fn document(&self, id: &str, flags: u8) -> Layout {
        let e = self.entry(id);
        let title = e.map_or(id, |e| e.title);
        let mut doc = Document {
            book: self,
            layout: Layout {
                title: title.into(),
                ..Layout::default()
            },
            color: 1,
            seen: BTreeSet::new(),
        };
        doc.heading(title, 0);
        if let Some(e) = e
            && (e.body.is_empty() || doc.parse(e.body, flags).is_none())
        {
            let mut error = Layout {
                title: title.into(),
                ..Layout::default()
            };
            error.add(
                Kind::Error,
                0,
                if self.zh {
                    "页面数据损坏"
                } else {
                    "Invalid guide page"
                },
                12,
                None,
            );
            return error;
        }
        // 教程的图标只是代表物，配方由正文点名。
        if e.is_none_or(|e| e.group != "tutorial") {
            doc.recipes("auto", e.map_or(id, |e| e.item), 0);
        }
        if doc.layout.pages.len() > 1 && doc.layout.pages.last().is_some_and(Vec::is_empty) {
            doc.layout.pages.pop();
        }
        doc.layout
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: String,
    pub spread: usize,
    pub flags: u8,
    pub sort: u8,
}
impl Default for Bookmark {
    fn default() -> Self {
        Self {
            id: String::new(),
            spread: 0,
            flags: 5,
            sort: 0,
        }
    }
}
pub struct Reader {
    pub book: Book,
    pub contents: Layout,
    pub doc: Option<Layout>,
    pub mark: Bookmark,
    pub query: String,
    pub focus: bool,
    index: usize,
    history: Vec<(String, usize)>,
    forward: Vec<(String, usize)>,
}
impl Reader {
    pub fn new(book: Book, mut mark: Bookmark) -> Self {
        let contents = book.contents(mark.sort, "");
        if mark.flags & 4 == 0 || (!mark.id.is_empty() && book.target(&mark.id).is_none()) {
            mark.id.clear();
            mark.spread = 0;
        }
        let doc = (!mark.id.is_empty()).then(|| book.document(&mark.id, mark.flags));
        mark.spread = mark.spread.min(doc.as_ref().unwrap_or(&contents).last());
        Self {
            book,
            contents,
            doc,
            mark,
            query: String::new(),
            focus: false,
            index: 0,
            history: vec![],
            forward: vec![],
        }
    }
    /// 换成另一种语言的同一本书，保留页面、历史和搜索。
    pub fn relocalize(&mut self, book: Book) {
        self.contents = book.contents(self.mark.sort, &self.query);
        self.book = book;
        self.visit(self.mark.id.clone(), self.mark.spread);
    }
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    pub fn layout(&self) -> &Layout {
        self.doc.as_ref().unwrap_or(&self.contents)
    }
    pub fn saved(&self) -> Bookmark {
        let mut mark = self.mark.clone();
        if mark.flags & 4 == 0 {
            mark.id.clear();
            mark.spread = 0;
        }
        mark
    }
    pub fn filter(&mut self, c: Option<char>) {
        if let Some(c) = c {
            if !c.is_control() && self.query.chars().count() < 80 {
                self.query.push(c);
            }
        } else {
            self.query.pop();
        }
        self.contents = self.book.contents(self.mark.sort, &self.query);
        self.mark.spread = 1;
    }
    fn visit(&mut self, id: String, spread: usize) {
        self.doc = (!id.is_empty()).then(|| self.book.document(&id, self.mark.flags));
        self.mark.id = id;
        self.mark.spread = spread.min(self.layout().last());
    }
    pub fn act(&mut self, a: Action) {
        self.focus = false;
        match a {
            Action::Turn(d) => {
                self.mark.spread = self
                    .mark
                    .spread
                    .saturating_add_signed(d as isize)
                    .min(self.layout().last())
            }
            Action::Jump(page) => self.mark.spread = (page / 2).min(self.layout().last()),
            Action::Toggle(bit) => self.mark.flags ^= bit,
            Action::Link(id) => {
                if let Some(anchor) = id.strip_prefix('#') {
                    if let Some((_, _, p)) = self.layout().tabs.iter().find(|t| t.0 == anchor) {
                        self.mark.spread = p / 2;
                    }
                } else if let Some(id) = self.book.target(&id) {
                    self.forward.clear();
                    if self.doc.is_none() {
                        self.index = self.mark.spread;
                        self.history.clear();
                    } else {
                        if self.history.len() >= 64 {
                            self.history.remove(0);
                        }
                        self.history.push((self.mark.id.clone(), self.mark.spread));
                    }
                    self.visit(id, 0);
                }
            }
            Action::Back => {
                if self.doc.is_none() {
                    return;
                }
                self.forward.push((self.mark.id.clone(), self.mark.spread));
                if let Some((id, p)) = self.history.pop() {
                    self.visit(id, p)
                } else {
                    self.visit(String::new(), self.index)
                }
            }
            Action::Forward => {
                let Some((id, p)) = self.forward.pop() else {
                    return;
                };
                if self.doc.is_none() {
                    self.index = self.mark.spread;
                    self.history.clear();
                } else {
                    self.history.push((self.mark.id.clone(), self.mark.spread));
                }
                self.visit(id, p)
            }
            Action::Reset(_) => {}
            Action::Contents => {
                self.forward.clear();
                self.history.clear();
                self.visit(String::new(), self.index);
            }
            Action::Sort(mode) => {
                self.mark.sort = mode;
                self.contents = self.book.contents(mode, &self.query);
                self.mark.spread = self.mark.spread.clamp(1, self.contents.last());
            }
            Action::Search => {
                self.focus = true;
                self.mark.spread = self.mark.spread.max(1);
            }
        }
    }
}
/// 命令里写的页面。没有命名空间时依次按教程、物品和条目末段查找，找不到就原样返回。
pub fn find(name: &str) -> String {
    if name.contains(':') {
        return name.into();
    }
    let rows = || {
        include_str!("en_us.tsv")
            .lines()
            .filter_map(|line| line.split('\t').next())
    };
    let tail = |id: &str| id.split_once(':').is_some_and(|(_, path)| path == name);
    rows()
        .find(|id| id.strip_prefix("buildcraftlib:guide/") == Some(name))
        .or_else(|| {
            include_str!("topics.tsv")
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .find_map(|(key, page)| tail(key).then_some(page))
        })
        .or_else(|| rows().find(|id| tail(id) || id.rsplit('/').next() == Some(name)))
        .unwrap_or(name)
        .into()
}
