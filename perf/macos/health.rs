// Local macOS release checks. Build with rustc --edition 2021 --test for unit tests.
use std::{env, fs, process::ExitCode, thread, time::Duration};

// The first sample is a cold start. Extra cold starts come from fresh processes.
fn latency(data: &str, extra: &str) -> Result<bool, String> {
    let mut samples = parse(data)?;
    if samples.len() < 31 {
        return Err("need one cold and at least 30 warm measurements".into());
    }
    let mut cold = parse(extra)?;
    cold.push(samples.remove(0));
    cold.sort_by(f64::total_cmp);
    samples.sort_by(f64::total_cmp);
    let (start, n) = (median(&cold), samples.len());
    let p95 = samples[(95 * n).div_ceil(100) - 1];
    println!(
        "Cold n={}, median {start:.2} ms, slowest {:.2} ms",
        cold.len(),
        cold[cold.len() - 1]
    );
    println!(
        "Warm n={n}, median {:.2} ms, p95 {p95:.2} ms, max {:.2} ms",
        median(&samples),
        samples[n - 1]
    );
    Ok(start < 100. && p95 < 100.)
}
fn median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    (sorted[(n - 1) / 2] + sorted[n / 2]) / 2.
}
fn parse(data: &str) -> Result<Vec<f64>, String> {
    let samples = data
        .split_whitespace()
        .map(|s| {
            s.parse::<f64>()
                .map_err(|_| "invalid milliseconds".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if samples.iter().any(|x| !x.is_finite() || *x <= 0.) {
        return Err("need positive finite measurements in ms".into());
    }
    Ok(samples)
}

// Darwin sys/resource.h, RUSAGE_INFO_V0
#[repr(C)]
#[derive(Default)]
struct Usage {
    uuid: [u8; 16],
    user: u64,
    system: u64,
    idle_wakes: u64,
    interrupts: u64,
    faults: u64,
    wired: u64,
    resident: u64,
    footprint: u64,
    start: u64,
    exit: u64,
}
#[link(name = "proc")]
extern "C" {
    // rusage CPU counters and elapsed time must both use Mach ticks.
    fn mach_absolute_time() -> u64;
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut Usage) -> i32;
}
fn usage(pid: i32) -> Result<Usage, String> {
    let mut u = Usage::default();
    // The kernel writes the fixed-size v0 record into our caller-owned buffer.
    if unsafe { proc_pid_rusage(pid, 0, &mut u) } != 0 || u.footprint == 0 {
        return Err("cannot measure live process".into());
    }
    Ok(u)
}
fn limits(bytes: u64, cpu: f64) -> bool {
    bytes < 30_000_000 && (0.0..0.5).contains(&cpu)
}
fn idle(pid: i32) -> Result<bool, String> {
    if pid <= 0 {
        return Err("expected positive PID".into());
    }
    let start = unsafe { mach_absolute_time() };
    let first = usage(pid)?;
    let mut peak = first.footprint;
    let initial_cpu = first.user + first.system;
    let mut last = first;
    for _ in 0..60 {
        thread::sleep(Duration::from_secs(1));
        let next = usage(pid)?;
        if next.start != last.start {
            return Err("process changed".into());
        }
        peak = peak.max(next.footprint);
        last = next;
    }
    let cpu = (last.user + last.system - initial_cpu) as f64
        / (unsafe { mach_absolute_time() } - start) as f64
        * 100.;
    println!(
        "Sampled peak {:.3} MB, mean CPU {cpu:.3}% of one core",
        peak as f64 / 1e6
    );
    Ok(limits(peak, cpu))
}
fn run() -> Result<bool, String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [mode, path, cold] if mode == "latency" => {
            let read = |path| fs::read_to_string(path).map_err(|e| e.to_string());
            latency(&read(path)?, &read(cold)?)
        }
        [mode, pid] if mode == "idle" => idle(pid.parse().map_err(|_| "invalid PID")?),
        _ => Err("use idle PID or latency FILE COLD_FILE".into()),
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(true) => {
            println!("PASS for selected check");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("FAIL for selected check");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("UNMEASURED: {e}");
            ExitCode::from(2)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_darwin_rusage_info_v0() {
        assert_eq!(std::mem::size_of::<Usage>(), 96);
        assert_eq!(std::mem::offset_of!(Usage, footprint), 72);
        assert_eq!(std::mem::offset_of!(Usage, start), 80);
    }
    #[test]
    fn read_self() {
        assert!(usage(std::process::id() as i32).unwrap().footprint > 0)
    }
    #[test]
    fn strict_limits() {
        assert!(limits(29_999_999, 0.49));
        assert!(!limits(30_000_000, 0.));
        assert!(!limits(1, 0.5))
    }
    #[test]
    fn invalid_samples() {
        for x in ["", "0", "NaN", "-1", "oops"] {
            assert!(latency(&format!("{x} {}", "5 ".repeat(30)), "").is_err())
        }
    }
    #[test]
    fn cold_limit() {
        let data = format!("100 {}", "5 ".repeat(30));
        assert!(!latency(&data, "").unwrap());
        // One slow start passes. A slow median does not.
        assert!(latency(&data, "60 60 60 60").unwrap());
        assert!(!latency(&data, "60 60 120 120").unwrap());
        assert!(latency(&data, "60 oops").is_err())
    }
    #[test]
    fn percentile() {
        let data = format!("{}100 ", "5 ".repeat(30));
        assert!(latency(&data, "").unwrap());
        assert!(!latency(&(data + "101"), "").unwrap())
    }
}
