#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub app: String,
    pub stream: String,
}

impl Key {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.split('?').next().unwrap_or(s);
        let mut it = s.split('/').filter(|p| !p.is_empty());
        let a = it.next()?.to_string();
        let b = it.next()?.to_string();
        Some(match it.next() {
            Some(stream) => Self { app: b, stream: stream.to_string() },
            None => Self { app: a, stream: b },
        })
    }
}
