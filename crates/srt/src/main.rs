use ingest_srt::config::Config;
use ingest_srt::hls::{self, Key, Publisher};
use ingest_srt::pool::Scratch;
use ingest_srt::sink::{FileSink, HlsSink, Meta, NullSink, Sink};
use ingest_srt::listener::Listener;
use ingest_srt::stats::{spawn_reporter, Stats};
use ingest_srt::streamid;
use std::sync::Arc;
use std::thread;

fn main() -> std::io::Result<()> {
    let cfg = Config::from_env();
    let stats = Arc::new(Stats::default());
    spawn_reporter(stats.clone());

    // Servidor HLS/LL-HLS opcional, compartido por todas las conexiones.
    let publisher = if cfg.hls_enabled {
        let p = Arc::new(Publisher::new(
            cfg.hls_segments,
            cfg.hls_segment_ms,
            cfg.hls_part_ms,
        ));
        hls::serve(p.clone(), &cfg.hls_bind)?;
        eprintln!("HLS listening on http://{}", cfg.hls_bind);
        Some(p)
    } else {
        None
    };

    let listener = Listener::bind(&cfg.listen, cfg.latency_ms, cfg.passphrase.as_deref())?;
    eprintln!(
        "SRT listener en srt://{} (latencia {} ms)",
        cfg.listen, cfg.latency_ms
    );

    for id in 0u64.. {
        let conn = match listener.accept() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("accept: {e}");
                continue;
            }
        };

        let sid = streamid::parse(&conn.stream_id);
        eprintln!(
            "conexión #{id} streamid={:?} -> {:?}",
            conn.stream_id, sid
        );

        let cfg = cfg.clone();
        let stats = stats.clone();
        let publisher = publisher.clone();
        let file = format!("{}.{}", cfg.file, id);

        thread::Builder::new()
            .name(format!("ingest-{id}"))
            .spawn(move || {
                if let Some(cpu) = cfg.cpu {
                    let _ = ingest_srt::affinity::pin(cpu);
                }

                let mut sinks: Vec<Box<dyn Sink>> = Vec::new();

                match cfg.sink.as_str() {
                    "file" => match FileSink::open(&file) {
                        Ok(s) => sinks.push(Box::new(s)),
                        Err(e) => {
                            eprintln!("no se pudo abrir {}: {e}", file);
                            return;
                        }
                    },
                    _ => sinks.push(Box::new(NullSink)),
                }

                if let (Some(p), Some(sid)) = (publisher, sid) {
                    sinks.push(Box::new(HlsSink::new(p, Key::from_stream_id(&sid))));
                }

                eprintln!(
                    "worker #{id} sinks={:?}",
                    sinks.iter().map(|s| s.name()).collect::<Vec<_>>()
                );

                let mut scratch = Scratch::new(cfg.buf_size);
                let mut meta = Meta {
                    stream_id: conn.stream_id.clone(),
                    seq: 0,
                };

                loop {
                    let n = match conn.recv(scratch.as_mut_slice()) {
                        Ok(0) => continue,
                        Ok(n) => n,
                        Err(e) => {
                            eprintln!("recv: {e}");
                            break;
                        }
                    };

                    let payload = &scratch.as_mut_slice()[..n];
                    stats.inc(n, payload.len());
                    meta.seq += 1;

                    for sink in sinks.iter_mut() {
                        let name = sink.name();
                        if let Err(e) = sink.on_ts(payload, &meta) {
                            eprintln!("sink {name}: {e}");
                            break;
                        }
                    }
                }

                eprintln!("worker #{id} desconectado");
            })?;
    }

    Ok(())
}
