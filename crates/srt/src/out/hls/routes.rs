use super::http::{self, Resp};
use super::m3u8;
use crate::stream::{Key, Publisher};
use tiny_http::Request;

pub(crate) fn handle(req: &Request, p: &Publisher) -> Resp {
    let url = req.url();
    let (path, query) = url.split_once('?').unwrap_or((url, ""));

    if path == "/health" {
        return http::body(200, "text/plain", b"ok\n");
    }

    let mut it = path.trim_start_matches('/').split('/');
    let (Some(app), Some(stream), Some(file)) = (it.next(), it.next(), it.next()) else {
        return http::body(404, "text/plain", b"not found\n");
    };

    let key = Key { app: app.to_string(), stream: stream.to_string() };

    if file == "llhls.m3u8" {
        let q = http::parse_query(query);
        let Some(entry) = p.get(&key) else {
            return http::playlist("#EXTM3U\n".to_string());
        };

        if let Some(msn) = q.msn {
            let timeout = entry.state.lock().unwrap().wait_timeout();
            if msn > entry.state.lock().unwrap().next_msn + 2 {
                return http::body(400, "text/plain", b"bad request\n");
            }
            http::wait_for(&entry, msn, q.part, timeout);
        }

        let body = entry.state.lock().unwrap();
        return http::playlist(m3u8::render(&body));
    }

    let Some(entry) = p.get(&key) else {
        return http::body(404, "text/plain", b"not found\n");
    };

    if let Some(n) = file
        .strip_prefix("seg")
        .and_then(|s| s.strip_suffix(".ts"))
        .and_then(|s| s.parse::<u64>().ok())
    {
        return match entry.state.lock().unwrap().segment(n) {
            Some(data) => http::media(data),
            None => http::body(404, "text/plain", b"not found\n"),
        };
    }

    if let Some(stem) = file.strip_prefix("part").and_then(|s| s.strip_suffix(".ts")) {
        let mut it = stem.split('.');
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            if let (Ok(seg), Ok(idx)) = (a.parse::<u64>(), b.parse::<u64>()) {
                let timeout = entry.state.lock().unwrap().wait_timeout();
                http::wait_for(&entry, seg, Some(idx), timeout);
                if let Some(data) = entry.state.lock().unwrap().part(seg, idx) {
                    return http::media(data);
                }
            }
        }
    }

    http::body(404, "text/plain", b"not found\n")
}
