pub const TS: usize = 188;
pub const PTS_HZ: f64 = 90_000.0;
pub const PTS_MASK: u64 = (1 << 33) - 1;
pub const PTS_MAX_DELTA: u64 = 900_000;

#[inline]
pub fn sync_offset(buf: &[u8]) -> Option<usize> {
    buf.iter().position(|&b| b == 0x47)
}

pub fn ts_payload(pkt: &[u8]) -> &[u8] {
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

pub fn parse_pat(payload: &[u8]) -> Option<u16> {
    let body = if payload.first() == Some(&0) { &payload[1..] } else { payload };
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

pub fn parse_pmt_video(payload: &[u8]) -> Option<u16> {
    let body = if payload.first() == Some(&0) { &payload[1..] } else { payload };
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

pub fn pes_pts(payload: &[u8]) -> Option<u64> {
    if payload.len() < 14 || payload[0] != 0 || payload[1] != 0 || payload[2] != 1 {
        return None;
    }
    if payload[6] & 0xc0 != 0x80 || payload[7] & 0x80 == 0 {
        return None;
    }
    let b = &payload[9..14];
    Some(
        (((b[0] >> 1) as u64) & 0x07) << 30
            | (b[1] as u64) << 22
            | ((b[2] >> 1) as u64) << 15
            | (b[3] as u64) << 7
            | (b[4] >> 1) as u64,
    )
}
