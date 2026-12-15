//! 门的物品变体、槽位与存盘。语句格式和执行顺序由 WP04 定义。
use super::st::{Nbt, Resolution, Rule};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant(pub u8);
impl Variant {
    pub const COUNT: usize = 25;
    pub fn from_index(index: usize) -> Option<Self> {
        (index < Self::COUNT).then_some(Self(index as u8))
    }
    pub fn material(self) -> u8 {
        if self.0 == 0 { 0 } else { (self.0 - 1) / 8 + 1 }
    }
    pub fn modifier(self) -> u8 {
        self.0.saturating_sub(1) % 4
    }
    pub fn and(self) -> bool {
        self.0.saturating_sub(1) & 4 == 0
    }
    pub fn flip(self) -> Option<Self> {
        self.0.checked_sub(1).map(|i| Self((i ^ 4) + 1))
    }
    pub fn slots(self) -> usize {
        (1usize << self.material()) >> usize::from(self.modifier() >= 2)
    }
    pub fn args(self) -> (usize, usize) {
        [(0, 0), (1, 0), (1, 1), (3, 3)][self.modifier() as usize]
    }
    pub fn rows(self) -> usize {
        self.slots().min(4)
    }
    pub fn name(self) -> String {
        let material = ["clay_brick", "iron", "nether_brick", "gold"][self.material() as usize];
        let logic = if self.and() { "and" } else { "or" };
        let modifier = ["no_modifier", "lapis", "quartz", "diamond"][self.modifier() as usize];
        format!("{material}_{logic}_{modifier}")
    }
}
pub struct Program {
    pub rules: Vec<Rule>,
    pub links: Vec<bool>,
}
pub fn mask(bits: &[bool]) -> u8 {
    bits.iter()
        .take(8)
        .enumerate()
        .fold(0, |m, (i, &b)| m | ((b as u8) << i))
}
impl Program {
    pub fn read(v: Variant, n: &Nbt) -> Self {
        let (t, a) = v.args();
        let mut rules = vec![Rule::new(t, a); v.slots()];
        let links = match n.get("connections") {
            Some(Nbt::Short(bits)) => *bits,
            _ => 0,
        };
        let active = n.get_byte("actions").unwrap_or(0) as u8;
        for (i, pair) in rules.iter_mut().enumerate() {
            for (name, slot) in [("trigger", &mut pair.trigger), ("action", &mut pair.action)] {
                if let Some(value) = n.get(&format!("{name}[{i}]")) {
                    slot.read_nbt(value)
                }
            }
            pair.action_active = pair.action.get().is_some() && active & (1 << i) != 0;
        }
        Self {
            rules,
            links: (0..v.slots() - 1).map(|i| links & (1 << i) != 0).collect(),
        }
    }
    pub fn write(&self) -> Nbt {
        let mut n = Nbt::compound();
        if self.links.iter().any(|b| *b) {
            n.put("connections", Nbt::Short(mask(&self.links) as i16))
        }
        for (i, pair) in self.rules.iter().enumerate() {
            for (name, slot) in [("trigger", &pair.trigger), ("action", &pair.action)] {
                if slot.get().is_some() {
                    n.put(format!("{name}[{i}]"), slot.write_nbt())
                }
            }
        }
        n
    }
    pub fn lights(&self, result: &Resolution) -> [u8; 3] {
        let lit = self
            .rules
            .iter()
            .zip(&result.action_on)
            .any(|(r, &on)| on && r.action.get().is_some());
        [lit as u8, mask(&result.trigger_on), mask(&result.action_on)]
    }
}

impl Variant {
    /// GuiGate 与 gate.json 按列编号。每列中间的连接按钮只连接本列相邻行。
    pub fn origin(self, index: usize) -> (usize, usize) {
        let (t, a) = self.args();
        let width = 18 * (3 + t + a);
        let columns = self.slots() / self.rows();
        let start = (176 - (columns * width + (columns - 1) * 18)) / 2;
        (
            start + index / self.rows() * (width + 18),
            16 + 18 * (index % self.rows()),
        )
    }
}

impl Program {
    /// 复制器只保留配置。先检查所有下标，再按目标的参数容量读入。
    pub fn paste(v: Variant, n: &Nbt) -> Option<Self> {
        for key in n.as_compound()?.keys() {
            if let Some(rest) = key
                .strip_prefix("trigger[")
                .or_else(|| key.strip_prefix("action["))
            {
                if rest.strip_suffix(']')?.parse::<usize>().ok()? >= v.slots() {
                    return None;
                }
            }
        }
        let candidate = Self::read(v, n);
        for pair in &candidate.rules {
            if !pair.trigger.can_set(pair.trigger.get()) || !pair.action.can_set(pair.action.get())
            {
                return None;
            }
        }
        Some(candidate)
    }
}

impl Variant {
    /// 组装台产物使用 gate.material、logic、modifier 的 byte 序号。
    pub fn from_item(material: i8, logic: i8, modifier: i8) -> Self {
        if !(1..=3).contains(&material) {
            return Self(0);
        }
        let m = if (0..=3).contains(&modifier) {
            modifier as u8
        } else {
            0
        };
        Self(1 + (material as u8 - 1) * 8 + 4 * u8::from(logic == 1) + m)
    }
}
