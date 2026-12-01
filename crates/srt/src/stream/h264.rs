use super::ts::{ts_payload, TS};

fn slice_kind(payload: &[u8]) -> Option<bool> {
    let mut i = 0;
    while i + 4 <= payload.len() {
        if payload[i] == 0 && payload[i + 1] == 0 && payload[i + 2] == 1 {
            match payload[i + 3] & 0x1f {
                5 => return Some(true),
                1 => return Some(false),
                _ => {}
            }
            i += 4;
        } else if i + 5 <= payload.len()
            && payload[i] == 0
            && payload[i + 1] == 0
            && payload[i + 2] == 0
            && payload[i + 3] == 1
        {
            match payload[i + 4] & 0x1f {
                5 => return Some(true),
                1 => return Some(false),
                _ => {}
            }
            i += 5;
        } else {
            i += 1;
        }
    }
    None
}

pub fn frame_is_idr(packets: &[u8], start: usize, vpid: u16, buf: &mut Vec<u8>) -> Option<bool> {
    buf.clear();
    for k in start..packets.len() / TS {
        let pkt = &packets[k * TS..(k + 1) * TS];
        if pkt[0] != 0x47 {
            continue;
        }
        let pid = (((pkt[1] & 0x1f) as u16) << 8) | pkt[2] as u16;
        if pid != vpid {
            continue;
        }
        if k != start && pkt[1] & 0x40 != 0 {
            return Some(false);
        }
        buf.extend_from_slice(ts_payload(pkt));
        if let Some(kind) = slice_kind(buf) {
            return Some(kind);
        }
        if buf.len() > 8192 {
            return Some(false);
        }
    }
    None
}
