use super::book::{Recipe, SCENE_HEIGHT};
use super::scene::{Model, badge};
use super::*;
use mod_api::client::hud_layout::PoseOp;
use std::fmt::Write;
const INK: u32 = 0xff2f251d;
const LINK: u32 = 0xff315e86;
const ICONS: &str = "buildcraftlib:gui/guide/icons";

/// F4 本地诊断，读取当前跨页的绘制元素，不向服务端发送正文。
pub fn describe(s: &ScreenState) -> String {
    let r = &s.reader;
    let l = r.layout();
    let mut out = format!(
        "WP29 {} {} {}/{} {} |",
        if r.book.zh { "zh_cn" } else { "en_us" },
        if r.doc.is_none() {
            "contents"
        } else {
            &r.mark.id
        },
        r.mark.spread,
        l.pages.len(),
        l.title
    );
    let spread = l.pages.iter().skip(r.mark.spread * 2).take(2);
    for (side, line) in spread.enumerate().flat_map(|(i, page)| page.iter().map(move |l| (i, l))) {
        let _ = write!(out, "{}|", line.text);
        if let Kind::Scene(i) = line.kind {
            let pose = s.scenes.get(&i).and_then(Option::as_ref).map(Model::pose);
            // 中心在书里的坐标，供测试拖动。
            let (x, y) = (23 + 174 * side as i32 + 84, 25 + line.y + SCENE_HEIGHT / 2);
            let _ = write!(out, "@{x},{y} {}|", pose.as_deref().unwrap_or("none"));
        }
        if let Kind::Recipe(i) = line.kind
            && let Some(recipe) = r.book.recipes.get(i)
        {
            for s in &recipe.slots {
                if let Some(s) = s {
                    let _ = write!(out, "{}*{}", s.id, s.count);
                }
                out.push(',');
            }
            let _ = write!(
                out,
                "->{}*{}@{}|",
                recipe.result.id, recipe.result.count, recipe.energy
            );
        }
    }
    out
}
struct Canvas<'a> {
    host: &'a dyn ClientHost,
    d: &'a mut dyn DrawContext,
    mouse: [f32; 2],
    origin: [f32; 2],
    hits: &'a mut Vec<(Rect, Action)>,
    tip: Option<Vec<String>>,
    tick: usize,
    scenes: &'a mut BTreeMap<usize, Option<Model>>,
    views: &'a mut Vec<(Rect, usize)>,
    dragging: bool,
}
/// 带职业的电路板和机器人用它们自己的名字，不只是贴图。
fn career(host: &dyn ClientHost, id: &str, nbt: &str) -> Option<ItemStack> {
    let key = |name: &str| nbt.split_once(name)?.1.split('"').next();
    match id {
        "buildcraftrobotics:redstone_board" => {
            let board = crate::robotics::core::board_by_key(key("board_key:\"")?);
            crate::silicon::tables::recipes::board_stack(host, board)
        }
        "buildcraftrobotics:robot" => {
            crate::robotics::item::create_stack(host, key("robot_key:\"")?, 0, None)
        }
        _ => None,
    }
}
impl Canvas<'_> {
    fn area(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(
            self.origin[0] + x as f32,
            self.origin[1] + y as f32,
            w as f32,
            h as f32,
        )
    }
    fn hit(&mut self, x: i32, y: i32, w: i32, h: i32, a: Action) -> bool {
        let rect = self.area(x, y, w, h);
        self.hits.push((rect, a));
        rect.contains(self.mouse)
    }
    fn page_arrow(&mut self, x: i32, y: i32, dir: i32, hover: bool) {
        let sprite = match (dir < 0, hover) {
            (true, false) => "widget/page_backward",
            (true, true) => "widget/page_backward_highlighted",
            (false, false) => "widget/page_forward",
            (false, true) => "widget/page_forward_highlighted",
        };
        self.d.sprite(sprite, [3., 2., 18., 10.], self.area(x, y, 18, 10).array(), None);
    }

    fn icon(&mut self, x: i32, y: i32, u: i32, v: i32, w: i32, h: i32) {
        self.d.sprite(
            ICONS,
            [u as f32, v as f32, w as f32, h as f32],
            self.area(x, y, w, h).array(),
            None,
        );
    }
    fn bar(&mut self, x: i32, y: i32, w: i32, c: u32, tab: bool, height: i32) {
        // 原版同时用着色器和顶点色调制纹理。
        let square = |v: u32| ((v & 255).pow(2) + 127) / 255;
        let c = 0xff000000 | square(c >> 16) << 16 | square(c >> 8) << 8 | square(c);
        let right = if tab { 0 } else { 8 };
        for (u, s, x, w) in [
            (0, 8, x, 8),
            (8, 16, x + 8, w - 8 - right),
            (24, 8, x + w - right, right),
        ] {
            if w <= 0 {
                continue;
            }
            for (v, y, src_h, h) in [
                (56, y, 8, 8),
                (64, y + 8, 16, height - 16),
                (80, y + height - 8, 8, 8),
            ] {
                if h == 0 {
                    continue;
                }
                self.d.sprite(
                    ICONS,
                    [u as f32, v as f32, s as f32, src_h as f32],
                    self.area(x, y, w, h).array(),
                    Some(c),
                );
            }
        }
    }
    fn text(&mut self, x: i32, y: i32, w: i32, s: &str, c: u32, underline: bool) {
        let width = self.d.text_width(s) as i32;
        let over = (width - w).max(0);
        let clipped = over > 0 && self.d.push_clip(self.area(x, y - 1, w, 12).array()).is_ok();
        let phase = self.tick as i32 % (40 + 2 * (over * 5 / 2).max(40));
        let shift = (phase.min(40 + 2 * (over * 5 / 2).max(40) - phase) - 20).max(0) * over
            / (over * 5 / 2).max(40);
        let rect = self.area(x - shift, y, width, 9);
        self.d.text(s, [rect.x, rect.y], c, false);
        if underline {
            self.d
                .fill(self.area(x - shift - 1, y + 8, width + 1, 1).array(), c);
        }
        if clipped {
            let _ = self.d.pop_clip();
        }
    }
    fn center(&mut self, x: i32, y: i32, w: i32, s: &str, c: u32) {
        let shift = ((w - self.d.text_width(s) as i32) / 2).max(0);
        self.text(x + shift, y, w - shift, s, c, false);
    }
    fn scaled(&mut self, y: i32, s: &str, scale: f32) {
        let w = self.d.text_width(s);
        let scale = scale.min(168. / w.max(1.));
        let _ = self.d.gui_paint(&[
            GuiDraw::Push(vec![
                PoseOp::Translate(
                    self.origin[0] + 107. - w * scale / 2.,
                    self.origin[1] + y as f32,
                ),
                PoseOp::Scale(scale, scale),
            ]),
            GuiDraw::Text {
                text: Text::literal(s.to_owned()),
                x: 0,
                y: 0,
                color: 0xff17120e,
                shadow: false,
            },
            GuiDraw::Pop,
        ]);
    }
    fn item(&mut self, x: i32, y: i32, id: &str, count: u32, nbt: &str, link: bool) {
        let area = self.area(x, y, 16, 16);
        if let Some(key) = Identifier::parse(id)
            .ok()
            .and_then(|id| self.host.item_key(&id))
            && let Some(stack) = if nbt.is_empty() {
                ItemStack::new(key, count)
            } else {
                career(self.host, id, nbt).or_else(|| {
                    self.host.item_from_snbt(&format!(
                        r#"{{id:"{id}",count:{count},components:{{"minecraft:custom_data":{nbt}}}}}"#
                    ))
                })
            }
        {
            if area.contains(self.mouse) {
                self.tip = Some(vec![self.host.hover_name(&stack)]);
            }
            let label = (count > 1).then(|| count.to_string());
            self.d
                .gui_draw_item_with(&stack, [area.x, area.y], label.as_deref());
        } else {
            self.d.fill(area.grow(-2.).array(), 0xff9dd5c0);
            self.d.fill(area.grow(-4.).array(), 0xff202020);
        }

        if link && !id.is_empty() {
            self.hits.push((area, Action::Link(id.into())));
        }
    }
    fn recipe(&mut self, x: i32, y: i32, r: &Recipe) {
        let (w, v, cols) = if r.assembly {
            (98, 108, 2)
        } else {
            (116, 0, 3)
        };
        let x = x + (168 - w) / 2;
        self.icon(x, y, 119, v, w, 54);
        for (i, slot) in r.slots.iter().take(3 * cols).enumerate() {
            if let Some(s) = slot {
                let ids = s.choices();
                if let Some(id) = ids.get((self.tick / 30 + i) % ids.len().max(1)) {
                    self.item(
                        x + 1 + (i % cols) as i32 * 18,
                        y + 1 + (i / cols) as i32 * 18,
                        id,
                        s.count,
                        s.nbt,
                        true,
                    );
                }
            }
        }
        self.item(
            x + w - 21,
            y + 19,
            r.result.id,
            r.result.count,
            r.result.nbt,
            true,
        );
        if r.assembly && self.area(x + 50, y + 4, 6, 46).contains(self.mouse) {
            self.tip = Some(vec![format!("{} MJ", r.energy as f64 / 1e6)]);
        }
    }
    fn scene(&mut self, b: &Book, x: i32, y: i32, i: usize) {
        let area = self.area(x, y, 168, SCENE_HEIGHT - 4);
        self.d.fill(area.array(), 0xff8a7658);
        self.d.fill(area.grow(-1.).array(), 0xffe9dcc0);
        let inner = area.grow(-2.);
        let size = [inner.w, inner.h];
        let host = self.host;
        // 取出来画，画完放回，避免和画布的其他部分同时借用。
        let model = self
            .scenes
            .remove(&i)
            .unwrap_or_else(|| Model::new(host, b.scenes.get(i)?, size));
        let reset = self.area(x + 155, y + 2, 11, 11);
        let on_reset = reset.contains(self.mouse);
        if let Some(model) = &model {
            self.views.push((inner, i));
            let free = inner.contains(self.mouse) && !on_reset && !self.dragging;
            if let Some(lines) = model.draw(host, self.d, inner.array(), free.then_some(self.mouse)) {
                self.tip = Some(lines);
            }
        }
        let missing = model.is_none();
        self.scenes.insert(i, model);
        if missing {
            self.text(x + 6, y + 6, 156, b.label("contents.missing_item"), 0xffaa2222, false);
            return;
        }
        self.hits.push((reset, Action::Reset(i)));
        self.d.fill(reset.array(), if on_reset { LINK } else { 0xff8a7658 });
        self.d.fill(reset.grow(-3.).array(), 0xffe9dcc0);
        self.d.fill(reset.grow(-4.).array(), if on_reset { LINK } else { 0xff8a7658 });
    }
    fn intro(&mut self, r: &Reader) {
        let b = &r.book;
        self.scaled(25, "BuildCraft", 3.);
        self.scaled(52, "Guide Book", 3.);
        self.center(23, 79, 168, b.label("contents.community_edition"), INK);
        self.scaled(135, b.label("contents.options"), 2.);
        for (i, key) in [
            "contents.show_lore",
            "contents.show_hints",
            "contents.remember_page",
        ]
        .iter()
        .enumerate()
        {
            let y = 163 + 14 * i as i32;
            let hover = self.hit(23, y, 168, 11, Action::Toggle(1 << i));
            let t = format!(
                "{} [{}]",
                b.label(key),
                if r.mark.flags & (1 << i) != 0 {
                    "x"
                } else {
                    " "
                }
            );
            self.center(23, y, 168, &t, if hover { LINK } else { INK });
        }
        let heading = b.label("contents.loaded_modules");
        let width = self.d.text_width(heading) as i32 + heading.chars().count() as i32;
        let area = self.area(197 + (168 - width) / 2, 108, width, 9);
        let mut style = mod_api::text::TextStyle::default();
        style.bold = Some(true);
        let _ = self.d.gui_paint(&[GuiDraw::Text {
            text: Text::literal(heading.to_owned()).with_style(style),
            x: area.x as i32,
            y: area.y as i32,
            color: 0xff17120e,
            shadow: false,
        }]);
        self.center(197, 120, 168, "BuildCraft", INK);
    }
    fn line(&mut self, b: &Book, base: i32, l: &Line) {
        let x = base + l.x;
        let y = 25 + l.y;
        let mut color = INK;
        let mut underline = false;
        match l.kind {
            Kind::Heading(c, height) => {
                let indent = if height == 16 { 0 } else { l.x - 12 };
                self.bar(base + 7 + indent, y - 4, 144 - indent, c, false, height);
                underline = true;
            }
            Kind::Sub => underline = true,
            Kind::Entry(id) => {
                if self.area(base + 12, y - 5, 156, 18).contains(self.mouse) {
                    self.d
                        .fill(self.area(x - 2, y - 2, 136, 14).array(), 0xffd3ad6c);
                }
                if let Some(e) = b.entry(id) {
                    let rect = self.area(base + 14, y - 5, 16, 16);
                    if e.statement.starts_with("buildcraftlib:gui/guide/") {
                        self.d
                            .sprite(e.statement, [0., 0., 16., 16.], rect.array(), None);
                    } else if let Some(st) = crate::statement::core::find_statement(e.statement) {
                        crate::gui::statement::draw_icon(self.d, st.icon(), rect.array(), None);
                    } else {
                        self.item(base + 14, y - 5, e.item, 1, e.nbt, false);
                    }
                }
            }
            Kind::Recipe(i) => {
                if let Some(r) = b.recipes.get(i) {
                    self.recipe(base, y, r);
                }
                return;
            }
            Kind::Scene(i) => {
                self.scene(b, base, y, i);
                return;
            }
            Kind::Caption(number) => {
                if number > 0 {
                    let at = self.area(base + 2, y - 1, 0, 0);
                    badge(self.d, number, [at.x, at.y]);
                }
            }
            Kind::Link(id) => {
                if self.area(base, y, 168, 19).contains(self.mouse) {
                    self.d.fill(self.area(base, y, 168, 19).array(), 0xffd3ad6c);
                    color = LINK;
                }
                if !id.is_empty() {
                    self.item(base + 1, y + 1, id, 1, "", false);
                }
            }
            Kind::Code => {
                self.d
                    .fill(self.area(base, y - 1, 168, 11).array(), 0x356a5a49);
                color = 0xff716355;
            }
            Kind::Error => color = 0xffaa2222,
            Kind::Rich(ref runs) => {
                let mut rich = Text::literal("");
                for (part, bits) in runs {
                    let mut style = mod_api::text::TextStyle::default();
                    style.bold = Some(bits & 1 != 0);
                    if bits & 2 != 0 {
                        style.color = Some("dark_aqua".into());
                    }
                    rich = rich.append(Text::literal(part.clone()).with_style(style));
                }
                let area = self.area(x, y, 168, 10);
                if let Some(action) = &l.action {
                    self.hits.push((area, action.clone()));
                }
                let _ = self.d.gui_paint(&[GuiDraw::Text {
                    text: rich,
                    x: area.x as i32,
                    y: area.y as i32,
                    color: INK,
                    shadow: false,
                }]);
                return;
            }
            Kind::Text => {
                if l.action.is_some() {
                    color = LINK;
                    underline = true;
                }
            }
        }
        if let Some(a) = &l.action {
            let area = match l.kind {
                Kind::Entry(_) => self.area(base + 12, y - 5, 156, 18),
                Kind::Link(_) => self.area(base, y, 168, 19),
                _ => self.area(base, y, 168, 10),
            };
            self.hits.push((area, a.clone()));
        }
        self.text(
            x,
            y + if matches!(l.kind, Kind::Link(_)) {
                5
            } else {
                0
            },
            168 - l.x,
            &l.text,
            color,
            underline,
        );
    }
}
pub(super) fn paint(
    host: &dyn ClientHost,
    d: &mut dyn DrawContext,
    mouse: [f32; 2],
    s: &mut ScreenState,
) {
    let [w, h] = d.size();
    let origin = [(w / 2. - 193.).floor(), (h / 2. - 124.).floor()];
    s.hits.clear();
    s.views.clear();
    let mut c = Canvas {
        host,
        d,
        mouse,
        origin,
        hits: &mut s.hits,
        tip: None,
        tick: s.tick,
        scenes: &mut s.scenes,
        views: &mut s.views,
        dragging: s.drag.is_some(),
    };
    let r = &s.reader;
    let layout = r.layout();
    let first = r.mark.spread * 2;
    let count = layout.pages.len();
    let doc = r.doc.is_some();
    let left = if first == 0 {
        "left_page_first"
    } else {
        "left_page"
    };
    let right = if first + 1 >= count {
        "right_page_back"
    } else if first + 2 == count {
        "right_page_last"
    } else {
        "right_page"
    };
    for (x, name) in [(0, left), (193, right)] {
        c.d.sprite(
            &format!("buildcraftlib:gui/guide/{name}"),
            [0., 0., 193., 248.],
            c.area(x, 0, 193, 248).array(),
            None,
        );
    }
    if doc {
        c.center(23, 10, 339, &layout.title, 0xff8f6d43);
    } else if first == 0 {
        c.intro(r);
    }
    for (i, page) in layout.pages.iter().skip(first).take(2).enumerate() {
        let base = 23 + 174 * i as i32;
        for l in page {
            c.line(&r.book, base, l);
        }
        c.center(
            base,
            221,
            168,
            &format!("{} / {}", first + i + 1, count),
            0xff90816a,
        );
    }
    if !doc {
        if r.focus || !r.query.is_empty() {
            c.icon(21, 3, 40, 209, 106, 14);
            c.icon(31, 7, 26, 196, 12, 12);
            c.text(
                46,
                9,
                80,
                &format!("{}{}", r.query, if r.focus { "_" } else { "" }),
                INK,
                false,
            );
        } else {
            c.icon(31, 5, 58, 196, 14, 6);
            c.icon(31, 6, 26, 196, 12, 12);
        }
        c.hit(21, 3, 106, 16, Action::Search);
        if first != 0 {
            for i in 0..3 {
                let y = 15 + i * 14;
                let hover = c.hit(13, y, 14, 14, Action::Sort(i as u8));
                c.icon(
                    13,
                    y,
                    i * 14,
                    14 * i32::from(i == r.mark.sort as i32) + 28 * i32::from(hover),
                    14,
                    14,
                );
            }
        }
    }
    let limit = 12 - usize::from(doc);
    let anchor = layout
        .tabs
        .partition_point(|t| t.2 <= first + 1)
        .saturating_sub(1);
    let start = anchor
        .saturating_sub(limit / 2)
        .min(layout.tabs.len().saturating_sub(limit));
    let home = doc.then(|| {
        (
            r.book.label("chapter.contents"),
            COLORS[0],
            Action::Contents,
        )
    });
    for (i, (label, color, a)) in home
        .into_iter()
        .chain(
            layout
                .tabs
                .iter()
                .skip(start)
                .take(limit)
                .map(|(s, c, p)| (s.as_str(), *c, Action::Jump(*p))),
        )
        .enumerate()
    {
        let w = (c.d.text_width(label) as i32).min((origin[0] as i32 - 26).max(48));
        let y = 17 * (i as i32 + 1);
        let ext = if c.hit(-w - 5, y - 4, w + 16, 16, a) {
            5
        } else {
            0
        };
        c.bar(-w - ext - 1, y - 4, w + 12 + ext, color, true, 16);
        c.text(-w - ext + 5, y, w, label, INK, true);
    }
    for (x, dir, enabled) in [(23, -1, first > 0), (347, 1, first + 2 < count)] {
        if enabled {
            let hover = c.hit(x - 3, 211, 24, 18, Action::Turn(dir));
            c.page_arrow(x, 215, dir, hover);
        }
    }
    if doc {
        let hover = c.hit(182, 235, 21, 13, Action::Back);
        c.icon(184, 237, 48, if hover { 152 } else { 139 }, 17, 9);
    }
    if r.can_forward() {
        let hover = c.hit(205, 235, 21, 13, Action::Forward);
        c.page_arrow(206, 236, 1, hover);
    }
    if let Some(tip) = c.tip {
        let lines: Vec<_> = tip.into_iter().filter(|s| !s.is_empty()).map(Text::literal).collect();
        if !lines.is_empty() {
            let _ = c.d.gui_tooltip(&lines, mouse);
        }
    }
}
