//! Measures how fast this computer solves and checks the posting puzzle.

use std::{sync::atomic::AtomicBool, time::Instant};
use torboard_core::work;

fn main() {
    let go = AtomicBool::new(false);
    let (effort, rounds) = (300, 60);
    let start = Instant::now();
    let solved: Vec<_> = (0..rounds).map(|i: u64| work::solve(&i.to_le_bytes(), effort, &go).unwrap()).collect();
    let per_second = (effort * rounds) as f64 / start.elapsed().as_secs_f64();
    println!("solutions found per second: about {per_second:.0} (assumed: {})", work::EFFORT_PER_SECOND);

    let start = Instant::now();
    for (i, w) in solved.iter().enumerate() {
        work::verify(&(i as u64).to_le_bytes(), w, effort).unwrap();
    }
    println!("one check: {:.0} microseconds", start.elapsed().as_micros() as f64 / rounds as f64);
}
