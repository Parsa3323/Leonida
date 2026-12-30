//! Simulated days on two networks, to train and measure how connections are
//! spread over them. The one that decides is the app's own `Picker`.

use super::{INPUTS, Net, Picker};
use std::sync::Arc;

/// xorshift, so every run is the same.
#[derive(Clone)]
pub struct Dice(pub u64);
impl Dice {
    pub fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Between the two, as likely to be 1 to 2 as 10 to 20.
    pub fn between(&mut self, a: f64, b: f64) -> f64 {
        a * (b / a).powf(self.roll())
    }
}

#[derive(Clone)]
pub struct Network {
    /// Bytes a second, and seconds there and back.
    speed: f64,
    delay: f64,
    /// When it stops working for a while, and for how long.
    gap: (f64, f64),
    /// What the speed is times, for every five seconds.
    changes: Vec<f64>,
}

impl Network {
    fn works(&self, t: f64) -> bool {
        t < self.gap.0 || t > self.gap.0 + self.gap.1
    }
    fn speed(&self, t: f64) -> f64 {
        self.speed * self.changes.get(t as usize / 5).unwrap_or(&1.0)
    }
}

pub const KINDS: [&str; 5] = [
    "alike",
    "Wi-Fi slow",
    "mobile slow",
    "one stops",
    "changing",
];

/// Wi-Fi and mobile data. Any other kind is a mix of all, to train on.
pub fn networks(d: &mut Dice, kind: usize) -> [Network; 2] {
    let fast = d.between(2e6, 1.2e7);
    let slow = d.between(1.5e5, 1e6);
    let near = |d: &mut Dice| d.between(0.03, 0.12);
    let far = |d: &mut Dice| d.between(0.1, 0.4);
    let any = |d: &mut Dice| (d.between(1e5, 2e7), d.between(0.02, 0.5));
    let two = match kind {
        1 => [(slow, far(d)), (fast, near(d))],
        2 => [(fast, near(d)), (slow, far(d))],
        0 | 3 | 4 => [(fast, near(d)), (d.between(0.5, 2.0) * fast, near(d))],
        _ => [any(d), any(d)],
    };
    let changing = kind == 4 || kind > 4 && d.roll() < 0.4;
    let mut nets = two.map(|(speed, delay)| Network {
        speed,
        delay,
        gap: (1e9, 0.0),
        changes: if changing {
            (0..30).map(|_| d.between(0.15, 1.5)).collect()
        } else {
            Vec::new()
        },
    });
    if kind == 3 || kind > 4 && d.roll() < 0.25 {
        nets[usize::from(d.roll() < 0.5)].gap = (d.between(5.0, 40.0), d.between(5.0, 15.0));
    }
    nets
}

pub struct Load {
    page: usize,
    at: f64,
    size: f64,
}

/// Someone opening pages, with a download now and then, for a minute.
pub fn day(d: &mut Dice) -> Vec<Load> {
    let (mut all, mut at, mut page) = (Vec::new(), 0.5, 0);
    while at < 60.0 {
        if d.roll() < 0.15 {
            for _ in 0..4 {
                let size = d.between(1e6, 6e6);
                all.push(Load { page, at, size });
            }
        } else {
            for _ in 0..(d.between(4.0, 30.0) as usize) {
                let at = at + d.roll() * 0.4;
                let size = d.between(3e3, 8e5);
                all.push(Load { page, at, size });
            }
        }
        page += 1;
        at += d.between(1.0, 8.0);
    }
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    all
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Only(usize),
    Turns,
    Rule,
    Model,
}

#[derive(Clone)]
struct Going {
    load: usize,
    road: usize,
    flow: u64,
    /// When it's connected, and when the first answers come.
    there: f64,
    from: f64,
    known: bool,
    left: f64,
    window: f64,
}

#[derive(Clone)]
pub struct Life<'a> {
    nets: &'a [Network; 2],
    loads: &'a [Load],
    how: How,
    pub picker: Picker,
    pub next: usize,
    going: Vec<Going>,
    pub now: f64,
    /// When each was done, by load.
    done: Vec<f64>,
}

impl<'a> Life<'a> {
    pub fn new(
        nets: &'a [Network; 2],
        loads: &'a [Load],
        how: How,
        model: Option<Arc<Net>>,
    ) -> Self {
        let mut picker = Picker::new(matches!(how, How::Rule | How::Model));
        picker.model = model.filter(|_| how == How::Model);
        let done = vec![f64::MAX; loads.len()];
        Life {
            nets,
            loads,
            how,
            picker,
            next: 0,
            going: Vec::new(),
            now: 0.0,
            done,
        }
    }

    pub fn over(&self) -> bool {
        self.next == self.loads.len() && self.going.is_empty() || self.now > 400.0
    }

    /// A hundredth of a second. `choose` may decide for a load in place of the picker.
    pub fn step(&mut self, choose: &mut dyn FnMut(usize, &Picker, f64) -> Option<usize>) {
        const STEP: f64 = 0.01;
        self.now += STEP;
        let now = self.now;
        while self.next < self.loads.len() && self.loads[self.next].at <= now {
            let load = self.next;
            let mut road = match self.how {
                How::Only(r) => r,
                _ => choose(load, &self.picker, now).unwrap_or_else(|| self.picker.pick(now)),
            };
            let mut start = now;
            if !self.nets[road].works(now) {
                if !matches!(self.how, How::Only(_)) && self.nets[1 - road].works(now) {
                    // What `connect` does about it.
                    let late = (self.picker.roads[road].delay * 2.0 + 0.15).min(3.0);
                    self.picker.failed(road, now);
                    start += if self.how == How::Turns { 8.0 } else { late };
                    road = 1 - road;
                } else {
                    start = self.nets[road].gap.0 + self.nets[road].gap.1;
                }
            }
            let flow = self.picker.start(road, now);
            let delay = self.nets[road].delay;
            self.going.push(Going {
                load,
                road,
                flow,
                there: start + delay,
                // Connecting, TLS and asking.
                from: start + delay * 3.0,
                known: false,
                left: self.loads[load].size,
                window: 15e3,
            });
            self.next += 1;
        }
        for g in self.going.iter_mut().filter(|g| !g.known && g.there <= now) {
            g.known = true;
            self.picker.connected(g.road, self.nets[g.road].delay);
        }
        for (r, net) in self.nets.iter().enumerate() {
            if !net.works(now) {
                continue;
            }
            // What each may have on its way, then the network's own limit.
            let mut order: Vec<(f64, usize)> = self
                .going
                .iter()
                .enumerate()
                .filter(|(_, g)| g.road == r && g.from <= now)
                .map(|(i, g)| (g.window / net.delay, i))
                .collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (count, mut left) = (order.len(), net.speed(now));
            for (n, (wants, i)) in order.into_iter().enumerate() {
                let rate = wants.min(left / (count - n) as f64);
                left -= rate;
                let g = &mut self.going[i];
                let got = (rate * STEP).min(g.left);
                g.left -= got;
                g.window += got;
                self.picker.moved(g.flow, got as usize, now);
            }
        }
        let (picker, done) = (&mut self.picker, &mut self.done);
        self.going.retain(|g| {
            if g.left > 0.5 {
                return true;
            }
            picker.end(g.flow);
            done[g.load] = now;
            false
        });
    }

    /// Seconds each page took that began before `until`.
    pub fn pages(&self, until: f64) -> Vec<f64> {
        let mut all: Vec<(f64, f64)> = Vec::new();
        for (l, done) in self
            .loads
            .iter()
            .zip(&self.done)
            .filter(|(l, _)| l.at < until)
        {
            if all.len() <= l.page {
                all.resize(l.page + 1, (f64::MAX, 0.0));
            }
            let p = &mut all[l.page];
            *p = (p.0.min(l.at), p.1.max(done.min(400.0)));
        }
        let begun = all.into_iter().filter(|p| p.0 < f64::MAX);
        begun.map(|p| p.1 - p.0).collect()
    }

    /// How long all that began before `until` took, where twice as long
    /// counts the same for a short one as for a long one.
    fn cost(&self, until: f64) -> f64 {
        let pages: f64 = self
            .pages(until)
            .iter()
            .map(|t| (0.2 + t).ln() + 0.25 * t.min(30.0))
            .sum();
        let each = self
            .loads
            .iter()
            .zip(&self.done)
            .filter(|(l, _)| l.at < until);
        pages
            + 0.05
                * each
                    .map(|(l, d)| (0.1 + d.min(400.0) - l.at).ln())
                    .sum::<f64>()
    }
}

/// The mean time of a page. `warm` has it know the networks from before.
pub fn mean(
    nets: &[Network; 2],
    loads: &[Load],
    how: How,
    model: Option<Arc<Net>>,
    warm: bool,
) -> f64 {
    let run = |before: Option<Picker>| {
        let mut l = Life::new(nets, loads, how, model.clone());
        if let Some(b) = before {
            for (road, old) in l.picker.roads.iter_mut().zip(&b.roads) {
                (road.speed, road.delay) = (old.speed, old.delay);
            }
        }
        while !l.over() {
            l.step(&mut |_, _, _| None);
        }
        l
    };
    let mut l = run(None);
    if warm {
        l = run(Some(l.picker));
    }
    let pages = l.pages(f64::MAX);
    pages.iter().sum::<f64>() / pages.len() as f64
}

/// Moments where a connection could go either way: what the model sees, and
/// how much better mobile data turned out than Wi-Fi.
#[allow(dead_code)]
pub fn moments(d: &mut Dice, model: Option<&Arc<Net>>, out: &mut Vec<([f32; INPUTS], f32)>) {
    let kind = if d.roll() < 0.5 {
        9
    } else {
        (d.roll() * 5.0) as usize
    };
    let nets = networks(d, kind);
    let loads = day(d);
    let how = if model.is_some() {
        How::Model
    } else {
        How::Rule
    };
    let mut l = Life::new(&nets, &loads, how, model.cloned());
    if d.roll() < 0.5 {
        // It knew them from before, about right.
        for (road, net) in l.picker.roads.iter_mut().zip(&nets) {
            road.speed = net.speed * d.between(0.4, 1.3);
            road.delay = net.delay * d.between(0.8, 1.3);
        }
    }
    let wild = if d.roll() < 0.5 { 0.0 } else { 0.2 };
    let mut at: Vec<usize> = (0..4)
        .map(|_| (d.roll() * loads.len() as f64) as usize)
        .collect();
    at.push((d.roll() * 30.0).min(loads.len() as f64 - 1.0) as usize);
    at.sort_unstable();
    at.dedup();
    for k in at {
        while !l.over() && (l.next < k || l.loads[k].at > l.now + 0.01) {
            let mut other = d.clone();
            l.step(&mut |i, _, _| {
                (i < k && other.roll() < wild).then(|| usize::from(other.roll() < 0.5))
            });
            *d = other;
        }
        if l.over() || l.next > k {
            continue;
        }
        let until = loads[k].at + 8.0;
        let mut sees = [0.0; INPUTS];
        let costs = [0, 1].map(|road| {
            let mut l = l.clone();
            while !l.over()
                && (l.now < until || l.going.iter().any(|g| loads[g.load].at < until))
                && l.now < until + 60.0
            {
                l.step(&mut |i, p, now| {
                    (i == k).then(|| {
                        sees = p.sees(now);
                        road
                    })
                });
            }
            l.cost(until)
        });
        out.push((sees, (costs[0] - costs[1]).clamp(-3.0, 3.0) as f32));
    }
}
