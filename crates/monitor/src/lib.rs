//! Runs a poll on a schedule and keeps the last result.

use arrone_core::Check;
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub checks: Vec<Check>,
    /// `None` until the first poll has finished.
    pub age_secs: Option<u64>,
}

pub struct Monitor {
    poll: Box<dyn Fn() -> Vec<Check> + Send + Sync>,
    /// Held during a poll, so an older result never replaces a newer one.
    polling: Mutex<()>,
    latest: Mutex<(Vec<Check>, Option<Instant>)>,
}

impl Monitor {
    pub fn new(poll: impl Fn() -> Vec<Check> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            poll: Box::new(poll),
            polling: Mutex::new(()),
            latest: Mutex::default(),
        })
    }

    /// Polls now, then every `every`, until the process ends.
    pub fn start(self: &Arc<Self>, every: Duration) {
        let monitor = Arc::clone(self);
        std::thread::spawn(move || loop {
            monitor.refresh();
            std::thread::sleep(every);
        });
    }

    /// Blocks until the poll is done. Logs only what changed, so polling does not fill the logs.
    pub fn refresh(&self) {
        let _polling = self.polling.lock().expect("monitor poll panicked");
        let checks = (self.poll)();
        let mut latest = self.latest.lock().expect("monitor lock");
        for c in checks.iter().filter(|c| !latest.0.contains(c)) {
            tracing::info!(id = c.id, level = ?c.level, code = c.code, "{}", c.detail);
        }
        *latest = (checks, Some(Instant::now()));
    }

    /// Never waits for a poll.
    pub fn snapshot(&self) -> Snapshot {
        let latest = self.latest.lock().expect("monitor lock");
        Snapshot {
            checks: latest.0.clone(),
            age_secs: latest.1.map(|at| at.elapsed().as_secs()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn caches_the_last_poll_and_polls_on_schedule() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let monitor = Monitor::new(move || {
            let n = seen.fetch_add(1, Ordering::SeqCst);
            vec![Check::ok("test", n.to_string())]
        });
        assert!(monitor.snapshot().age_secs.is_none());
        monitor.refresh();
        let first = monitor.snapshot();
        assert_eq!(first.checks[0].detail, "0");
        assert_eq!(first.age_secs, Some(0));
        monitor.start(Duration::from_millis(1));
        let deadline = Instant::now() + Duration::from_secs(5);
        while count.load(Ordering::SeqCst) < 3 {
            assert!(Instant::now() < deadline, "no scheduled poll");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
