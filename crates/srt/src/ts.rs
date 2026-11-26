pub const TS_PACKET: usize = 188;

/// Un mensaje SRT puede empezar a mitad de paquete TS.
/// Busca el primer byte de sincronía y devuelve solo paquetes completos.
#[inline]
pub fn resync(buf: &[u8]) -> &[u8] {
    let Some(start) = buf.iter().position(|&b| b == 0x47) else {
        return &[];
    };
    let aligned = &buf[start..];
    let usable = (aligned.len() / TS_PACKET) * TS_PACKET;
    &aligned[..usable]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_partial_head_and_tail() {
        let mut v = vec![0x00, 0x01];
        v.extend(std::iter::repeat(0x47).take(188));
        v.push(0xff);
        assert_eq!(resync(&v).len(), 188);
    }

    #[test]
    fn no_sync_byte() {
        assert!(resync(&[1, 2, 3]).is_empty());
    }
}
