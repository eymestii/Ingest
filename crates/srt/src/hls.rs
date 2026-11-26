use crate::streamid::StreamId;
use std::collections::{HashMap, VecDeque};
use std::io::{self, Cursor};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tiny_http::{Header, Request, Response, Server};

const TS: usize = 188;
type Resp = Response<Cursor<Vec<u8>>>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub app: String,
    pub stream: String,
}

impl Key {
    pub fn from_stream_id(sid: &StreamId) -> Self {
        Self {
            app: sid.app.clone(),
            stream: sid.stream.clone(),
        }
    }
}

struct PatPmt {
    pat: Vec<u8>,
    pmt: Vec<u8>,
    pmt_pid: Option<u16>,
    video_pid: Option<u16>,
}

#[derive(Clone)]
struct Part {
    index: u64,
    duration: f64,
    data: Vec<u8>,
}

#[derive(Clone)]
struct Segment {
    index: u64,
    duration: f64,
    data: Vec<u8>,
}

struct Current {
    index: u64,
    data: Vec<u8>,
    parts: Vec<Part>,
    started: Instant,
    last_cut: Instant,
    part_index: u64,
}

struct StreamState {
    pat_pmt: PatPmt,
    ts_remainder: Vec<u8>,
    cur: Option<Current>,
    segments: VecDeque<Segment>,
    first_msn: u64,
    next_msn: u64,
    segment_ms: u64,
    part_ms: u64,
    max_segments: usize,
    seen_audio: bool,
}

impl StreamState {
    fn new(segment_ms: u64, part_ms: u64, max_segments: usize) -> Self {
        Self {
            pat_pmt: PatPmt {
                pat: Vec::new(),
                pmt: Vec::new(),
                pmt_pid: None,
                video_pid: None,
            },
            ts_remainder: Vec::new(),
            cur: None,
            segments: VecDeque::new(),
            first_msn: 0,
            next_msn: 0,
            segment_ms,
            part_ms,
            max_segments,
            seen_audio: false,
        }
    }

    fn ensure_current(&mut self, now: Instant) {
        if self.cur.is_none() {
            self.cur = Some(Current {
                index: self.next_msn,
                data: Vec::new(),
                parts: Vec::new(),
                started: now,
                last_cut: now,
                part_index: 0,
            });
        }
    }

    fn cut_part(&mut self, now: Instant) {
        let pat = self.pat_pmt.pat.clone();
        let pmt = self.pat_pmt.pmt.clone();

        let Some(cur) = self.cur.as_mut() else { return };
        if cur.parts.is_empty() && cur.data.is_empty() {
            return;
        }
        let elapsed = now.duration_since(cur.last_cut).as_secs_f64();
        if elapsed <= 0.0 {
            return;
        }

        let mut data = Vec::with_capacity(pat.len() + pmt.len() + cur.data.len());
        data.extend_from_slice(&pat);
        data.extend_from_slice(&pmt);
        data.extend_from_slice(&cur.data);

        cur.parts.push(Part {
            index: cur.part_index,
            duration: elapsed,
            data,
        });
        cur.part_index += 1;
        cur.data.clear();
        cur.last_cut = now;
    }

    fn cut_segment(&mut self, now: Instant) {
        self.cut_part(now);
        let Some(cur) = self.cur.take() else { return };
        if cur.parts.is_empty() {
            return;
        }

        let total: f64 = cur.parts.iter().map(|p| p.duration).sum();
        let mut data = Vec::new();
        for p in &cur.parts {
            data.extend_from_slice(&p.data);
        }

        self.segments.push_back(Segment {
            index: cur.index,
            duration: total,
            data,
        });
        self.next_msn += 1;

        while self.segments.len() > self.max_segments {
            self.segments.pop_front();
            self.first_msn += 1;
        }
    }

    fn feed(&mut self, data: &[u8]) {
        let now = Instant::now();
        self.ts_remainder.extend_from_slice(data);

        if self.ts_remainder.len() < TS {
            return;
        }
        let usable = (self.ts_remainder.len() / TS) * TS;
        let packets: Vec<u8> = self.ts_remainder.drain(..usable).collect();

        for pkt in packets.chunks_exact(TS) {
            let pid = (((pkt[1] & 0x1f) as u16) << 8) | pkt[2] as u16;
            let pusi = pkt[1] & 0x40 != 0;

            if pid == 0 && pusi {
                let pay = ts_payload(pkt);
                if let Some(pmt_pid) = parse_pat(pay) {
                    self.pat_pmt.pmt_pid = Some(pmt_pid);
                }
                if self.pat_pmt.pat.len() < TS * 2 {
                    self.pat_pmt.pat.extend_from_slice(pkt);
                }
            } else if Some(pid) == self.pat_pmt.pmt_pid && pusi {
                let pay = ts_payload(pkt);
                if let Some(vpid) = parse_pmt_video(pay) {
                    self.pat_pmt.video_pid = Some(vpid);
                }
                if self.pat_pmt.pmt.len() < TS * 2 {
                    self.pat_pmt.pmt.extend_from_slice(pkt);
                }
            }

            let afc = (pkt[3] >> 4) & 0x3;
            let has_payload = match afc {
                1 => true,
                3 => pkt[4] < 183,
                _ => false,
            };
            let is_video = Some(pid) == self.pat_pmt.video_pid;
            if has_payload && !is_video && pid != 0 && Some(pid) != self.pat_pmt.pmt_pid {
                self.seen_audio = true;
            }
            if is_video && pusi {
                let pay = ts_payload(pkt);
                let idr = is_idr(pay);

                self.ensure_current(now);
                let (need_seg, need_part, has_parts, has_data) = {
                    let c = self.cur.as_ref().unwrap();
                    (
                        now.duration_since(c.started).as_millis() as u64 >= self.segment_ms,
                        now.duration_since(c.last_cut).as_millis() as u64 >= self.part_ms,
                        !c.parts.is_empty(),
                        !c.data.is_empty(),
                    )
                };

                if has_parts && ((idr && self.seen_audio) || need_seg) {
                    self.cut_segment(now);
                    self.ensure_current(now);
                } else if has_data && need_part {
                    self.cut_part(now);
                }
            }

            self.ensure_current(now);
            self.cur.as_mut().unwrap().data.extend_from_slice(pkt);
        }
    }

    fn playlist(&self, msn: Option<u64>, _part: Option<u64>, skip: bool) -> String {
        let mut s = String::new();
        s.push_str("#EXTM3U\n");
        s.push_str("#EXT-X-VERSION:9\n");
        s.push_str("#EXT-X-TARGETDURATION:2\n");
        s.push_str("#EXT-X-PART-INF:PART-TARGET=0.5\n");
        s.push_str(
            "#EXT-X-SERVER-CONTROL:CAN-SKIP-UNTIL=12,PART-HOLD-BACK=1.5,HOLD-BACK=6\n",
        );
        s.push_str(&format!("#EXT-X-MEDIA-SEQUENCE:{}\n", self.first_msn));

        let mut skipped = 0usize;
        if skip {
            if let Some(want) = msn {
                if want > self.first_msn {
                    skipped = (want - self.first_msn) as usize;
                    s.push_str(&format!("#EXT-X-SKIP:SKIPPED-SEGMENTS:{}\n", skipped));
                }
            }
        }

        for seg in self.segments.iter().skip(skipped) {
            s.push_str(&format!("#EXTINF:{:.3},\n", seg.duration));
            s.push_str(&format!("seg{}.ts\n", seg.index));
        }

        if let Some(cur) = &self.cur {
            for p in &cur.parts {
                s.push_str(&format!(
                    "#EXT-X-PART:DURATION={:.3},URI=\"part{}.{}.ts\"\n",
                    p.duration, cur.index, p.index
                ));
            }
            s.push_str(&format!(
                "#EXT-X-PRELOAD-HINT:TYPE=PART,URI=\"part{}.{}.ts\"\n",
                cur.index, cur.part_index
            ));
        }

        s
    }

    fn segment(&self, n: u64) -> Option<Vec<u8>> {
        self.segments
            .iter()
            .find(|s| s.index == n)
            .map(|s| s.data.clone())
    }

    fn part(&self, seg: u64, idx: u64) -> Option<Vec<u8>> {
        self.cur
            .as_ref()
            .filter(|c| c.index == seg)
            .and_then(|c| c.parts.iter().find(|p| p.index == idx))
            .map(|p| p.data.clone())
    }

    fn available(&self, msn: u64, part: Option<u64>) -> bool {
        if msn < self.first_msn {
            return true;
        }
        if self.segments.iter().any(|s| s.index == msn) {
            return true;
        }
        match (self.cur.as_ref(), part) {
            (Some(c), Some(p)) => c.index == msn && c.parts.iter().any(|x| x.index >= p),
            (Some(c), None) => c.index == msn && !c.parts.is_empty(),
            _ => false,
        }
    }
}

fn ts_payload(pkt: &[u8]) -> &[u8] {
    match (pkt[3] >> 4) & 0x3 {
        1 => &pkt[4..],
        3 => {
            let af_len = pkt[4] as usize;
            if 5 + af_len <= pkt.len() {
                &pkt[5 + af_len..]
            } else {
                &[]
            }
        }
        _ => &[],
    }
}

fn parse_pat(payload: &[u8]) -> Option<u16> {
    let body = if payload.first() == Some(&0) {
        &payload[1..]
    } else {
        payload
    };
    if body.len() < 8 || body[0] != 0x00 {
        return None;
    }
    let sec_len = (((body[1] & 0x0f) as usize) << 8) | body[2] as usize;
    let end = (3 + sec_len).min(body.len());
    let mut i = 8;
    while i + 4 <= end {
        let program = ((body[i] as u16) << 8) | body[i + 1] as u16;
        let pid = (((body[i + 2] & 0x1f) as u16) << 8) | body[i + 3] as u16;
        if program != 0 && pid != 0x1fff {
            return Some(pid);
        }
        i += 4;
    }
    None
}

fn parse_pmt_video(payload: &[u8]) -> Option<u16> {
    let body = if payload.first() == Some(&0) {
        &payload[1..]
    } else {
        payload
    };
    if body.len() < 12 || body[0] != 0x02 {
        return None;
    }
    let sec_len = (((body[1] & 0x0f) as usize) << 8) | body[2] as usize;
    let end = (3 + sec_len).min(body.len());
    let mut i = 12;
    while i + 5 <= end {
        let stype = body[i];
        let pid = (((body[i + 1] & 0x1f) as u16) << 8) | body[i + 2] as u16;
        let info_len = (((body[i + 3] & 0x0f) as usize) << 8) | body[i + 4] as usize;
        if matches!(stype, 0x1b | 0x24) {
            return Some(pid);
        }
        i += 5 + info_len;
    }
    None
}

fn is_idr(payload: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 <= payload.len() {
        if payload[i] == 0 && payload[i + 1] == 0 && payload[i + 2] == 1 {
            let nal = payload[i + 3] & 0x1f;
            if matches!(nal, 5 | 19 | 20) {
                return true;
            }
            i += 4;
        } else if i + 5 <= payload.len()
            && payload[i] == 0
            && payload[i + 1] == 0
            && payload[i + 2] == 0
            && payload[i + 3] == 1
        {
            let nal = payload[i + 4] & 0x1f;
            if matches!(nal, 5 | 19 | 20) {
                return true;
            }
            i += 5;
        } else {
            i += 1;
        }
    }
    false
}

pub struct Publisher {
    segment_ms: u64,
    part_ms: u64,
    max_segments: usize,
    inner: Mutex<Inner>,
    wake: Condvar,
}

struct Inner {
    streams: HashMap<Key, StreamState>,
}

impl Publisher {
    pub fn new(max_segments: usize, segment_ms: u64, part_ms: u64) -> Self {
        Self {
            segment_ms,
            part_ms,
            max_segments,
            inner: Mutex::new(Inner {
                streams: HashMap::new(),
            }),
            wake: Condvar::new(),
        }
    }

    pub fn push(&self, key: &Key, data: &[u8]) {
        let mut inner = self.inner.lock().unwrap();
        let st = inner.streams.entry(key.clone()).or_insert_with(|| {
            StreamState::new(self.segment_ms, self.part_ms, self.max_segments)
        });
        st.feed(data);
        drop(inner);
        self.wake.notify_all();
    }

    fn with_state<R>(&self, key: &Key, f: impl FnOnce(&StreamState) -> R) -> Option<R> {
        let inner = self.inner.lock().unwrap();
        inner.streams.get(key).map(f)
    }

    fn wait_for(&self, key: &Key, msn: u64, part: Option<u64>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut inner = self.inner.lock().unwrap();
        loop {
            if let Some(st) = inner.streams.get(key) {
                if st.available(msn, part) {
                    return;
                }
            }
            let (guard, _) = self
                .wake
                .wait_timeout(inner, Duration::from_millis(200))
                .unwrap();
            inner = guard;
            if Instant::now() >= deadline {
                return;
            }
        }
    }
}

pub fn serve(publisher: Arc<Publisher>, bind: &str) -> io::Result<()> {
    let server = Server::http(bind).map_err(|e| io::Error::other(e.to_string()))?;
    std::thread::Builder::new()
        .name("hls-http".into())
        .spawn(move || {
            for request in server.incoming_requests() {
                let response = handle(&request, &publisher);
                let _ = request.respond(response);
            }
        })?;
    Ok(())
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}

fn handle(req: &Request, p: &Publisher) -> Resp{
    let url = req.url();
    let (path, query) = url.split_once('?').unwrap_or((url, ""));

    if path == "/health" {
        return Response::from_data(b"ok\n".to_vec())
            .with_header(header("Content-Type", "text/plain"));
    }

    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if segs.len() < 3 {
        return Response::from_data(b"not found\n".to_vec()).with_status_code(404);
    }

    let key = Key {
        app: segs[0].to_string(),
        stream: segs[1].to_string(),
    };
    let file = segs[2];
    let q = parse_query(query);

    if file == "index.m3u8" || file == "llhls.m3u8" {
        let msn = q.get("_HLS_msn").and_then(|v| v.parse::<u64>().ok());
        let part = q.get("_HLS_part").and_then(|v| v.parse::<u64>().ok());
        let skip = q.get("_HLS_skip").map(|v| v == "YES").unwrap_or(false);

        if let Some(m) = msn {
            p.wait_for(&key, m, part);
        }

        let body = p
            .with_state(&key, |st| st.playlist(msn, part, skip))
            .unwrap_or_else(|| "#EXTM3U\n".to_string());

        return Response::from_data(body.into_bytes())
            .with_header(header("Content-Type", "application/vnd.apple.mpegurl"))
            .with_header(header("Cache-Control", "no-cache"));
    }

    if let Some(n) = file
        .strip_prefix("seg")
        .and_then(|s| s.strip_suffix(".ts"))
        .and_then(|s| s.parse::<u64>().ok())
    {
        if let Some(data) = p.with_state(&key, |st| st.segment(n)).flatten() {
            return Response::from_data(data)
                .with_header(header("Content-Type", "video/mp2t"));
        }
        return Response::from_data(b"not found\n".to_vec()).with_status_code(404);
    }

    if let Some(rest) = file.strip_prefix("part") {
        if let Some(stem) = rest.strip_suffix(".ts") {
            let mut it = stem.split('.');
            if let (Some(a), Some(b)) = (it.next(), it.next()) {
                if let (Ok(seg), Ok(idx)) = (a.parse::<u64>(), b.parse::<u64>()) {
                    if let Some(data) = p.with_state(&key, |st| st.part(seg, idx)).flatten() {
                        return Response::from_data(data)
                            .with_header(header("Content-Type", "video/mp2t"));
                    }
                }
            }
        }
    }

    Response::from_data(b"not found\n".to_vec()).with_status_code(404)
}
