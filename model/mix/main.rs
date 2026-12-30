//! rustc -O main.rs -o out/mix && out/mix moments <seed> <seconds> <file> [model]
//!                              && out/mix compare <seed> <worlds> [model]
#[allow(dead_code)]
#[path = "../../src-tauri/src/ways/pick.rs"]
mod pick;
mod world;
use pick::{INPUTS, Net, Picker};

use std::io::Write;
use std::sync::Arc;
use std::time::Instant;
use world::*;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let seed: u64 = a[1].parse().unwrap();
    let count: usize = a[2].parse().unwrap();
    // Leaves the computer some for itself.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() * 2 / 3);
    let load = |i: usize| {
        let bytes = a.get(i).map(|f| std::fs::read(f).unwrap())?;
        Some(Arc::new(pick::Net::read(&bytes).expect("a model for this version")))
    };
    if a[0] == "moments" {
        let (model, started) = (load(4), Instant::now());
        let all: Vec<_> = std::thread::scope(|s| {
            let each: Vec<_> = (0..threads as u64)
                .map(|t| {
                    let model = &model;
                    s.spawn(move || {
                        let mut d = Dice(seed * 1_000_003 + t * 7919 + 1);
                        let mut out = Vec::new();
                        while started.elapsed().as_secs() < count as u64 {
                            moments(&mut d, model.as_ref(), &mut out);
                        }
                        out
                    })
                })
                .collect();
            each.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        let mut f = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
        for (x, y) in &all {
            for v in x.iter().chain([y]) {
                f.write_all(&v.to_le_bytes()).unwrap();
            }
        }
        println!("{} moments", all.len());
        return;
    }
    let model = load(3);
    println!("{:<12} {:>7} {:>7} {:>7} {:>7} {:>7} | model beats rule, better one", "", "Wi-Fi", "mobile", "turns", "rule", "model");
    for warm in [false, true] {
        println!("{}", if warm { "used before" } else { "first time" });
        for (kind, name) in KINDS.iter().enumerate() {
            let rows: Vec<[f64; 5]> = std::thread::scope(|s| {
                let each: Vec<_> = (0..threads)
                    .map(|t| {
                        let model = &model;
                        s.spawn(move || {
                            (t..count).step_by(threads).map(|n| {
                                let mut d = Dice(seed * 65_537 + (n * 7 + kind) as u64 * 104_729 + 1);
                                (0..9).for_each(|_| _ = d.roll());
                                let nets = networks(&mut d, kind);
                                let loads = day(&mut d);
                                let how = [How::Only(0), How::Only(1), How::Turns, How::Rule, How::Model];
                                how.map(|h| if h == How::Model && model.is_none() { f64::NAN } else { mean(&nets, &loads, h, model.clone(), warm) })
                            }).collect::<Vec<_>>()
                        })
                    })
                    .collect();
                each.into_iter().flat_map(|t| t.join().unwrap()).collect()
            });
            let m = |i: usize| rows.iter().map(|r| r[i]).sum::<f64>() / rows.len() as f64;
            let wins = |f: &dyn Fn(&[f64; 5]) -> bool| rows.iter().filter(|r| f(r)).count() * 100 / rows.len();
            println!("{name:<12} {:7.2} {:7.2} {:7.2} {:7.2} {:7.2} | {}% {}%", m(0), m(1), m(2), m(3), m(4), wins(&|r| r[4] < r[3]), wins(&|r| r[4] < r[0].min(r[1])));
        }
    }
}
