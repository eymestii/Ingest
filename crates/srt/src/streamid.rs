#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamId {
    pub vhost: String,
    pub app: String,
    pub stream: String,
}

pub fn parse(s: &str) -> Option<StreamId> {
    let mut it = s.split('/');
    let vhost = it.next()?.to_string();
    let app = it.next()?.to_string();
    let stream = it.next()?.to_string();
    if vhost.is_empty() || app.is_empty() || stream.is_empty() {
        return None;
    }
    Some(StreamId { vhost, app, stream })
}
