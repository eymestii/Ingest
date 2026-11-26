pub struct Scratch {
    buf: Vec<u8>,
}

impl Scratch {
    pub fn new(size: usize) -> Self {
        Self { buf: vec![0; size] }
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.buf
    }
}
