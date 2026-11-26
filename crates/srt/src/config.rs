use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: String,
    pub latency_ms: u32,
    pub passphrase: Option<String>,
    pub sink: String,
    pub file: String,
    pub buf_size: usize,
    pub cpu: Option<usize>,

    pub hls_enabled: bool,
    pub hls_bind: String,
    pub hls_segments: usize,
    pub hls_segment_ms: u64,
    pub hls_part_ms: u64,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            listen: env_str("INGEST_LISTEN", "0.0.0.0:9000"),
            latency_ms: env_num("INGEST_LATENCY_MS", 200),
            passphrase: env::var("INGEST_PASSPHRASE")
                .ok()
                .filter(|s| !s.is_empty()),
            sink: env_str("INGEST_SINK", "null"),
            file: env_str("INGEST_FILE", "/tmp/ingest.ts"),
            buf_size: env_num("INGEST_BUF_SIZE", 1 << 20),
            cpu: env::var("INGEST_CPU").ok().and_then(|s| s.parse().ok()),

            hls_enabled: env_bool("INGEST_HLS", false),
            hls_bind: env_str("INGEST_HLS_BIND", "0.0.0.0:3333"),
            hls_segments: env_num("INGEST_HLS_SEGMENTS", 5),
            hls_segment_ms: env_num("INGEST_HLS_SEGMENT_MS", 2000),
            hls_part_ms: env_num("INGEST_HLS_PART_MS", 500),
        }
    }
}

fn env_str(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_num<T: std::str::FromStr>(key: &str, default: T) -> T {
    env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn env_bool(key: &str, default: bool) -> bool {
    match env::var(key) {
        Ok(s) => matches!(s.to_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}
