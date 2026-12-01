use ingest_srt::config::Config;
use ingest_srt::hls;
use ingest_srt::{Key, Listener, Publisher};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const BUF_SIZE: usize = 64 * 1024;

fn main() -> std::io::Result<()> {
    let cfg = Config::from_env();

    let publisher = Arc::new(Publisher::new(
        cfg.hls_segments,
        cfg.hls_segment_ms,
        cfg.hls_part_ms,
    ));
    hls::serve(publisher.clone(), &cfg.hls_bind)?;
    eprintln!("HLS http://{}", cfg.hls_bind);
    let listener = Listener::bind(&cfg.listen, cfg.latency_ms, cfg.passphrase.as_deref())?;
    eprintln!("SRT srt://{} ({} ms)", cfg.listen, cfg.latency_ms);
    for id in 0u64.. {
        let conn = match listener.accept() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("accept: {e}");
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let Some(key) = Key::parse(&conn.stream_id) else {
            eprintln!("streamid inválido: {:?}", conn.stream_id);
            continue;
        };
        eprintln!("conexión #{id} -> {}/{}", key.app, key.stream);
        let publisher = publisher.clone();
        thread::Builder::new()
            .name(format!("ingest-{id}"))
            .spawn(move || {
                let entry = publisher.acquire(&key);
                let mut buf = vec![0u8; BUF_SIZE];
                let mut total = 0u64;
                loop {
                    let n = match conn.recv(&mut buf) {
                        Ok(0) => continue,
                        Ok(n) => n,
                        Err(e) => {
                            eprintln!("recv #{id}: {e}");
                            break;
                        }
                    };
                    total += n as u64;
                    entry.push(&buf[..n]);
                }
                publisher.release(&key);
                eprintln!("worker #{id} desconectado ({total} bytes)");
            })?;
    }

    Ok(())
}
