//! Host-independent laser behaviour from BCCE's `TileLaser`, `BalanceConfig` and the square cone
//! iterator of `VolumeUtil`. Nothing here names a Horizon type, so `tests/host.sh silicon` runs
//! the exact arithmetic and geometry on the host.

/// BCCE `buildcraftsilicon:laser/target_range_blocks`.
pub const TARGET_RANGE: i32 = 6;
/// BCCE `buildcraftsilicon:laser/battery_capacity_mj` (1024 MJ).
pub const BATTERY_CAPACITY: i64 = 1_024_000_000;
/// BCCE `buildcraftsilicon:laser/max_output_mj_per_tick` (6.4 MJ/t).
pub const MAX_OUTPUT_PER_TICK: i64 = 6_400_000;
/// BCCE `buildcraftsilicon:laser/full_power_buffer_fraction`.
pub const FULL_POWER_FRACTION: f64 = 0.5;
/// `TileLaser.MIN_RESCAN_INTERVAL`.
pub const MIN_RESCAN_INTERVAL: i64 = 10;
/// `TileLaser.avgPower = new AverageLong(100)`.
pub const AVERAGE_WINDOW: usize = 100;
/// `TileLaser.serverRenderSyncInterval = new SafeTimeTracker(10)`.
pub const SERVER_RENDER_SYNC_INTERVAL: i64 = 10;
/// `TileLaser.serverTargetMoveInterval = new SafeTimeTracker(10, 20)`.
pub const TARGET_MOVE_DELAY: i64 = 10;
pub const TARGET_MOVE_RANDOM: i64 = 20;
/// `TileLaser.clientLaserMoveInterval = new SafeTimeTracker(5, 10)`.
pub const CLIENT_MOVE_DELAY: i64 = 5;
pub const CLIENT_MOVE_RANDOM: i64 = 10;

/// BCCE `BlockPos.asLong` packing, used for `(gameTime + pos.asLong()) % 100`.
pub fn block_pos_long(pos: [i32; 3]) -> i64 {
    ((i64::from(pos[0]) & 0x3ff_ffff) << 38)
        | ((i64::from(pos[2]) & 0x3ff_ffff) << 12)
        | (i64::from(pos[1]) & 0xfff)
}

/// `BalanceConfig.rampedPower`: linear ramp up to `fraction` of the battery, then full output.
pub fn ramped_power(max: i64, stored: i64, capacity: i64, fraction: f64) -> i64 {
    if max <= 0 {
        return 0;
    }
    let denominator = ((capacity as f64 * fraction) as i64).max(1);
    if stored >= denominator || max >= denominator - stored {
        return max;
    }
    let numerator = stored.wrapping_add(max);
    if max <= i64::MAX / numerator {
        max * numerator / denominator
    } else {
        (max as f64 * (numerator as f64 / denominator as f64)) as i64
    }
}

/// `TileLaser.shouldRescan`.
pub fn should_rescan(
    last_scan_time: i64,
    last_scan_side: usize,
    level_has_updated: bool,
    now: i64,
    side: usize,
    pos: [i32; 3],
) -> bool {
    last_scan_time == i64::MIN
        || now < last_scan_time
        || side != last_scan_side
        || (level_has_updated && now.wrapping_sub(last_scan_time) >= MIN_RESCAN_INTERVAL)
        || now.wrapping_add(block_pos_long(pos)) % 100 == 0
}

/// BCCE's `SafeTimeTracker`: marks only after the delay and the extra random range have passed.
#[derive(Clone, Debug)]
pub struct SafeTimeTracker {
    last_mark: i64,
    duration: i64,
    random_range: i64,
    last_random_delay: i64,
    internal_delay: i64,
}

impl SafeTimeTracker {
    pub fn new(delay: i64) -> Self {
        Self { last_mark: i64::MIN, duration: -1, random_range: 0, last_random_delay: 0, internal_delay: delay }
    }

    pub fn with_random(delay: i64, random_range: i64) -> Self {
        Self { last_mark: i64::MIN, duration: -1, random_range: random_range.max(0), last_random_delay: 0, internal_delay: delay }
    }

    pub fn mark_time_if_delay(&mut self, now: i64, random: u64) -> bool {
        if now < self.last_mark {
            self.last_mark = now;
            return false;
        }
        let due = self.last_mark.saturating_add(self.internal_delay).saturating_add(self.last_random_delay);
        if due <= now {
            self.duration = now.wrapping_sub(self.last_mark);
            self.last_mark = now;
            self.last_random_delay = if self.random_range > 0 { (random % self.random_range as u64) as i64 } else { 0 };
            true
        } else {
            false
        }
    }

    pub fn duration_of_last_delay(&self) -> i64 {
        self.duration.max(0)
    }
}

/// `AverageLong`: the rolling ring average BCCE uses for laser and table power.
#[derive(Clone, Debug)]
pub struct AverageLong {
    precise: usize,
    data: Vec<i64>,
    pos: usize,
    average_raw: i64,
    tick_value: i64,
}

impl AverageLong {
    pub fn new(precise: usize) -> Self {
        Self { precise: precise.max(1), data: vec![0; precise.max(1)], pos: 0, average_raw: 0, tick_value: 0 }
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
        self.pos = 0;
        self.average_raw = 0;
        self.tick_value = 0;
    }

    pub fn get_average(&self) -> f64 {
        self.average_raw as f64 / self.precise as f64
    }

    pub fn get_average_long(&self) -> i64 {
        self.average_raw / self.precise as i64
    }

    pub fn is_zero(&self) -> bool {
        self.average_raw == 0 && self.tick_value == 0
    }

    pub fn tick_value(&mut self, value: i64) {
        self.internal_tick(self.tick_value.wrapping_add(value));
        self.tick_value = 0;
    }

    pub fn tick(&mut self) {
        self.internal_tick(self.tick_value);
        self.tick_value = 0;
    }

    fn internal_tick(&mut self, value: i64) {
        self.pos = (self.pos + 1) % self.precise;
        let old = self.data[self.pos];
        self.data[self.pos] = value;
        if self.pos == 0 {
            self.average_raw = self.data.iter().fold(0i64, |sum, value| sum.wrapping_add(*value));
        } else {
            self.average_raw = self.average_raw.wrapping_sub(old).wrapping_add(value);
        }
    }

    pub fn push(&mut self, value: i64) {
        self.tick_value = self.tick_value.wrapping_add(value);
    }

    pub fn write_to_ints(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.precise * 2);
        for value in &self.data {
            out.push(*value as i32);
            out.push((*value >> 32) as i32);
        }
        out
    }

    pub fn laser_snapshot(&self) -> Vec<i32> {
        let mut words = vec![self.pos as i32, self.tick_value as i32];
        let mut samples = self.data.as_slice();
        while let Some(&value) = samples.first() {
            let run = samples.iter().take_while(|sample| **sample == value).count();
            words.push(((run as i32) << 24) | value as i32);
            samples = &samples[run..];
        }
        words
    }

    pub fn restore_laser(&mut self, words: &[i32]) {
        if words.len() == self.precise * 2 {
            self.read_from_ints(words);
            return;
        }
        let [pos, pending, runs @ ..] = words else { return };
        if *pos as usize >= self.precise || !(0..=crate::config::get().laser_output).contains(&i64::from(*pending)) {
            return;
        }
        let mut restored = Self::new(self.precise);
        let mut offset = 0;
        for &word in runs {
            let count = (word as u32 >> 24) as usize;
            let power = i64::from(word & 0x00ff_ffff);
            if count == 0 || offset + count > self.precise || power > crate::config::get().laser_output {
                return;
            }
            restored.data[offset..offset + count].fill(power);
            restored.average_raw += power * count as i64;
            offset += count;
        }
        if offset == self.precise {
            restored.pos = *pos as usize;
            restored.tick_value = i64::from(*pending);
            *self = restored;
        }
    }

    pub fn read_from_ints(&mut self, ints: &[i32]) {
        self.clear();
        if ints.len() < self.precise * 2 {
            return;
        }
        for index in 0..self.precise {
            let low = u64::from(ints[index * 2] as u32);
            let high = (ints[index * 2 + 1] as i64) << 32;
            let value = high | low as i64;
            self.data[index] = value;
            self.average_raw = self.average_raw.wrapping_add(value);
        }
    }
}

/// `RenderLaser`: `None` when `average <= 0`, otherwise the 0..=3 power band.
pub fn power_index(average: i64, max_power_per_tick: i64) -> Option<usize> {
    if average <= 0 || max_power_per_tick <= 0 {
        return None;
    }
    let boosted = average.saturating_add(200_000);
    let index = (i128::from(boosted) * 3 / i128::from(max_power_per_tick)) as i64;
    Some(index.clamp(0, 3) as usize)
}

/// `VolumeUtil.Cone.SQUARE.getVolume` in the same order: distance 1..=range, each square layer.
pub fn square_cone(start: [i32; 3], facing: usize, range: i32) -> Vec<[i32; 3]> {
    const NORMAL: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
    let axis = match facing {
        0 | 1 => 1, // Y: axes X and Z
        2 | 3 => 2, // Z: axes X and Y
        _ => 0,     // X: axes Y and Z
    };
    let (axis_i, axis_j) = match axis {
        0 => (1, 2), // X
        1 => (0, 2), // Y
        _ => (0, 1), // Z
    };
    let mut out = Vec::new();
    let mut center = start;
    for d in 0..range {
        for a in 0..3 {
            center[a] += NORMAL[facing][a];
        }
        for i in -d..=d {
            for j in -d..=d {
                let mut pos = center;
                pos[axis_i] += i;
                pos[axis_j] += j;
                out.push(pos);
            }
        }
    }
    out
}

/// `PositionUtil.getAllOnPath(from, to)`: excludes `from`, includes `to`.
pub fn path_on(from: [i32; 3], to: [i32; 3]) -> Vec<[i32; 3]> {
    let difference = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let ax = difference[0].abs();
    let ay = difference[1].abs();
    let az = difference[2].abs();
    let count = ax + ay + az;
    if count == 0 {
        return Vec::new();
    }
    let step = [
        if difference[0] > 0 { 1 } else { -1 },
        if difference[1] > 0 { 1 } else { -1 },
        if difference[2] > 0 { 1 } else { -1 },
    ];
    let mut current = from;
    let mut dx = count / 2;
    let mut dy = count / 2;
    let mut dz = count / 2;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        dx += ax;
        dy += ay;
        dz += az;
        let mut changed = false;
        if dx >= count {
            changed = true;
            dx -= count;
            current[0] += step[0];
        }
        if dy >= count {
            changed = true;
            dy -= count;
            current[1] += step[1];
        }
        if dz >= count {
            changed = true;
            dz -= count;
            current[2] += step[2];
        }
        if changed {
            out.push(current);
        }
    }
    out
}

/// The laser beam's server start point: `pos + 0.5 + facing * 0.25`.
pub fn beam_start(pos: [i32; 3], facing: usize) -> [f32; 3] {
    const NORMAL: [[f32; 3]; 6] = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    std::array::from_fn(|axis| pos[axis] as f32 + 0.5 + NORMAL[facing][axis] * 0.25)
}

/// `TileLaser.updateLaser`: the randomized target endpoint.
pub fn beam_end(target: [i32; 3], random_x: u32, random_z: u32) -> [f32; 3] {
    [
        target[0] as f32 + (5 + random_x % 6) as f32 / 16.0 + 0.5 / 16.0,
        target[1] as f32 + 9.0 / 16.0,
        target[2] as f32 + (5 + random_z % 6) as f32 / 16.0 + 0.5 / 16.0,
    ]
}

/// `RenderLaser`: `transferred > 0 ? max(transferred, avgPower.getAverageLong()) : 0`.
pub fn render_power(transferred: i64, average_long: i64) -> i64 {
    if transferred > 0 { transferred.max(average_long) } else { 0 }
}
