use std::fs::File;
use std::io::{self, BufWriter, Write};
use crate::hls::{Key, Publisher};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Meta {
    pub stream_id: String,
    pub seq: u64,
}

/// Punto de enganche con la siguiente etapa (ring / relay / HLS).
pub trait Sink: Send {
    fn on_ts(&mut self, data: &[u8], meta: &Meta) -> io::Result<()>;
    fn name(&self) -> &'static str;
}

/// Descarta el payload: benchmark puro de la ingesta.
pub struct NullSink;

impl Sink for NullSink {
    #[inline]
    fn on_ts(&mut self, _data: &[u8], _meta: &Meta) -> io::Result<()> {
        Ok(())
    }
    fn name(&self) -> &'static str {
        "null"
    }
}

/// Escribe MPEG-TS a disco para validar con ffprobe.
pub struct FileSink {
    w: BufWriter<File>,
}

impl FileSink {
    pub fn open(path: &str) -> io::Result<Self> {
        Ok(Self {
            w: BufWriter::with_capacity(1 << 20, File::create(path)?),
        })
    }
}

impl Sink for FileSink {
    fn on_ts(&mut self, data: &[u8], _meta: &Meta) -> io::Result<()> {
        self.w.write_all(data)
    }
    fn name(&self) -> &'static str {
        "file"
    }
}

/// Publica el TS en el servidor HLS/LL-HLS compartido.
pub struct HlsSink {
    publisher: Arc<Publisher>,
    key: Key,
}

impl HlsSink {
    pub fn new(publisher: Arc<Publisher>, key: Key) -> Self {
        Self { publisher, key }
    }
}

impl Sink for HlsSink {
    fn on_ts(&mut self, data: &[u8], _meta: &Meta) -> io::Result<()> {
        self.publisher.push(&self.key, data);
        Ok(())
    }

    fn name(&self) -> &'static str {
        "hls"
    }
}
