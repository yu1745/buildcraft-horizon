//! BCCE 的层传输和处理器介质，所有长度都在分配前验证。
use super::map::{self, Area, ChunkBits};
pub const PART: usize = 8192;
pub const LIMIT: usize = 1 << 20;
pub fn encode(area: &Area) -> Option<Vec<u8>> {
    if area.len() > 4096 {
        return None;
    }
    let mut out = (area.len() as i32).to_be_bytes().to_vec();
    let mut entries: Vec<_> = area.iter().collect();
    entries.sort_unstable_by_key(|(p, _)| **p);
    for (p, c) in entries {
        for v in p {
            out.extend(v.to_be_bytes())
        }
        if c.count() == 256 {
            out.push(2);
            continue;
        }
        let mut bits: Vec<_> = c.words().into_iter().flat_map(u64::to_le_bytes).collect();
        while bits.last() == Some(&0) {
            bits.pop();
        }
        out.extend([1, bits.len() as u8]);
        out.extend(bits)
    }
    Some(out)
}
pub fn decode(mut data: &[u8]) -> Option<Area> {
    if data.len() > LIMIT {
        return None;
    }
    fn int(d: &mut &[u8]) -> Option<i32> {
        Some(i32::from_be_bytes(d.split_off(..4)?.try_into().ok()?))
    }
    let n = int(&mut data)?;
    if !(0..=4096).contains(&n) {
        return None;
    }
    let mut out = Area::new();
    for _ in 0..n {
        let pos = [int(&mut data)?, int(&mut data)?];
        let f = *data.split_off_first()?;
        if f > 3 {
            return None;
        }
        let mut words = [0; 4];
        if f & 1 != 0 {
            let len = *data.split_off_first()? as usize;
            if len > 32 {
                return None;
            }
            for (i, &v) in data.split_off(..len)?.iter().enumerate() {
                words[i / 8] |= (v as u64) << (8 * (i % 8))
            }
        }
        if f & 2 != 0 {
            words = [u64::MAX; 4]
        }
        if out.insert(pos, ChunkBits::of(words)).is_some() {
            return None;
        }
    }
    data.is_empty().then_some(out)
}
#[derive(Default)]
pub struct Assembler {
    key: Option<(i32, u8, usize)>,
    bytes: Vec<u8>,
}
impl Assembler {
    pub fn accept(
        &mut self,
        revision: i32,
        layer: u8,
        total: usize,
        offset: usize,
        part: &[u8],
    ) -> Result<Option<Area>, ()> {
        let key = Some((revision, layer, total));
        if offset == 0 {
            self.bytes.clear();
            self.key = key
        }
        if self.key != key
            || layer >= 16
            || !(4..=LIMIT).contains(&total)
            || !(1..=PART).contains(&part.len())
            || offset != self.bytes.len()
            || part.len() > total.saturating_sub(offset)
        {
            *self = Self::default();
            return Err(());
        }
        self.bytes.extend(part);
        if self.bytes.len() < total {
            return Ok(None);
        }
        let done = std::mem::take(self);
        decode(&done.bytes).map(Some).ok_or(())
    }
}
pub struct Disk([i32; 2]);
impl Disk {
    pub fn at(origin: [i32; 2]) -> Self {
        Self(origin.map(|v| -48 - v.rem_euclid(16)))
    }
    pub fn from_offset(offset: [i32; 2]) -> Option<Self> {
        offset
            .iter()
            .all(|v| (-63..=-48).contains(v))
            .then_some(Self(offset))
    }
    fn min(&self, origin: [i32; 2]) -> [i32; 2] {
        std::array::from_fn(|i| origin[i] + self.0[i])
    }
    pub fn pack(&self, origin: [i32; 2], areas: &[Area; 16]) -> Vec<u8> {
        let [x, z] = self.min(origin);
        let mut bytes = vec![0; 25088];
        for (l, a) in areas.iter().enumerate() {
            if a.is_empty() {
                continue;
            }
            for i in 0..12544 {
                if map::get(a, [x + i % 112, z + i / 112]) {
                    let bit = l * 12544 + i as usize;
                    bytes[bit / 8] |= 1 << (bit % 8)
                }
            }
        }
        while bytes.last() == Some(&0) {
            bytes.pop();
        }
        bytes
    }
    pub fn unpack(&self, origin: [i32; 2], bytes: &[u8]) -> Option<[Area; 16]> {
        if bytes.len() > 25088 {
            return None;
        }
        let mut layers = Default::default();
        let [x, z] = self.min(origin);
        let areas: &mut [Area; 16] = &mut layers;
        for (i, &v) in bytes.iter().enumerate() {
            if v == 0 {
                continue;
            }
            for bit in 0..8 {
                if v & (1 << bit) != 0 {
                    let b = i * 8 + bit;
                    let j = (b % 12544) as i32;
                    map::set(&mut areas[b / 12544], [x + j % 112, z + j / 112], true);
                }
            }
        }
        Some(layers)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multipart() {
        let mut a = Area::new();
        for i in -199..216 {
            map::set(&mut a, [16 * i + 13, -1], true)
        }
        a.insert([0, 8], ChunkBits::of([!0; 4]));
        let b = encode(&a).unwrap();
        assert!(b.len() > PART);
        let mut r = Assembler::default();
        assert_eq!(r.accept(1, 9, b.len(), 0, &b[..PART]), Ok(None));
        assert!(r.accept(1, 8, b.len(), PART, &b[PART..]).is_err());
        for (i, p) in b.chunks(PART).enumerate() {
            let v = r.accept(2, 7, b.len(), i * PART, p).unwrap();
            if i * PART + p.len() == b.len() {
                assert_eq!(v.as_ref(), Some(&a))
            } else {
                assert_eq!(v, None)
            }
        }
        assert!(decode(&b[..b.len() - 1]).is_none());
        assert!(decode(&[0; 5]).is_none());
    }
    #[test]
    fn disk_moves() {
        let d = Disk::at([-1, 17]);
        assert_eq!(d.0, [-63, -49]);
        assert!(Disk::from_offset([-47, -56]).is_none());
        let mut areas: [Area; 16] = Default::default();
        map::set(&mut areas[0], [-64, -32], true);
        map::set(&mut areas[15], [47, 79], true);
        let b = d.pack([-1, 17], &areas);
        assert_eq!((b.len(), b[0], b[25087]), (25088, 1, 128));
        assert_eq!(d.unpack([-1, 17], &b).unwrap(), areas);
        let moved = d.unpack([3, 5], &b).unwrap();
        assert!(map::get(&moved[15], [51, 67]));
        assert!(d.unpack([0; 2], &vec![0; 25089]).is_none());
    }
}
