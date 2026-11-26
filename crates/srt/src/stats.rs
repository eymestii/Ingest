use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Stats {
    pub messages: AtomicU64,
    pub bytes: AtomicU64,
    pub ts_bytes: AtomicU64,
}

impl Stats {
    #[inline]
    pub fn inc(&self, msg: usize, ts: usize) {
        self.messages.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(msg as u64, Ordering::Relaxed);
        self.ts_bytes.fetch_add(ts as u64, Ordering::Relaxed);
    }
}

/// Hilo de observación: nunca hace logging en el hot path.
pub fn spawn_reporter(stats: Arc<Stats>) {
    std::thread::Builder::new()
        .name("stats".into())
        .spawn(move || {
            let start = Instant::now();
            let mut last = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = Instant::now();
                let dt = now.duration_since(last).as_secs_f64();
                last = now;

                let bytes = stats.bytes.swap(0, Ordering::Relaxed);
                let ts = stats.ts_bytes.swap(0, Ordering::Relaxed);
                let msgs = stats.messages.swap(0, Ordering::Relaxed);

                eprintln!(
                    "t={:>5.0}s  {:>7.2} Mb/s  TS {:>7.2} Mb/s  msgs/s {:>6.0}",
                    now.duration_since(start).as_secs_f64(),
                    bytes as f64 * 8.0 / dt / 1e6,
                    ts as f64 * 8.0 / dt / 1e6,
                    msgs as f64 / dt,
                );
            }
        })
        .expect("no se pudo lanzar el hilo de stats");
}
