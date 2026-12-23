//! Measures the time and size of response compression at each level; the levels of
//! `server::compress` were chosen by these measurements. Run it on the machine you want to judge,
//! as a release build, the way the server runs:
//!
//! ```sh
//! cargo run --release -p server --example compress_levels -- <file.json>…
//! ```
//!
//! For each file it prints the size, then for gzip 1–9 and brotli 0–11 the compressed size, its
//! share and the median time of five runs on one thread.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::as_conversions,
    clippy::float_arithmetic,
    reason = "a measuring tool, not the product"
)]

use std::time::{Duration, Instant};

use server::compress::{Coding, encode};

fn median(mut runs: Vec<Duration>) -> Duration {
    runs.sort();
    runs[runs.len() / 2]
}

fn main() {
    for path in std::env::args().skip(1) {
        let data = std::fs::read(&path).expect("read the file");
        println!("{path}: {} bytes", data.len());
        let codings = (1..=9u32)
            .map(|l| (Coding::Gzip, l))
            .chain((0..=11u32).map(|q| (Coding::Br, q)));
        for (coding, level) in codings {
            let mut size = 0;
            let runs = (0..5)
                .map(|_| {
                    let t = Instant::now();
                    size = encode(coding, &data, level).expect("encode").len();
                    t.elapsed()
                })
                .collect();
            let t = median(runs);
            println!(
                "  {coding:>4} {level:>2}: {size:>9} bytes ({:>5.1} %) {:>8.1} ms",
                size as f64 * 100.0 / data.len() as f64,
                t.as_secs_f64() * 1000.0
            );
        }
    }
}
