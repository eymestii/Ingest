use super::key::Key;
use super::state::StreamState;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub struct StreamEntry {
    connections: AtomicUsize,
    pub(crate) state: Mutex<StreamState>,
    pub(crate) wake: Condvar,
}

impl StreamEntry {
    /// Hot path: no toca el mapa global, solo el mutex de este stream.
    pub fn push(&self, data: &[u8]) {
        self.state.lock().unwrap().feed(data);
        self.wake.notify_all();
    }
}

pub struct Publisher {
    segment_ms: u64,
    part_ms: u64,
    max_segments: usize,
    inner: Mutex<HashMap<Key, Arc<StreamEntry>>>,
}

impl Publisher {
    pub fn new(max_segments: usize, segment_ms: u64, part_ms: u64) -> Self {
        Self {
            segment_ms,
            part_ms,
            max_segments,
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn get_or_create(&self, key: &Key) -> Arc<StreamEntry> {
        let mut inner = self.inner.lock().unwrap();
        inner
            .entry(key.clone())
            .or_insert_with(|| {
                Arc::new(StreamEntry {
                    connections: AtomicUsize::new(0),
                    state: Mutex::new(StreamState::new(
                        self.segment_ms,
                        self.part_ms,
                        self.max_segments,
                    )),
                    wake: Condvar::new(),
                })
            })
            .clone()
    }

    pub fn acquire(&self, key: &Key) -> Arc<StreamEntry> {
        let entry = self.get_or_create(key);
        entry.connections.fetch_add(1, Ordering::Relaxed);
        entry
    }

    pub fn release(&self, key: &Key) {
        let mut removed = None;
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(entry) = inner.get(key).cloned() else {
                return;
            };
            if entry.connections.fetch_sub(1, Ordering::AcqRel) <= 1 {
                inner.remove(key);
                removed = Some(entry);
            }
        }
        if let Some(e) = removed {
            e.wake.notify_all();
        }
    }

    pub fn get(&self, key: &Key) -> Option<Arc<StreamEntry>> {
        self.inner.lock().unwrap().get(key).cloned()
    }
}
