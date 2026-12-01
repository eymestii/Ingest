use super::h264::frame_is_idr;
use super::ts::{
    parse_pat, parse_pmt_video, pes_pts, sync_offset, ts_payload, PTS_HZ, PTS_MASK, PTS_MAX_DELTA,
    TS,
};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const PARTS_LISTED: u64 = 3;
const PARTS_KEPT: u64 = PARTS_LISTED + 1;

struct PatPmt {
    pat: Vec<u8>,
    pmt: Vec<u8>,
    pmt_pid: Option<u16>,
    video_pid: Option<u16>,
    pat_cc: u8,
    pmt_cc: u8,
}

impl PatPmt {
    fn stamp(table: &[u8], cc: &mut u8, out: &mut Vec<u8>) {
        for p in table.chunks_exact(TS) {
            let start = out.len();
            out.extend_from_slice(p);
            out[start + 3] = (p[3] & 0xf0) | (*cc & 0x0f);
            *cc = (*cc + 1) & 0x0f;
        }
    }

    fn header(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pat.len() + self.pmt.len());
        Self::stamp(&self.pat, &mut self.pat_cc, &mut out);
        Self::stamp(&self.pmt, &mut self.pmt_cc, &mut out);
        out
    }
}

pub(crate) struct Part {
    pub(crate) index: u64,
    pub(crate) duration: f64,
    pub(crate) independent: bool,
    pub(crate) data: Arc<[u8]>,
}

pub(crate) struct Segment {
    pub(crate) index: u64,
    pub(crate) duration: f64,
    pub(crate) data: Arc<[u8]>,
    pub(crate) parts: Vec<Part>,
}

pub(crate) struct Current {
    pub(crate) index: u64,
    pub(crate) data: Vec<u8>,
    pub(crate) parts: Vec<Part>,
    started: Instant,
    last_cut: Instant,
    pub(crate) part_index: u64,
    part_pts: u64,
    part_idr: Option<bool>,
}

pub(crate) struct StreamState {
    pat_pmt: PatPmt,
    ts_remainder: Vec<u8>,
    idr_buf: Vec<u8>,
    pub(crate) cur: Option<Current>,
    pub(crate) segments: VecDeque<Segment>,
    pub(crate) first_msn: u64,
    pub(crate) next_msn: u64,
    segment_ms: u64,
    part_ms: u64,
    max_segments: usize,
    last_pts: Option<u64>,
}

impl StreamState {
    pub(crate) fn new(segment_ms: u64, part_ms: u64, max_segments: usize) -> Self {
        Self {
            pat_pmt: PatPmt {
                pat: Vec::new(),
                pmt: Vec::new(),
                pmt_pid: None,
                video_pid: None,
                pat_cc: 0,
                pmt_cc: 0,
            },
            ts_remainder: Vec::new(),
            idr_buf: Vec::new(),
            cur: None,
            segments: VecDeque::new(),
            first_msn: 0,
            next_msn: 0,
            segment_ms,
            part_ms,
            max_segments,
            last_pts: None,
        }
    }

    pub(crate) fn target_secs(&self) -> u64 {
        ((self.segment_ms * 3 + 1999) / 2000).max(1)
    }

    pub(crate) fn part_target_ms(&self) -> u64 {
        (self.part_ms * 5 + 3) / 4
    }

    pub(crate) fn wait_timeout(&self) -> Duration {
        Duration::from_millis(self.segment_ms.saturating_mul(3))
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
                part_pts: 0,
                part_idr: None,
            });
        }
    }

    fn cut_part(&mut self, now: Instant) {
        match self.cur.as_ref() {
            Some(c) if !c.data.is_empty() => {}
            _ => return,
        }

        let header = self.pat_pmt.header();
        let Some(cur) = self.cur.as_mut() else {
            return;
        };

        let elapsed = now.duration_since(cur.last_cut).as_secs_f64();
        let duration = if cur.part_pts > 0 {
            cur.part_pts as f64 / PTS_HZ
        } else {
            elapsed.max(0.001)
        };

        let mut data = header;
        data.extend_from_slice(&cur.data);

        let independent = cur.part_idr.take().unwrap_or(false);
        cur.parts.push(Part {
            index: cur.part_index,
            duration,
            independent,
            data: data.into(),
        });
        cur.part_index += 1;
        cur.data.clear();
        cur.part_pts = 0;
        cur.last_cut = now;
    }

    fn cut_segment(&mut self, now: Instant) {
        self.cut_part(now);
        let Some(cur) = self.cur.take() else {
            return;
        };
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
            data: data.into(),
            parts: cur.parts,
        });
        self.next_msn += 1;

        let keep_from = self.next_msn.saturating_sub(PARTS_KEPT);
        for s in self.segments.iter_mut() {
            if s.index < keep_from && !s.parts.is_empty() {
                s.parts = Vec::new();
            }
        }

        while self.segments.len() > self.max_segments {
            self.segments.pop_front();
            self.first_msn += 1;
        }
    }

    pub(crate) fn feed(&mut self, data: &[u8]) {
        let now = Instant::now();
        self.ts_remainder.extend_from_slice(data);

        let skip = match sync_offset(&self.ts_remainder) {
            Some(s) => s,
            None => {
                self.ts_remainder.clear();
                return;
            }
        };
        if skip > 0 {
            self.ts_remainder.drain(..skip);
        }
        if self.ts_remainder.len() < TS {
            return;
        }

        let buf = std::mem::take(&mut self.ts_remainder);
        let usable = (buf.len() / TS) * TS;

        for (idx, pkt) in buf[..usable].chunks_exact(TS).enumerate() {
            if pkt[0] != 0x47 {
                continue;
            }
            let pid = (((pkt[1] & 0x1f) as u16) << 8) | pkt[2] as u16;
            let pusi = pkt[1] & 0x40 != 0;

            if pid == 0 {
                if pusi {
                    if let Some(pmt_pid) = parse_pat(ts_payload(pkt)) {
                        self.pat_pmt.pmt_pid = Some(pmt_pid);
                    }
                    self.pat_pmt.pat.clear();
                    self.pat_pmt.pat.extend_from_slice(pkt);
                } else if !self.pat_pmt.pat.is_empty() && self.pat_pmt.pat.len() < TS * 2 {
                    self.pat_pmt.pat.extend_from_slice(pkt);
                }
                continue;
            }
            if Some(pid) == self.pat_pmt.pmt_pid {
                if pusi {
                    if let Some(vpid) = parse_pmt_video(ts_payload(pkt)) {
                        self.pat_pmt.video_pid = Some(vpid);
                    }
                    self.pat_pmt.pmt.clear();
                    self.pat_pmt.pmt.extend_from_slice(pkt);
                } else if !self.pat_pmt.pmt.is_empty() && self.pat_pmt.pmt.len() < TS * 2 {
                    self.pat_pmt.pmt.extend_from_slice(pkt);
                }
                continue;
            }

            let is_video_start = pusi && Some(pid) == self.pat_pmt.video_pid;
            let mut idr = false;

            if is_video_start {
                let pay = ts_payload(pkt);
                let vpid = self.pat_pmt.video_pid.unwrap_or(0);
                idr = match frame_is_idr(&buf[..usable], idx, vpid, &mut self.idr_buf) {
                    Some(v) => v,
                    None => {
                        self.ts_remainder = buf[idx * TS..].to_vec();
                        break;
                    }
                };

                self.ensure_current(now);
                if let Some(pts) = pes_pts(pay) {
                    if let Some(prev) = self.last_pts {
                        let delta = pts.wrapping_sub(prev) & PTS_MASK;
                        if delta > 0 && delta < PTS_MAX_DELTA {
                            self.cur.as_mut().unwrap().part_pts += delta;
                        }
                    }
                    self.last_pts = Some(pts);
                }

                let (need_seg, force_seg, need_part, has_parts, has_data) = {
                    let c = self.cur.as_ref().unwrap();
                    let elapsed = now.duration_since(c.started).as_millis() as u64;
                    (
                        elapsed >= self.segment_ms,
                        elapsed >= self.segment_ms.saturating_mul(2),
                        now.duration_since(c.last_cut).as_millis() as u64 >= self.part_ms,
                        !c.parts.is_empty(),
                        !c.data.is_empty(),
                    )
                };

                if has_parts && ((idr && need_seg) || force_seg) {
                    self.cut_segment(now);
                    self.ensure_current(now);
                } else if has_data && need_part {
                    self.cut_part(now);
                }
            }

            self.ensure_current(now);
            let cur = self.cur.as_mut().unwrap();
            if is_video_start && cur.part_idr.is_none() {
                cur.part_idr = Some(idr);
            }
            cur.data.extend_from_slice(pkt);
        }

        if self.ts_remainder.is_empty() {
            self.ts_remainder = buf[usable..].to_vec();
        }
    }

    pub(crate) fn segment(&self, n: u64) -> Option<Arc<[u8]>> {
        self.segments
            .iter()
            .find(|s| s.index == n)
            .map(|s| s.data.clone())
    }

    pub(crate) fn part(&self, seg: u64, idx: u64) -> Option<Arc<[u8]>> {
        if let Some(c) = self.cur.as_ref().filter(|c| c.index == seg) {
            return c
                .parts
                .iter()
                .find(|p| p.index == idx)
                .map(|p| p.data.clone());
        }
        self.segments
            .iter()
            .find(|s| s.index == seg)
            .and_then(|s| s.parts.iter().find(|p| p.index == idx))
            .map(|p| p.data.clone())
    }

    pub(crate) fn available(&self, msn: u64, part: Option<u64>) -> bool {
        if msn < self.next_msn {
            return true;
        }
        match (self.cur.as_ref(), part) {
            (Some(c), Some(p)) => c.index == msn && (c.parts.len() as u64) > p,
            _ => false,
        }
    }
}
