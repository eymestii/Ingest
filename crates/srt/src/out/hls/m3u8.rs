use crate::stream::state::{Part, StreamState, PARTS_LISTED};
use std::fmt::Write as _;

pub(crate) fn render(st: &StreamState) -> String {
    let target = st.target_secs();
    let part_target_ms = st.part_target_ms();
    let part_target = part_target_ms as f64 / 1000.0;
    let part_hold_back = (part_target_ms * 3) as f64 / 1000.0;

    let mut s = String::with_capacity(1024);
    let _ = writeln!(s, "#EXTM3U");
    let _ = writeln!(s, "#EXT-X-VERSION:9");
    let _ = writeln!(s, "#EXT-X-TARGETDURATION:{target}");
    let _ = writeln!(s, "#EXT-X-PART-INF:PART-TARGET={part_target:.3}");
    let _ = writeln!(
        s,
        "#EXT-X-SERVER-CONTROL:CAN-BLOCK-RELOAD=YES,PART-HOLD-BACK={part_hold_back:.3},HOLD-BACK={}",
        target * 3
    );
    let _ = writeln!(s, "#EXT-X-MEDIA-SEQUENCE:{}", st.first_msn);

    let listed_from = st.next_msn.saturating_sub(PARTS_LISTED);
    for seg in &st.segments {
        if seg.index >= listed_from {
            for p in &seg.parts {
                push_part(&mut s, seg.index, p);
            }
        }
        let _ = writeln!(s, "#EXTINF:{:.3},", seg.duration);
        let _ = writeln!(s, "seg{}.ts", seg.index);
    }

    let (hint_seg, hint_part) = match &st.cur {
        Some(cur) => {
            for p in &cur.parts {
                push_part(&mut s, cur.index, p);
            }
            (cur.index, cur.part_index)
        }
        None => (st.next_msn, 0),
    };
    let _ = writeln!(
        s,
        "#EXT-X-PRELOAD-HINT:TYPE=PART,URI=\"part{}.{}.ts\"",
        hint_seg, hint_part
    );

    s
}

fn push_part(s: &mut String, seg: u64, p: &Part) {
    if p.independent {
        let _ = writeln!(
            s,
            "#EXT-X-PART:DURATION={:.3},INDEPENDENT=YES,URI=\"part{}.{}.ts\"",
            p.duration, seg, p.index
        );
    } else {
        let _ = writeln!(
            s,
            "#EXT-X-PART:DURATION={:.3},URI=\"part{}.{}.ts\"",
            p.duration, seg, p.index
        );
    }
}
