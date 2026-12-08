//! Watching the process's memory use, so a runaway cache or export stops loading before the
//! machine runs out of memory.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Loading stops above this share of the machine's memory…
pub const STOP_FRACTION: f64 = 0.60;
/// …and may resume once it has fallen below this share.
pub const RESUME_FRACTION: f64 = 0.50;
/// Used when the machine's memory can't be read.
const FALLBACK_TOTAL: u64 = 8 << 30;

/// Resident bytes from the contents of Linux's `/proc/self/statm` (second field, in pages).
pub fn parse_statm(text: &str, page_size: u64) -> Option<u64> {
    Some(text.split_whitespace().nth(1)?.parse::<u64>().ok()? * page_size)
}

/// Total bytes from the contents of Linux's `/proc/meminfo`.
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024)
}

/// Resident memory of this process right now.
fn read_rss() -> Option<u64> {
    if cfg!(target_os = "linux") {
        return parse_statm(&std::fs::read_to_string("/proc/self/statm").ok()?, 4096);
    }
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().ok()? * 1024)
}

/// Memory of the whole machine.
fn read_total() -> Option<u64> {
    if cfg!(target_os = "linux") {
        return parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?);
    }
    let out = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Decides when memory use is too high, with a gap between stopping and resuming so it doesn't flicker.
#[derive(Clone, Debug)]
pub struct Guard {
    pub total: u64,
    pub stop_at: u64,
    pub resume_at: u64,
    pub tripped: bool,
}

impl Guard {
    pub fn new(total: u64) -> Self {
        Self { total, stop_at: (total as f64 * STOP_FRACTION) as u64, resume_at: (total as f64 * RESUME_FRACTION) as u64, tripped: false }
    }

    /// Feed the current use; returns whether loading should be held back.
    pub fn check(&mut self, rss: u64) -> bool {
        if rss > self.stop_at {
            self.tripped = true;
        } else if rss < self.resume_at {
            self.tripped = false;
        }
        self.tripped
    }
}

/// Reads the process's memory in a background thread (it asks the OS, which takes a few milliseconds).
pub struct Monitor {
    rss: Arc<AtomicU64>,
    pub guard: Guard,
}

impl Monitor {
    pub fn start() -> Self {
        let rss = Arc::new(AtomicU64::new(0));
        let shared = rss.clone();
        std::thread::spawn(move || {
            loop {
                if let Some(b) = read_rss() {
                    shared.store(b, Ordering::Relaxed);
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        Self { rss, guard: Guard::new(read_total().unwrap_or(FALLBACK_TOTAL)) }
    }

    /// Last measured resident memory in bytes (0 until the first reading).
    pub fn rss(&self) -> u64 {
        self.rss.load(Ordering::Relaxed)
    }

    /// Update the guard from the latest reading; true while loading should be held back.
    pub fn pressure(&mut self) -> bool {
        let r = self.rss();
        self.guard.check(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_trips_high_and_releases_low() {
        let mut g = Guard::new(100);
        assert_eq!((g.stop_at, g.resume_at), (60, 50));
        assert!(!g.check(40));
        assert!(!g.check(60), "at the limit is still fine");
        assert!(g.check(61));
        assert!(g.check(55), "stays tripped between the two limits");
        assert!(!g.check(49));
        assert!(!g.check(55), "and stays released until the upper limit is passed again");
    }

    #[test]
    fn linux_memory_files_are_read() {
        assert_eq!(parse_statm("12345 2000 300 4 0 900 0", 4096), Some(2000 * 4096));
        assert_eq!(parse_statm("garbage", 4096), None);
        assert_eq!(parse_meminfo("MemFree: 5 kB\nMemTotal:       16384 kB\nBuffers: 1 kB"), Some(16384 * 1024));
        assert_eq!(parse_meminfo("nothing"), None);
    }

    #[test]
    fn the_real_process_reports_some_memory() {
        // Works wherever `ps` / procfs exist; skip quietly where neither does.
        if let Some(b) = read_rss() {
            assert!(b > 1 << 20, "a running test process uses more than 1 MB: {b}");
        }
        if let Some(t) = read_total() {
            assert!(t > 256 << 20);
        }
    }
}
