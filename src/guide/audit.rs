//! `/bcguide audit`：在正在运行的游戏里核对两种语言的每一页，报告读者会看到的缺口。
use super::{
    book::{Action, Book, Kind},
    scene,
};
use mod_api::*;
use std::collections::BTreeSet;
use std::sync::Mutex;

/// 每刻排版的页数。首刻只装载书。
const PAGES: usize = 3;

struct Audit {
    zh: bool,
    book: Option<Book>,
    next: usize,
    items: BTreeSet<&'static str>,
    states: BTreeSet<&'static str>,
    counts: [usize; 4],
    failures: Vec<String>,
}
static AUDIT: Mutex<Option<Audit>> = Mutex::new(None);

pub fn start() {
    *AUDIT.lock().unwrap() = Some(Audit {
        zh: true,
        book: None,
        next: 0,
        items: BTreeSet::new(),
        states: BTreeSet::new(),
        counts: [0; 4],
        failures: vec![],
    });
}
pub fn stop() {
    *AUDIT.lock().unwrap() = None;
}

impl Audit {
    fn item(&mut self, host: &dyn ClientHost, page: &str, id: &'static str) {
        if id.is_empty() || !self.items.insert(id) {
            return;
        }
        let known = Identifier::parse(id)
            .ok()
            .and_then(|id| host.item_key(&id))
            .is_some();
        if !known {
            self.failures.push(format!("{page}: item {id}"));
        }
    }
    fn page(&mut self, host: &dyn ClientHost, book: &Book, index: usize) {
        let entry = &book.entries[index];
        let page = entry.id;
        self.counts[0] += 1;
        self.item(host, page, entry.item);
        // 故事、提示都打开，覆盖所有可见正文。
        let layout = book.document(page, 7);
        for line in layout.pages.iter().flatten() {
            if let Some(Action::Link(to)) = &line.action {
                self.counts[1] += 1;
                let known = match to.strip_prefix('#') {
                    Some(anchor) => layout.tabs.iter().any(|t| t.0 == anchor),
                    None => book.target(to).is_some(),
                };
                if !known {
                    self.failures.push(format!("{page}: link {to}"));
                }
            }
            match line.kind {
                Kind::Error => self.failures.push(format!("{page}: broken page")),
                Kind::Recipe(i) => {
                    self.counts[2] += 1;
                    let recipe = &book.recipes[i];
                    self.item(host, recipe.id, recipe.result.id);
                    for slot in recipe.slots.iter().flatten() {
                        for id in slot.choices() {
                            self.item(host, recipe.id, id);
                        }
                    }
                }
                Kind::Scene(i) => {
                    self.counts[3] += 1;
                    for (_, state) in &book.scenes[i].blocks {
                        if self.states.insert(state) && scene::resolve(host, state).is_none() {
                            self.failures.push(format!("{page}: state {state}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn step(host: &mut dyn ClientHost) {
    let Some(mut audit) = AUDIT.lock().unwrap().take() else {
        return;
    };
    let Some(book) = audit.book.take() else {
        audit.book = Some(Book::load(audit.zh));
        *AUDIT.lock().unwrap() = Some(audit);
        return;
    };
    for _ in 0..PAGES {
        if audit.next < book.entries.len() {
            let index = audit.next;
            audit.next += 1;
            audit.page(&*host, &book, index);
        }
    }
    if audit.next < book.entries.len() {
        audit.book = Some(book);
    } else if audit.zh {
        audit.zh = false;
        audit.next = 0;
    } else {
        let [pages, links, recipes, scenes] = audit.counts;
        let _ = host.chat_line(Text::literal(format!(
            "BCGUIDE audit pages={pages} links={links} recipes={recipes} scenes={scenes} items={} states={} failures={}",
            audit.items.len(),
            audit.states.len(),
            audit.failures.len()
        )));
        for line in audit.failures.into_iter().take(40) {
            let _ = host.chat_line(Text::literal(line));
        }
        return;
    }
    *AUDIT.lock().unwrap() = Some(audit);
}
