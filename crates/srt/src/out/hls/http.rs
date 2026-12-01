use crate::stream::StreamEntry;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Response, StatusCode};

pub(crate) type Resp = Response<Cursor<Arc<[u8]>>>;

pub(crate) struct Query {
    pub(crate) msn: Option<u64>,
    pub(crate) part: Option<u64>,
}

pub(crate) fn parse_query(q: &str) -> Query {
    let mut out = Query { msn: None, part: None };
    for kv in q.split('&') {
        let Some((k, v)) = kv.split_once('=') else {
            continue;
        };
        match k {
            "_HLS_msn" => out.msn = v.parse().ok(),
            "_HLS_part" => out.part = v.parse().ok(),
            _ => {}
        }
    }
    out
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

pub(crate) fn body(code: u16, ct: &str, data: &'static [u8]) -> Resp {
    response(code, vec![header("Content-Type", ct)], data.into())
}

pub(crate) fn playlist(body: String) -> Resp {
    let data: Arc<[u8]> = body.into_bytes().into();
    response(
        200,
        vec![
            header("Content-Type", "application/vnd.apple.mpegurl"),
            header("Cache-Control", "no-cache"),
        ],
        data,
    )
}

pub(crate) fn media(data: Arc<[u8]>) -> Resp {
    response(
        200,
        vec![
            header("Content-Type", "video/mp2t"),
            header("Cache-Control", "no-cache"),
        ],
        data,
    )
}

fn response(code: u16, headers: Vec<Header>, data: Arc<[u8]>) -> Resp {
    let len = data.len();
    Response::new(StatusCode(code), headers, Cursor::new(data), Some(len), None)
}

pub(crate) fn wait_for(entry: &StreamEntry, msn: u64, part: Option<u64>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut st = entry.state.lock().unwrap();
    while !st.available(msn, part) {
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let (guard, _) = entry.wake.wait_timeout(st, deadline - now).unwrap();
        st = guard;
    }
}
