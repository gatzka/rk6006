//! Read-only: polls like `watch` and reports how many requests needed a
//! retry, to be run next to other users of the port.
//! `cargo run -p riden --example contend -- <port>`
use std::thread::sleep;
use std::time::{Duration, Instant};

use riden::{Device, LinkConfig};

fn main() -> riden::Result<()> {
    let Some(port) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run -p riden --example contend -- <port>");
        std::process::exit(2);
    };
    let mut dev = Device::open(&port, LinkConfig::default())?;
    let start = Instant::now();
    let (mut ok, mut failed, mut slowest) = (0, 0, Duration::ZERO);
    for k in 1..=150u32 {
        let t0 = Instant::now();
        match dev.snapshot() {
            Ok(_) => ok += 1,
            Err(_) => failed += 1,
        }
        slowest = slowest.max(t0.elapsed());
        if let Some(wait) = (Duration::from_millis(100) * k).checked_sub(start.elapsed()) {
            sleep(wait);
        }
    }
    println!(
        "samples ok {ok}, failed {failed}, requests retried {}, slowest sample {} ms",
        dev.retries(),
        slowest.as_millis()
    );
    Ok(())
}
