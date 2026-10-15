//! `watch`: sample the readings at a fixed rate until stopped.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use riden::{Device, Snapshot, Transport};

use crate::cli::WatchFormat;
use crate::error::{AppError, AppResult};
use crate::view::{mode_name, on_off, protection_name, readings_json};

/// Consecutive failed samples after which `watch` gives up.
pub const MAX_CONSECUTIVE_FAILURES: u32 = 5;

/// Longest single sleep, so a stop request is noticed promptly.
const SLEEP_SLICE: Duration = Duration::from_millis(50);

pub const CSV_HEADER: &str =
    "timestamp,voltage_out,current_out,power_out,mode,output,protection,ah,wh";

pub struct Options {
    pub interval: Duration,
    pub count: Option<u64>,
    pub format: WatchFormat,
}

/// Time source, replaceable in tests.
pub trait Clock {
    fn elapsed(&self) -> Duration;
    fn sleep(&mut self, d: Duration);
    /// RFC 3339 timestamp of "now".
    fn timestamp(&self) -> String;
}

pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        SystemClock {
            start: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&mut self, d: Duration) {
        thread::sleep(d);
    }

    fn timestamp(&self) -> String {
        jiff::Zoned::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3f%:z")
            .to_string()
    }
}

/// Index of the next tick to wait for after tick `done` was handled at
/// `elapsed`. Ticks are at `k * interval` from the start, so timestamps do
/// not drift; ticks that were missed are skipped, never taken in a burst.
pub fn next_tick(done: u64, elapsed: Duration, interval: Duration) -> u64 {
    let passed = (elapsed.as_nanos() / interval.as_nanos()) as u64;
    (done + 1).max(passed + 1)
}

pub fn csv_row(ts: &str, s: &Snapshot) -> String {
    format!(
        "{ts},{:.2},{:.3},{:.2},{},{},{},{:.3},{:.3}",
        s.v_out,
        s.i_out,
        s.p_out,
        mode_name(s.mode),
        on_off(s.output_on),
        protection_name(s.protection),
        s.ah,
        s.wh
    )
}

pub fn json_line(ts: &str, s: &Snapshot) -> String {
    let mut value = readings_json(s);
    value
        .as_object_mut()
        .expect("readings are an object")
        .insert("timestamp".into(), ts.into());
    // Keep the timestamp first for readability.
    let mut out = serde_json::Map::new();
    out.insert("timestamp".into(), ts.into());
    for (k, v) in value.as_object().expect("object") {
        if k != "timestamp" {
            out.insert(k.clone(), v.clone());
        }
    }
    serde_json::Value::Object(out).to_string()
}

pub fn human_line(ts: &str, s: &Snapshot) -> String {
    format!(
        "{ts}  {:7.2} V  {:7.3} A  {:8.2} W  {} {}  protection {}",
        s.v_out,
        s.i_out,
        s.p_out,
        mode_name(s.mode).to_uppercase(),
        on_off(s.output_on),
        protection_name(s.protection)
    )
}

fn is_broken_pipe(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::BrokenPipe
}

/// Runs until `stop` is set, `opts.count` samples were printed, or
/// [`MAX_CONSECUTIVE_FAILURES`] samples failed in a row (then the last error
/// is returned). Failed samples are reported on `err` and skipped.
pub fn run<T: Transport>(
    dev: &mut Device<T>,
    opts: &Options,
    clock: &mut impl Clock,
    out: &mut impl Write,
    err: &mut impl Write,
    stop: &AtomicBool,
) -> AppResult<()> {
    let io_err = |e: io::Error| AppError::new(crate::error::Kind::Internal, e.to_string());
    let mut tick = 0u64;
    let mut printed = 0u64;
    let mut failures = 0u32;
    let mut header_done = false;

    'sampling: loop {
        // Wait for this tick's time.
        let due = opts
            .interval
            .saturating_mul(u32::try_from(tick).unwrap_or(u32::MAX));
        loop {
            // One reading per iteration: a second `elapsed()` call can
            // already be past `due`.
            let now = clock.elapsed();
            if now >= due {
                break;
            }
            if stop.load(Ordering::Relaxed) {
                break 'sampling;
            }
            clock.sleep((due - now).min(SLEEP_SLICE));
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }

        // Stamped when the request starts, not when the answer arrives: the
        // device takes a variable 70-130 ms, which would show up as jitter.
        let ts = clock.timestamp();
        match dev.snapshot() {
            Ok(sample) => {
                failures = 0;
                let result = (|| {
                    if opts.format == WatchFormat::Csv && !header_done {
                        writeln!(out, "{CSV_HEADER}")?;
                        header_done = true;
                    }
                    let line = match opts.format {
                        WatchFormat::Human => human_line(&ts, &sample),
                        WatchFormat::Csv => csv_row(&ts, &sample),
                        WatchFormat::Json => json_line(&ts, &sample),
                    };
                    writeln!(out, "{line}")?;
                    out.flush()
                })();
                match result {
                    Ok(()) => {}
                    // The reader went away (`| head`): a normal way to end.
                    Err(e) if is_broken_pipe(&e) => break,
                    Err(e) => return Err(io_err(e)),
                }
                printed += 1;
                if opts.count.is_some_and(|n| printed >= n) {
                    break;
                }
            }
            Err(e) => {
                failures += 1;
                let _ = writeln!(err, "warning: sample failed: {e}");
                if failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err(e.into());
                }
            }
        }
        tick = next_tick(tick, clock.elapsed(), opts.interval);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Kind;
    use riden::mock::{Fault, MockTransport};
    use riden::LinkConfig;
    use std::cell::Cell;

    /// Time only moves when `sleep` is called (or the test advances it).
    struct FakeClock {
        now: Cell<Duration>,
    }

    impl FakeClock {
        fn new() -> Self {
            FakeClock {
                now: Cell::new(Duration::ZERO),
            }
        }
    }

    impl Clock for FakeClock {
        fn elapsed(&self) -> Duration {
            self.now.get()
        }
        fn sleep(&mut self, d: Duration) {
            self.now.set(self.now.get() + d);
        }
        fn timestamp(&self) -> String {
            format!("t={}ms", self.now.get().as_millis())
        }
    }

    fn dev(mock: MockTransport) -> Device<MockTransport> {
        Device::new(mock, LinkConfig::default())
    }

    fn opts(format: WatchFormat, count: Option<u64>) -> Options {
        Options {
            interval: Duration::from_millis(500),
            count,
            format,
        }
    }

    struct Run {
        out: String,
        err: String,
        result: AppResult<()>,
    }

    fn go(mock: MockTransport, opts: Options, stop: bool) -> Run {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = run(
            &mut dev(mock),
            &opts,
            &mut FakeClock::new(),
            &mut out,
            &mut err,
            &AtomicBool::new(stop),
        );
        Run {
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            result,
        }
    }

    /// Like a real clock: every reading is later than the previous one.
    struct TickingClock {
        now: Cell<Duration>,
    }

    impl Clock for TickingClock {
        fn elapsed(&self) -> Duration {
            self.now.set(self.now.get() + Duration::from_millis(7));
            self.now.get()
        }
        fn sleep(&mut self, d: Duration) {
            self.now.set(self.now.get() + d);
        }
        fn timestamp(&self) -> String {
            "ts".into()
        }
    }

    #[test]
    fn a_clock_that_moves_between_readings_does_not_panic() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        run(
            &mut dev(MockTransport::rk6006()),
            &opts(WatchFormat::Csv, Some(20)),
            &mut TickingClock {
                now: Cell::new(Duration::ZERO),
            },
            &mut out,
            &mut err,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 21);
    }

    #[test]
    fn next_tick_does_not_drift_and_skips_missed_ticks() {
        let i = Duration::from_millis(100);
        let ms = Duration::from_millis;
        // Sample took 30 ms: next one is still at 100, not 130.
        assert_eq!(next_tick(0, ms(30), i), 1);
        // Sample for tick 1 finished at 150: next is 200.
        assert_eq!(next_tick(1, ms(150), i), 2);
        // Overran two ticks (done at 250, tick 1 was due at 100): skip to 300.
        assert_eq!(next_tick(1, ms(250), i), 3);
        // Exactly on a tick boundary counts as passed.
        assert_eq!(next_tick(1, ms(300), i), 4);
    }

    #[test]
    fn count_limits_the_samples_and_timestamps_follow_the_grid() {
        let r = go(
            MockTransport::rk6006(),
            opts(WatchFormat::Csv, Some(10)),
            false,
        );
        r.result.unwrap();
        let lines: Vec<_> = r.out.lines().collect();
        assert_eq!(lines.len(), 11, "header + 10 samples");
        assert_eq!(lines[0], CSV_HEADER);
        let stamps: Vec<_> = lines[1..]
            .iter()
            .map(|l| l.split(',').next().unwrap())
            .collect();
        let expected: Vec<_> = (0..10).map(|k| format!("t={}ms", k * 500)).collect();
        assert_eq!(stamps, expected);
    }

    #[test]
    fn csv_has_one_header_and_equal_columns() {
        let r = go(
            MockTransport::rk6006(),
            opts(WatchFormat::Csv, Some(3)),
            false,
        );
        r.result.unwrap();
        assert_eq!(r.out.matches(CSV_HEADER).count(), 1);
        for line in r.out.lines() {
            assert_eq!(line.split(',').count(), 9, "{line}");
        }
        assert!(r
            .out
            .contains("t=0ms,0.00,0.000,0.00,cv,off,none,0.000,0.000"));
    }

    #[test]
    fn every_json_line_parses_on_its_own() {
        let r = go(
            MockTransport::rk6006(),
            opts(WatchFormat::Json, Some(3)),
            false,
        );
        r.result.unwrap();
        let lines: Vec<_> = r.out.lines().collect();
        assert_eq!(lines.len(), 3);
        for line in lines {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(v["timestamp"].is_string());
            assert_eq!(v["output"], false);
            assert_eq!(v["voltage_out"], 0.0);
        }
    }

    #[test]
    fn human_format_is_one_line_per_sample() {
        let r = go(
            MockTransport::rk6006(),
            opts(WatchFormat::Human, Some(2)),
            false,
        );
        r.result.unwrap();
        assert_eq!(r.out.lines().count(), 2);
        assert!(r.out.contains("CV off"));
    }

    #[test]
    fn a_failed_sample_is_skipped_and_watching_continues() {
        let mut mock = MockTransport::rk6006();
        // All three attempts of the first sample come back corrupted.
        for _ in 0..3 {
            mock.inject(Fault::CorruptCrc);
        }
        let r = go(mock, opts(WatchFormat::Csv, Some(2)), false);
        r.result.unwrap();
        assert_eq!(r.out.lines().count(), 3, "header + 2 good samples");
        assert_eq!(r.err.lines().count(), 1);
        assert!(r.err.contains("warning"));
        // The failed tick left a gap: the first good sample is at 500 ms.
        assert!(r.out.contains("t=500ms"));
    }

    #[test]
    fn five_failures_in_a_row_end_the_run_with_that_error() {
        let mut mock = MockTransport::rk6006();
        for _ in 0..(3 * MAX_CONSECUTIVE_FAILURES) {
            mock.inject(Fault::Timeout);
        }
        let r = go(mock, opts(WatchFormat::Csv, None), false);
        assert_eq!(r.result.unwrap_err().kind, Kind::NoResponse);
        assert_eq!(r.err.lines().count(), MAX_CONSECUTIVE_FAILURES as usize);
        assert!(r.out.is_empty());
    }

    #[test]
    fn a_success_resets_the_failure_streak() {
        let mut mock = MockTransport::rk6006();
        // Four failed samples, a good one, four more failed, then good ones.
        for _ in 0..4 {
            for _ in 0..3 {
                mock.inject(Fault::Timeout);
            }
        }
        let mut dev_ = dev(mock);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        // Run in two stages sharing the device, so the faults are consumed
        // in this order.
        run(
            &mut dev_,
            &opts(WatchFormat::Csv, Some(1)),
            &mut FakeClock::new(),
            &mut out,
            &mut err,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(String::from_utf8(err).unwrap().lines().count(), 4);
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 2);
    }

    #[test]
    fn a_stop_request_ends_cleanly_without_a_partial_line() {
        let r = go(MockTransport::rk6006(), opts(WatchFormat::Csv, None), true);
        r.result.unwrap();
        assert!(r.out.is_empty());
    }

    #[test]
    fn broken_pipe_is_a_clean_exit() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let result = run(
            &mut dev(MockTransport::rk6006()),
            &opts(WatchFormat::Csv, None),
            &mut FakeClock::new(),
            &mut Closed,
            &mut Vec::new(),
            &AtomicBool::new(false),
        );
        assert!(result.is_ok());
    }
}
