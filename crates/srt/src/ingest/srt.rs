use super::ffi::*;
use libc::{c_char, c_int, c_void, in_addr, sockaddr, sockaddr_in, AF_INET};
use std::ffi::CString;
use std::io;
use std::mem::{size_of, zeroed};
use std::net::SocketAddr;

pub struct Listener {
    sock: SRTSOCKET,
}

impl Listener {
    pub fn bind(addr: &str, latency_ms: u32, passphrase: Option<&str>) -> io::Result<Self> {
        let sa = match parse_addr(addr)? {
            SocketAddr::V4(v4) => v4,
            SocketAddr::V6(_) => return Err(io::Error::other("solo IPv4")),
        };

        unsafe {
            if srt_startup() != 0 {
                return Err(io::Error::other(last_error()));
            }
            let sock = srt_create_socket();
            if sock < 0 {
                return Err(io::Error::other(last_error()));
            }

            // El orden importa: TRANSTYPE primero, luego el resto.
            set_int(sock, SRTO_TRANSTYPE, SRTT_LIVE)?;
            set_int(sock, SRTO_TSBPDMODE, 1)?;
            set_int(sock, SRTO_MESSAGEAPI, 1)?;
            set_int(sock, SRTO_LATENCY, latency_ms as c_int)?;
            set_int(sock, SRTO_RCVBUF, 8 * 1024 * 1024)?;

            if let Some(pass) = passphrase {
                let c = CString::new(pass)
                    .map_err(|_| io::Error::other("passphrase con NUL interno"))?;
                if srt_setsockopt(
                    sock,
                    0,
                    SRTO_PASSPHRASE,
                    c.as_ptr() as *const c_void,
                    pass.len() as c_int,
                ) != 0
                {
                    srt_close(sock);
                    return Err(io::Error::other(last_error()));
                }
            }

            let mut sin: sockaddr_in = zeroed();
            sin.sin_family = AF_INET as u16;
            sin.sin_port = sa.port().to_be();
            sin.sin_addr = in_addr {
                s_addr: u32::from(*sa.ip()).to_be(),
            };

            if srt_bind(
                sock,
                &sin as *const sockaddr_in as *const sockaddr,
                size_of::<sockaddr_in>() as c_int,
            ) != 0
            {
                srt_close(sock);
                return Err(io::Error::other(format!("srt_bind: {}", last_error())));
            }
            if srt_listen(sock, 16) != 0 {
                srt_close(sock);
                return Err(io::Error::other(format!("srt_listen: {}", last_error())));
            }

            Ok(Self { sock })
        }
    }

    pub fn accept(&self) -> io::Result<Connection> {
        unsafe {
            let mut sa: sockaddr_in = zeroed();
            let mut len = size_of::<sockaddr_in>() as c_int;
            let client = srt_accept(
                self.sock,
                &mut sa as *mut sockaddr_in as *mut sockaddr,
                &mut len,
            );
            if client < 0 {
                return Err(io::Error::other(last_error()));
            }
            Ok(Connection {
                sock: client,
                stream_id: get_string(client, SRTO_STREAMID),
            })
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            srt_close(self.sock);
            srt_cleanup();
        }
    }
}

pub struct Connection {
    sock: SRTSOCKET,
    pub stream_id: String,
}

impl Connection {
    pub fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        let cap = buf.len().min(i32::MAX as usize);
        let n = unsafe { srt_recvmsg(self.sock, buf.as_mut_ptr() as *mut c_char, cap as c_int) };
        if n < 0 {
            Err(io::Error::other(last_error()))
        } else {
            Ok(n as usize)
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            srt_close(self.sock);
        }
    }
}

unsafe fn set_int(sock: SRTSOCKET, opt: c_int, val: c_int) -> io::Result<()> {
    if srt_setsockopt(
        sock,
        0,
        opt,
        &val as *const c_int as *const c_void,
        size_of::<c_int>() as c_int,
    ) != 0
    {
        return Err(io::Error::other(format!(
            "setsockopt int opt={}: {}",
            opt,
            last_error()
        )));
    }
    Ok(())
}

unsafe fn get_string(sock: SRTSOCKET, opt: c_int) -> String {
    let mut buf = [0u8; 512];
    let mut len = buf.len() as c_int;
    if srt_getsockopt(sock, 0, opt, buf.as_mut_ptr() as *mut c_void, &mut len) != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn parse_addr(s: &str) -> io::Result<SocketAddr> {
    s.parse().map_err(|_| io::Error::other("dirección inválida"))
}
