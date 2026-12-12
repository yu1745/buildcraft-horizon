//! `buildcraft.lib.fluid.FluidSmoother`: the server sends a tank's amount when it has changed and
//! the network update rate allows; the client walks its drawn amount toward the last one it was
//! told, in steps the interval between the last two messages sets. The arithmetic is here, with no
//! Horizon type in it; `fluid::render` keeps the client's copy per tank.
#![allow(dead_code)]

/// `BCCoreConfig.networkUpdateRate`: how often, in ticks, a tank whose fluid moves is sent.
pub const DEFAULT_UPDATE_RATE: i64 = 10;

/// The server's half: what was last sent, and when.
#[derive(Clone, Debug)]
pub struct ServerSmoother<K> {
    sent_amount: Option<u32>,
    sent_fluid: Option<K>,
    last_sent: i64,
}

impl<K> Default for ServerSmoother<K> {
    fn default() -> Self {
        Self {
            sent_amount: None,
            sent_fluid: None,
            last_sent: i64::MIN / 2,
        }
    }
}

impl<K: Clone + PartialEq> ServerSmoother<K> {
    /// Call once a tick with what the tank holds and the level's game time: `true` when a message
    /// is due (`_Server.tick`: something differs from what was sent, and `rate` ticks have passed).
    pub fn tick(&mut self, now: i64, fluid: Option<(&K, u32)>, rate: i64) -> bool {
        let (held, amount) = match fluid {
            Some((held, amount)) => (Some(held), amount),
            None => (None, 0),
        };
        let changed = self.sent_amount != Some(amount) || self.sent_fluid != held.cloned();
        if changed && now - self.last_sent >= rate.max(1) {
            self.last_sent = now;
            true
        } else {
            false
        }
    }

    /// The message is going out: it holds what is sent (`writeMessage`).
    pub fn sent(&mut self, fluid: Option<(&K, u32)>) {
        self.sent_fluid = fluid.map(|(held, _)| held.clone());
        self.sent_amount = Some(fluid.map_or(0, |(_, amount)| amount));
    }
}

/// The client's half (`_Client`).
#[derive(Clone, Debug)]
pub struct ClientSmoother<K> {
    target: u32,
    fluid: Option<K>,
    pub amount: u32,
    pub amount_last: u32,
    last_message: i64,
    last_message_minus_1: i64,
    seen: bool,
}

impl<K> Default for ClientSmoother<K> {
    fn default() -> Self {
        Self { target: 0, fluid: None, amount: 0, amount_last: 0, last_message: 0, last_message_minus_1: 0, seen: false }
    }
}

impl<K: Clone> ClientSmoother<K> {
    /// `handleMessage`: the amount to walk toward and the fluid, with the time it arrived.
    pub fn message(&mut self, now: i64, fluid: Option<K>, amount: u32) {
        self.target = amount;
        self.fluid = fluid;
        self.last_message_minus_1 = self.last_message;
        self.last_message = now;
        if !self.seen {
            // The first message is the state as it is, not a jump from nothing.
            self.seen = true;
            self.amount = amount;
            self.amount_last = amount;
        }
    }

    /// `resetSmoothing`: the interval between two messages is one tick until two have come.
    pub fn reset(&mut self, now: i64) {
        self.last_message = now;
        self.last_message_minus_1 = now - 1;
    }

    /// `tick`: one step toward the target. The step is `delta / msgDelta`, or all of `delta` when
    /// it is smaller than that, where `msgDelta` is the ticks between the last two messages
    /// (one to ten).
    pub fn tick(&mut self) {
        self.amount_last = self.amount;
        if self.amount != self.target {
            let delta = i64::from(self.target) - i64::from(self.amount);
            let interval = (self.last_message - self.last_message_minus_1).clamp(1, 10);
            let step = if delta.abs() < interval { delta } else { delta / interval };
            self.amount = (i64::from(self.amount) + step).max(0) as u32;
        }
    }

    /// The fluid and the amount to draw, interpolated between the last two ticks.
    pub fn for_render(&self, partial: f64) -> Option<(&K, f64)> {
        let fluid = self.fluid.as_ref()?;
        let amount = f64::from(self.amount_last) * (1.0 - partial) + f64::from(self.amount) * partial;
        (amount > 0.0).then_some((fluid, amount))
    }

    /// The amount last told, without smoothing.
    pub fn target(&self) -> u32 {
        self.target
    }

    /// Whether the drawn amount has reached the last one told.
    pub fn settled(&self) -> bool {
        self.amount == self.target
    }
}
