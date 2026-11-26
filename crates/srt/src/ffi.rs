
#![allow(non_camel_case_types, dead_code)]

use libc::{c_char, c_int, c_void, sockaddr};
use std::ffi::CStr;

pub type SRTSOCKET = c_int;

#[link(name = "srt")]
extern "C" {
    pub fn srt_startup() -> c_int;
    pub fn srt_cleanup() -> c_int;
    pub fn srt_create_socket() -> SRTSOCKET;
    pub fn srt_bind(u: SRTSOCKET, name: *const sockaddr, namelen: c_int) -> c_int;
    pub fn srt_listen(u: SRTSOCKET, backlog: c_int) -> c_int;
    pub fn srt_accept(u: SRTSOCKET, addr: *mut sockaddr, addrlen: *mut c_int) -> SRTSOCKET;
    pub fn srt_setsockopt(
        u: SRTSOCKET,
        level: c_int,
        opt: c_int,
        val: *const c_void,
        len: c_int,
    ) -> c_int;
    pub fn srt_getsockopt(
        u: SRTSOCKET,
        level: c_int,
        opt: c_int,
        val: *mut c_void,
        len: *mut c_int,
    ) -> c_int;
    pub fn srt_recvmsg(u: SRTSOCKET, buf: *mut c_char, len: c_int) -> c_int;
    pub fn srt_close(u: SRTSOCKET) -> c_int;
    pub fn srt_getlasterror_str() -> *const c_char;
}

// Valores de /usr/include/srt/srt.h
pub const SRTO_TSBPDMODE: c_int = 22;
pub const SRTO_RCVBUF: c_int = 6;
pub const SRTO_LATENCY: c_int = 23;
pub const SRTO_PASSPHRASE: c_int = 26;
pub const SRTO_STREAMID: c_int = 46;
pub const SRTO_CONGESTION: c_int = 47;
pub const SRTO_MESSAGEAPI: c_int = 48;
pub const SRTO_TRANSTYPE: c_int = 50;
pub const SRTT_LIVE: c_int = 1;

pub fn last_error() -> String {
    unsafe {
        let p = srt_getlasterror_str();
        if p.is_null() {
            "error desconocido".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}
