//! Decides which of two networks a connection takes. Plain Rust without
//! anything of Leonida's, as `model/mix` trains with this very file.

use std::collections::HashMap;
use std::sync::Arc;

/// What the model sees of each network, and in all.
pub const EACH: usize = 17;
pub const INPUTS: usize = EACH * 2 + 2;

/// The model decides while the rule has both within about a third of each
/// other. Further apart, as after many started at once, it isn't trusted.
const CLOSE: f32 = 0.3;

/// The part of Leo-v1.5 that mixes networks, a small neural network. Above 0 it's for mobile data.
pub struct Net(Vec<(Vec<f32>, Vec<f32>)>);

impl Net {
    /// "LEOM1", how many layers, then for each its outputs, weights and biases.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(b"LEOM1")?.as_chunks::<4>();
        if !rest.1.is_empty() {
            return None;
        }
        let mut rest = rest.0;
        let mut take = |n: usize| {
            let (a, b) = rest.split_at_checked(n)?;
            rest = b;
            Some(a)
        };
        let (mut layers, mut size) = (Vec::new(), INPUTS);
        for _ in 0..u32::from_le_bytes(take(1)?[0]) {
            let outputs = u32::from_le_bytes(take(1)?[0]) as usize;
            let floats = |b: &[[u8; 4]]| b.iter().map(|b| f32::from_le_bytes(*b)).collect();
            let weights = floats(take(size.checked_mul(outputs)?)?);
            layers.push((weights, floats(take(outputs)?)));
            size = outputs;
        }
        (size == 1 && rest.is_empty()).then_some(Net(layers))
    }

    pub fn run(&self, x: &[f32; INPUTS]) -> f32 {
        let mut x = x.to_vec();
        for (i, (weights, biases)) in self.0.iter().enumerate() {
            let one = |(w, b): (&[f32], &f32)| {
                let v = w.iter().zip(&x).map(|(w, x)| w * x).sum::<f32>() + b;
                if i + 1 < self.0.len() { v.max(0.0) } else { v }
            };
            x = weights.chunks_exact(x.len()).zip(biases).map(one).collect();
        }
        x[0]
    }
}

/// What a connection is taken to carry, in bytes. More than most do, as the
/// large ones are what one waits for.
const USUAL: f64 = 250_000.0;
/// Seconds of traffic that a speed is taken from.
const WINDOW: f64 = 0.25;
/// Seconds after which a connection nothing moves on doesn't count as busy.
const IDLE: f64 = 0.6;

#[derive(Clone)]
pub struct Road {
    /// Bytes a second it can do, as far as seen.
    pub speed: f64,
    /// Seconds to connect.
    pub delay: f64,
    /// Failures not made up for yet, and when the last one was.
    failed: (f64, f64),
    moved: f64,
    since: f64,
    /// Bytes a second in the last window something moved in, and how many
    /// windows there were.
    lately: f64,
    windows: f64,
    /// When a connection was last sent there.
    taken: f64,
    /// Bytes a second over the last two seconds or so, and over ten, and
    /// when they were counted.
    pace: [f64; 2],
    paced: f64,
}

#[derive(Clone)]
pub struct Flow {
    road: usize,
    began: f64,
    last: f64,
    got: f64,
}

/// Decides which network a connection takes. Times are seconds.
#[derive(Clone)]
pub struct Picker {
    pub smart: bool,
    /// Decides between two that are close, in place of the rule below.
    pub model: Option<Arc<Net>>,
    pub roads: [Road; 2],
    pub flows: HashMap<u64, Flow>,
    next: u64,
    /// Who had the last one, when they take turns.
    turn: usize,
}

impl Picker {
    pub fn new(smart: bool) -> Self {
        let road = |delay| Road {
            speed: 2_000_000.0,
            delay,
            failed: (0.0, 0.0),
            moved: 0.0,
            since: 0.0,
            lately: 0.0,
            windows: 0.0,
            taken: -100.0,
            pace: [0.0; 2],
            paced: 0.0,
        };
        Picker {
            smart,
            model: None,
            // Mobile data usually takes a little longer.
            roads: [road(0.08), road(0.1)],
            flows: HashMap::new(),
            next: 0,
            turn: 1,
        }
    }

    fn busy(&self, road: usize, now: f64) -> usize {
        let on = |f: &&Flow| f.road == road && now - f.last < IDLE;
        self.flows.values().filter(on).count()
    }

    /// Seconds a usual connection would take there from now.
    fn takes(&self, road: usize, now: f64) -> f64 {
        let r = &self.roads[road];
        let ahead = self.busy(road, now) as f64;
        let failed = r.failed.0 * 0.5f64.powf((now - r.failed.1) / 10.0);
        // Connecting, asking, and the first answers that come slowly.
        r.delay * 6.0 + USUAL * (ahead + 1.0) / r.speed + failed * 2.0
    }

    pub fn pick(&mut self, now: f64) -> usize {
        if !self.smart {
            self.turn = 1 - self.turn;
            return self.turn;
        }
        if let Some(m) = &self.model {
            let sees = self.sees(now);
            if sees[EACH * 2].abs() < CLOSE {
                return usize::from(m.run(&sees) > 0.0);
            }
        }
        usize::from(self.takes(1, now) < self.takes(0, now))
    }

    /// What the model is given: the same for each network, and then what's
    /// about both.
    pub fn sees(&self, now: f64) -> [f32; INPUTS] {
        let mut x = [0.0; INPUTS];
        let log = |v: f64| (v.max(1.0).ln() - 13.0) / 3.0;
        for (road, x) in x.as_chunks_mut::<EACH>().0.iter_mut().enumerate() {
            let r = &self.roads[road];
            let (mut busy, mut new, mut large, mut got) = (0.0, 0.0, 0.0, 0.0f64);
            let (mut oldest, mut waits) = (0.0f64, 0.0f64);
            for f in self.flows.values().filter(|f| f.road == road) {
                // Nothing came yet, for however long.
                if f.got == 0.0 {
                    waits = waits.max((now - f.began).min(30.0));
                }
                if now - f.last < IDLE {
                    oldest = oldest.max(now - f.began);
                    busy += 1.0;
                    got += f.got;
                    new += f64::from(f.got == 0.0);
                    large += f64::from(f.got > 500_000.0 && now - f.began > 0.5);
                }
            }
            let failed = r.failed.0 * 0.5f64.powf((now - r.failed.1) / 10.0);
            let pace = |i: usize| r.pace[i] * (-(now - r.paced) / [2.0, 10.0][i]).exp();
            let all = [
                log(r.speed),
                (r.delay.max(0.005).ln() + 2.5) / 1.2,
                f64::ln_1p(busy) / 2.0,
                f64::ln_1p(new) / 2.0,
                f64::ln_1p(large),
                log(got),
                log(r.lately),
                f64::ln_1p(now - r.since).min(5.0) / 2.0,
                f64::ln_1p(r.windows).min(5.0) / 3.0,
                failed,
                f64::ln_1p(now - r.taken).min(5.0) / 2.0,
                self.takes(road, now).ln(),
                log(pace(0)),
                log(pace(1)),
                // What each one gets, and how long the oldest has waited.
                log(r.lately / f64::max(busy, 1.0)),
                f64::ln_1p(oldest) / 2.0,
                f64::ln_1p(waits),
            ];
            for (x, v) in x.iter_mut().zip(all) {
                *x = v as f32;
            }
        }
        x[EACH * 2] = (self.takes(0, now) / self.takes(1, now)).ln() as f32;
        x[EACH * 2 + 1] = f64::ln_1p(now).min(5.0) as f32 / 3.0;
        x
    }

    /// A connection starts there. Gives its number.
    pub fn start(&mut self, road: usize, now: f64) -> u64 {
        self.next += 1;
        self.roads[road].taken = now;
        self.flows.insert(
            self.next,
            Flow {
                road,
                began: now,
                last: now,
                got: 0.0,
            },
        );
        self.next
    }

    pub fn connected(&mut self, road: usize, took: f64) {
        let r = &mut self.roads[road];
        // No real one is faster, and the model has never seen one that is.
        r.delay += (took.max(0.02) - r.delay) * 0.3;
        r.failed.0 = 0.0;
    }

    pub fn failed(&mut self, road: usize, now: f64) {
        let r = &mut self.roads[road];
        r.failed = ((r.failed.0 + 1.0).min(8.0), now);
    }

    pub fn moved(&mut self, flow: u64, bytes: usize, now: f64) {
        let Some(f) = self.flows.get_mut(&flow) else {
            return;
        };
        f.last = now;
        f.got += bytes as f64;
        let road = f.road;
        let r = &mut self.roads[road];
        let gone = now - r.paced;
        for (p, over) in r.pace.iter_mut().zip([2.0, 10.0]) {
            *p = *p * (-gone / over).exp() + bytes as f64 / over;
        }
        r.paced = now;
        let past = now - r.since;
        if past < WINDOW {
            r.moved += bytes as f64;
            return;
        }
        let speed = r.moved / past;
        r.lately = speed;
        r.windows += 1.0;
        // After a pause it says nothing about the network.
        if past < WINDOW * 2.0 {
            if speed > r.speed {
                r.speed = speed;
            } else if self.busy(road, now) > 1 {
                // Several wanted more and didn't get it.
                let r = &mut self.roads[road];
                r.speed = (r.speed + (speed - r.speed) * 0.3).max(20_000.0);
            }
        }
        let r = &mut self.roads[road];
        r.moved = bytes as f64;
        r.since = now;
    }

    pub fn end(&mut self, flow: u64) {
        self.flows.remove(&flow);
    }
}
