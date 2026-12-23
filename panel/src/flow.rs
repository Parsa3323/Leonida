//! A smart server's flow: blocks joined by lines, starting where someone
//! connects or every few minutes. The panel runs the timed part and Leonida
//! runs the connecting part, both with this file, so they always agree.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::future::Future;

/// A server a block is about: one of the panel's by its id, or the one a
/// "Make a server" block keeps, by that block's id.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
#[serde(untagged)]
pub enum Ref {
    Id(i64),
    Made { made: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Under,
    Over,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    All,
    Any,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    /// The one that answers fastest, then the next.
    Fastest,
    /// In the order they're listed.
    Listed,
    /// A different one each time, to spread people out.
    Random,
}

/// Something an If block asks.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "test", rename_all = "snake_case")]
pub enum Ask {
    /// Any of them answers, or with `not`, none does.
    Answers {
        servers: Vec<Ref>,
        #[serde(default)]
        not: bool,
    },
    /// How fast the fastest of them answers.
    Ping { servers: Vec<Ref>, op: Op, ms: u32 },
    /// Between two times of the person's day, like 18:00 and 23:30.
    Time { from: String, to: String },
    /// "phone" or "computer".
    Device { device: String },
    /// Gigabytes the person has left.
    Data { op: Op, gb: f64 },
    /// People's apps told the panel they can't reach any of them.
    Unreachable {
        servers: Vec<Ref>,
        people: u32,
        minutes: u32,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    /// Someone connects. Runs in their app.
    Connected,
    /// Every few minutes. Runs on the panel.
    Every {
        minutes: u32,
    },
    /// Tries servers until one works, which ends the flow.
    Connect {
        servers: Vec<Ref>,
        how: Pick,
    },
    If {
        #[serde(rename = "match")]
        all: Match,
        asks: Vec<Ask>,
    },
    Repeat {
        times: u32,
    },
    Wait {
        seconds: u32,
    },
    /// Shows the person a message.
    Tell {
        text: String,
    },
    /// Keeps one server the panel runs, and replaces it when people can't
    /// reach it.
    Make {
        name: String,
        /// Settings of the panel's own inbound to copy.
        #[serde(default)]
        like: Option<i64>,
        /// Or an inbound's settings, as the Xray page sends them.
        #[serde(default)]
        spec: serde_json::Value,
        from: u16,
        to: u16,
        people: u32,
        minutes: u32,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Node {
    pub id: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(flatten)]
    pub kind: Kind,
}

/// A line from one block's way out to another block.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Edge {
    pub from: String,
    pub out: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Flow {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// The most blocks one run goes through, so repeats inside repeats end.
const STEPS: usize = 300;

/// What a run needs from where it runs.
pub trait World: Sync {
    fn ask(&self, ask: &Ask) -> impl Future<Output = bool> + Send;
    /// True once connected, which ends the run.
    fn connect(&self, servers: &[Ref], how: Pick) -> impl Future<Output = bool> + Send;
    fn wait(&self, seconds: u32) -> impl Future<Output = ()> + Send;
    fn tell(&self, text: &str) -> impl Future<Output = ()> + Send;
    /// True when there's a server to use.
    fn make(&self, node: &Node) -> impl Future<Output = bool> + Send;
}

/// How a run went.
pub struct Ran {
    /// The blocks it went through, in order.
    #[allow(dead_code)]
    pub path: Vec<String>,
    #[allow(dead_code)]
    pub connected: bool,
}

impl Kind {
    /// The ways out of a block.
    fn outs(&self) -> &'static [&'static str] {
        match self {
            Kind::Connected | Kind::Every { .. } | Kind::Wait { .. } | Kind::Tell { .. } => {
                &["next"]
            }
            Kind::Connect { .. } => &["failed"],
            Kind::If { .. } => &["yes", "no"],
            Kind::Repeat { .. } => &["each", "done"],
            Kind::Make { .. } => &["next", "failed"],
            Kind::Unknown => &[],
        }
    }

    pub fn servers(&self) -> Vec<Ref> {
        match self {
            Kind::Connect { servers, .. } => servers.clone(),
            Kind::If { asks, .. } => asks
                .iter()
                .flat_map(|a| match a {
                    Ask::Answers { servers, .. }
                    | Ask::Ping { servers, .. }
                    | Ask::Unreachable { servers, .. } => servers.clone(),
                    _ => Vec::new(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn servers_mut(&mut self) -> Vec<&mut Vec<Ref>> {
        match self {
            Kind::Connect { servers, .. } => vec![servers],
            Kind::If { asks, .. } => asks
                .iter_mut()
                .filter_map(|a| match a {
                    Ask::Answers { servers, .. }
                    | Ask::Ping { servers, .. }
                    | Ask::Unreachable { servers, .. } => Some(servers),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

impl Flow {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    fn after(&self, id: &str, out: &str) -> Option<&Node> {
        let e = self.edges.iter().find(|e| e.from == id && e.out == out)?;
        self.node(&e.to)
    }

    pub fn start(&self) -> Option<&Node> {
        self.nodes
            .iter()
            .find(|n| matches!(n.kind, Kind::Connected))
    }

    /// The timed starts, with their minutes.
    pub fn timers(&self) -> Vec<(&Node, u32)> {
        self.nodes
            .iter()
            .filter_map(|n| match n.kind {
                Kind::Every { minutes } => Some((n, minutes.max(1))),
                _ => None,
            })
            .collect()
    }

    /// The blocks a start leads to, itself too.
    pub fn reached(&self, from: &str) -> HashSet<String> {
        let mut seen = HashSet::new();
        let mut left = vec![from.to_string()];
        while let Some(id) = left.pop() {
            if seen.insert(id.clone()) {
                left.extend(
                    self.edges
                        .iter()
                        .filter(|e| e.from == id)
                        .map(|e| e.to.clone()),
                );
            }
        }
        seen
    }

    /// Whether this version knows every block and question in it. The app
    /// asks to be updated otherwise, rather than do half of a flow.
    #[allow(dead_code)]
    pub fn known(&self) -> bool {
        self.nodes.iter().all(|n| match &n.kind {
            Kind::Unknown => false,
            Kind::If { asks, .. } => !asks.iter().any(|a| matches!(a, Ask::Unknown)),
            _ => true,
        })
    }

    /// The connecting part alone, for people's apps, with made servers by
    /// the ids they have now.
    pub fn for_apps(&self, made: &HashMap<String, i64>) -> Flow {
        let Some(start) = self.start() else {
            return Flow::default();
        };
        let keep = self.reached(&start.id);
        let mut nodes: Vec<Node> = self
            .nodes
            .iter()
            .filter(|n| keep.contains(&n.id))
            .cloned()
            .collect();
        for n in &mut nodes {
            for list in n.kind.servers_mut() {
                *list = list
                    .iter()
                    .filter_map(|r| resolve(r, made))
                    .map(Ref::Id)
                    .collect();
            }
        }
        Flow {
            nodes,
            edges: self
                .edges
                .iter()
                .filter(|e| keep.contains(&e.from))
                .cloned()
                .collect(),
        }
    }

    /// What's wrong with it, in words for the owner, and the block it's in.
    /// `hosting` is whether the panel may run servers of its own.
    pub fn check(&self, hosting: bool) -> Result<(), (Option<String>, String)> {
        let at = |n: &Node, text: &str| Err((Some(n.id.clone()), text.to_string()));
        let whole = |text: &str| Err((None, text.to_string()));
        if self.nodes.len() > 100 {
            return whole("A flow can have up to 100 blocks");
        }
        let mut ids = HashSet::new();
        for n in &self.nodes {
            if n.id.is_empty() || n.id.len() > 40 || !ids.insert(n.id.as_str()) {
                return whole("Two blocks have the same id");
            }
        }
        let mut used = HashSet::new();
        for e in &self.edges {
            let (Some(from), Some(to)) = (self.node(&e.from), self.node(&e.to)) else {
                return whole("A line leads to a block that's gone");
            };
            if !from.kind.outs().contains(&e.out.as_str()) || !used.insert((&e.from, &e.out)) {
                return at(from, "This block has a line it can't have");
            }
            if matches!(to.kind, Kind::Connected | Kind::Every { .. }) {
                return at(to, "Nothing can lead to a start");
            }
        }
        if let Some(n) = self.looped() {
            return at(n, "These blocks go round in a circle. Use Repeat instead");
        }
        let starts = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, Kind::Connected))
            .count();
        let Some(start) = self.start().filter(|_| starts == 1) else {
            return whole("A flow needs one When someone connects block");
        };
        let in_app = self.reached(&start.id);
        let on_panel: HashSet<String> = self
            .timers()
            .iter()
            .flat_map(|(n, _)| self.reached(&n.id))
            .collect();
        if !self
            .nodes
            .iter()
            .any(|n| in_app.contains(&n.id) && matches!(n.kind, Kind::Connect { .. }))
        {
            return at(start, "Lead this to a Connect block");
        }
        for n in &self.nodes {
            let (app, panel) = (in_app.contains(&n.id), on_panel.contains(&n.id));
            for r in n.kind.servers() {
                if let Ref::Made { made } = &r
                    && !self
                        .node(made)
                        .is_some_and(|m| matches!(m.kind, Kind::Make { .. }))
                {
                    return at(n, "The block that made one of these servers is gone");
                }
            }
            match &n.kind {
                Kind::Unknown => return at(n, "The panel doesn't know this block"),
                Kind::Every { minutes } if !(1..=1440).contains(minutes) => {
                    return at(n, "Choose from 1 to 1440 minutes");
                }
                Kind::Connect { servers, .. } => {
                    if panel {
                        return at(
                            n,
                            "Only people's apps connect, so put this under When someone connects",
                        );
                    }
                    if servers.is_empty() && app {
                        return at(n, "Choose at least one server");
                    }
                }
                Kind::Tell { text } => {
                    if panel {
                        return at(
                            n,
                            "Only people's apps show messages, so put this under When someone connects",
                        );
                    }
                    if app && (text.trim().is_empty() || text.chars().count() > 200) {
                        return at(n, "Write a message of up to 200 characters");
                    }
                }
                Kind::Repeat { times } if !(1..=20).contains(times) => {
                    return at(n, "Repeat from 1 to 20 times");
                }
                Kind::Wait { seconds } if !(1..=60).contains(seconds) => {
                    return at(n, "Wait from 1 to 60 seconds");
                }
                Kind::If { asks, .. } => {
                    if asks.is_empty() || asks.len() > 10 {
                        return at(n, "Ask from 1 to 10 things");
                    }
                    for a in asks {
                        if let Err(why) = a.check(app, panel) {
                            return at(n, why);
                        }
                    }
                }
                Kind::Make {
                    name,
                    from,
                    to,
                    people,
                    minutes,
                    ..
                } => {
                    if app {
                        return at(
                            n,
                            "Only the panel makes servers, so put this under Every few minutes",
                        );
                    }
                    if !hosting {
                        return at(
                            n,
                            "This panel doesn't host servers. Change that in Settings, under What it's for",
                        );
                    }
                    if name.trim().is_empty() || name.chars().count() > 60 {
                        return at(n, "Give the server a name");
                    }
                    if *from < 1 || from > to {
                        return at(n, "Choose the ports from low to high");
                    }
                    if !(1..=100).contains(people) || !(5..=1440).contains(minutes) {
                        return at(n, "Choose 1 to 100 people and 5 to 1440 minutes");
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// A block that leads back to itself.
    fn looped(&self) -> Option<&Node> {
        // Blocks nothing leads to are taken away until none are left. What
        // stays is in a circle, or after one.
        let mut into: HashMap<&str, usize> = HashMap::new();
        for e in &self.edges {
            *into.entry(&e.to).or_default() += 1;
        }
        let mut free: Vec<&str> = self
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .filter(|id| !into.contains_key(id))
            .collect();
        let mut gone = HashSet::new();
        while let Some(id) = free.pop() {
            gone.insert(id);
            for e in self.edges.iter().filter(|e| e.from == id) {
                if let Some(n) = into.get_mut(e.to.as_str()) {
                    *n -= 1;
                    if *n == 0 {
                        free.push(&e.to);
                    }
                }
            }
        }
        self.nodes.iter().find(|n| !gone.contains(n.id.as_str()))
    }

    /// Goes through the blocks from a start. A way out with no line ends
    /// that way, or goes back to the Repeat it's in.
    pub async fn run<W: World>(&self, start: &str, world: &W) -> Ran {
        let mut path = Vec::new();
        let mut repeats: Vec<(&Node, u32)> = Vec::new();
        let mut now = self.node(start);
        while path.len() < STEPS {
            let Some(n) = now else {
                let Some((r, left)) = repeats.pop() else {
                    break;
                };
                now = if left > 0 {
                    repeats.push((r, left - 1));
                    self.after(&r.id, "each")
                } else {
                    self.after(&r.id, "done")
                };
                // An empty Repeat would only spin.
                if now.is_none() && left > 0 {
                    repeats.pop();
                    now = self.after(&r.id, "done");
                }
                continue;
            };
            path.push(n.id.clone());
            let out = match &n.kind {
                Kind::Connected | Kind::Every { .. } => "next",
                Kind::Connect { servers, how } => {
                    if world.connect(servers, *how).await {
                        return Ran {
                            path,
                            connected: true,
                        };
                    }
                    "failed"
                }
                Kind::If { all, asks } => {
                    let mut yes = *all == Match::All;
                    for a in asks {
                        let is = world.ask(a).await;
                        if is != (*all == Match::All) {
                            yes = is;
                            break;
                        }
                    }
                    if yes { "yes" } else { "no" }
                }
                Kind::Repeat { times } => {
                    repeats.push((n, *times));
                    now = None;
                    continue;
                }
                Kind::Wait { seconds } => {
                    world.wait((*seconds).min(60)).await;
                    "next"
                }
                Kind::Tell { text } => {
                    world.tell(text).await;
                    "next"
                }
                Kind::Make { .. } => {
                    if world.make(n).await {
                        "next"
                    } else {
                        "failed"
                    }
                }
                Kind::Unknown => break,
            };
            now = self.after(&n.id, out);
        }
        Ran {
            path,
            connected: false,
        }
    }
}

impl Ask {
    fn check(&self, app: bool, panel: bool) -> Result<(), &'static str> {
        match self {
            Ask::Unknown => return Err("The panel doesn't know one of these questions"),
            Ask::Answers { servers, .. }
            | Ask::Ping { servers, .. }
            | Ask::Unreachable { servers, .. }
                if servers.is_empty() =>
            {
                return Err("Choose at least one server to ask about");
            }
            _ => {}
        }
        match self {
            Ask::Time { .. } | Ask::Device { .. } | Ask::Data { .. } if panel => Err(
                "The time, the device and the data left are about a person, so ask them under When someone connects",
            ),
            Ask::Unreachable { .. } if app => {
                Err("Under When someone connects, ask whether the server answers instead")
            }
            Ask::Unreachable {
                people, minutes, ..
            } if !(1..=100).contains(people) || !(5..=1440).contains(minutes) => {
                Err("Choose 1 to 100 people and 5 to 1440 minutes")
            }
            Ask::Time { from, to } if minute(from).is_none() || minute(to).is_none() => {
                Err("Write times like 18:30")
            }
            Ask::Device { device } if device != "phone" && device != "computer" => {
                Err("Choose a phone or a computer")
            }
            Ask::Data { gb, .. } if !gb.is_finite() || *gb <= 0.0 => {
                Err("Write how much data, like 5")
            }
            _ => Ok(()),
        }
    }
}

pub fn resolve(r: &Ref, made: &HashMap<String, i64>) -> Option<i64> {
    match r {
        Ref::Id(id) => Some(*id),
        Ref::Made { made: node } => made.get(node).copied(),
    }
}

/// "18:30" as minutes into the day.
pub fn minute(text: &str) -> Option<u32> {
    let (h, m) = text.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Whether a time is between two, over midnight too.
#[allow(dead_code)]
pub fn between(now: u32, from: &str, to: &str) -> bool {
    let (Some(from), Some(to)) = (minute(from), minute(to)) else {
        return false;
    };
    if from <= to {
        (from..to).contains(&now)
    } else {
        now >= from || now < to
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::Mutex;

    /// Says what it did. The servers in it work.
    struct Fake(Vec<i64>, Mutex<Vec<String>>);

    impl World for Fake {
        async fn ask(&self, ask: &Ask) -> bool {
            match ask {
                Ask::Answers { servers, not } => {
                    servers
                        .iter()
                        .any(|s| matches!(s, Ref::Id(id) if self.0.contains(id)))
                        != *not
                }
                _ => false,
            }
        }
        async fn connect(&self, servers: &[Ref], _: Pick) -> bool {
            self.1
                .lock()
                .unwrap()
                .push(format!("connect {}", servers.len()));
            servers
                .iter()
                .any(|s| matches!(s, Ref::Id(id) if self.0.contains(id)))
        }
        async fn wait(&self, seconds: u32) {
            self.1.lock().unwrap().push(format!("wait {seconds}"));
        }
        async fn tell(&self, text: &str) {
            self.1.lock().unwrap().push(format!("tell {text}"));
        }
        async fn make(&self, _: &Node) -> bool {
            self.1.lock().unwrap().push("make".into());
            true
        }
    }

    fn flow(nodes: Value, edges: &[(&str, &str, &str)]) -> Flow {
        let edges: Vec<Value> = edges
            .iter()
            .map(|(f, o, t)| json!({ "from": f, "out": o, "to": t }))
            .collect();
        serde_json::from_value(json!({ "nodes": nodes, "edges": edges })).unwrap()
    }

    fn run(f: &Flow, from: &str, up: &[i64]) -> (Ran, Vec<String>) {
        let w = Fake(up.to_vec(), Mutex::default());
        // Nothing in the fake waits, so the first poll finishes it.
        let ran = {
            let mut run = std::pin::pin!(f.run(from, &w));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            match run.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(r) => r,
                std::task::Poll::Pending => panic!("it waited"),
            }
        };
        (ran, w.1.into_inner().unwrap())
    }

    fn sample() -> Flow {
        flow(
            json!([
                { "id": "s", "type": "connected" },
                { "id": "r", "type": "repeat", "times": 3 },
                { "id": "c", "type": "connect", "servers": [1, 2], "how": "fastest" },
                { "id": "w", "type": "wait", "seconds": 5 },
                { "id": "b", "type": "connect", "servers": [{ "made": "m" }], "how": "listed" },
                { "id": "t", "type": "tell", "text": "All down" },
                { "id": "e", "type": "every", "minutes": 5 },
                { "id": "i", "type": "if", "match": "all", "asks": [{ "test": "answers", "servers": [1], "not": true }] },
                { "id": "m", "type": "make", "name": "Spare", "from": 20000, "to": 30000, "people": 1, "minutes": 30 }
            ]),
            &[
                ("s", "next", "r"),
                ("r", "each", "c"),
                ("c", "failed", "w"),
                ("r", "done", "b"),
                ("b", "failed", "t"),
                ("e", "next", "i"),
                ("i", "yes", "m"),
            ],
        )
    }

    #[test]
    fn repeats_then_moves_on() {
        let f = sample();
        f.check(true).unwrap();
        let (ran, did) = run(&f, "s", &[]);
        assert!(!ran.connected);
        assert_eq!(
            did,
            [
                "connect 2",
                "wait 5",
                "connect 2",
                "wait 5",
                "connect 2",
                "wait 5",
                "connect 1",
                "tell All down"
            ]
        );
        let (ran, did) = run(&f, "s", &[2]);
        assert!(ran.connected);
        assert_eq!(ran.path, ["s", "r", "c"]);
        assert_eq!(did, ["connect 2"]);
    }

    #[test]
    fn makes_only_when_asked() {
        let f = sample();
        assert_eq!(run(&f, "e", &[]).1, ["make"]);
        assert!(run(&f, "e", &[1]).1.is_empty());
    }

    #[test]
    fn repeats_inside_repeats_end() {
        let f = flow(
            json!([
                { "id": "s", "type": "connected" },
                { "id": "a", "type": "repeat", "times": 20 },
                { "id": "b", "type": "repeat", "times": 20 },
                { "id": "c", "type": "connect", "servers": [1], "how": "listed" }
            ]),
            &[("s", "next", "a"), ("a", "each", "b"), ("b", "each", "c")],
        );
        f.check(true).unwrap();
        assert_eq!(run(&f, "s", &[]).0.path.len(), STEPS);
    }

    #[test]
    fn apps_get_only_their_part() {
        let f = sample().for_apps(&HashMap::from([("m".to_string(), 9)]));
        assert!(f.node("m").is_none() && f.node("e").is_none());
        assert_eq!(f.node("b").unwrap().kind.servers(), [Ref::Id(9)]);
        let none = sample().for_apps(&HashMap::new());
        assert!(none.node("b").unwrap().kind.servers().is_empty());
    }

    #[test]
    fn says_what_is_wrong() {
        let why = |f: &Flow, hosting| f.check(hosting).unwrap_err();
        assert!(why(&sample(), false).1.contains("doesn't host"));
        let mut f = sample();
        f.edges.push(Edge {
            from: "w".into(),
            out: "next".into(),
            to: "r".into(),
        });
        assert!(why(&f, true).1.contains("circle"));
        let mut f = sample();
        f.edges.push(Edge {
            from: "t".into(),
            out: "next".into(),
            to: "m".into(),
        });
        assert_eq!(why(&f, true).0.as_deref(), Some("m"));
        let mut f = sample();
        f.nodes.retain(|n| n.id != "m");
        f.edges.retain(|e| e.to != "m");
        assert_eq!(why(&f, true).0.as_deref(), Some("b"));
        assert!(why(&Flow::default(), true).0.is_none());
    }

    #[test]
    fn unknown_blocks_read_and_stop() {
        let f = flow(
            json!([{ "id": "s", "type": "connected" }, { "id": "x", "type": "teleport", "far": 3 }]),
            &[("s", "next", "x")],
        );
        assert!(matches!(f.node("x").unwrap().kind, Kind::Unknown));
        assert_eq!(run(&f, "s", &[]).0.path, ["s", "x"]);
        assert!(f.check(true).is_err());
        assert!(!f.known());
    }

    #[test]
    fn times_go_over_midnight() {
        assert!(between(23 * 60, "22:00", "06:00"));
        assert!(between(60, "22:00", "06:00"));
        assert!(!between(12 * 60, "22:00", "06:00"));
        assert!(between(12 * 60, "08:00", "18:00"));
        assert_eq!(minute("24:00"), None);
    }
}
