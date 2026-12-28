//! Pure-Rust UDP/53 DNS resolver, Schannel (`secur32.dll`) DNS-over-TLS (`TCP/853`),
//! decoy `192.0.2.53` DNS hijacking probe (ported from `scripts/dns-probe.py`),
//! `netsh` DNS setter/auto-restorer, and WireGuard `.conf` parser + tunnel controller.

use crate::util::{base64_decode, run_hidden, to_wide_null};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_core::{HRESULT, PCWSTR};

// ============================================================================
// Pure-Rust RFC 1035 DNS Packet Builder & Parser
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u16)]
pub enum DnsRecordType {
    A = 1,
    Cname = 5,
    Txt = 16,
    Aaaa = 28,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsAnswer {
    pub transaction_id: u16,
    pub rcode: u8,
    pub ips: Vec<IpAddr>,
    pub txt: Vec<String>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsInterceptionReport {
    pub decoy_ip: String,
    pub intercepted: bool,
    pub responder: Option<String>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsProbeResult {
    pub server: String,
    pub sni: String,
    pub udp_ok: bool,
    pub udp_latency_ms: Option<u64>,
    pub dot_ok: bool,
    pub dot_latency_ms: Option<u64>,
    pub udp_intercepted: bool,
    pub resolved_ips: Vec<IpAddr>,
}

/// Builds a wire-format RFC 1035 DNS query packet (`RD = 1`, `QDCOUNT = 1`).
pub fn build_dns_query(tx_id: u16, domain: &str, qtype: DnsRecordType) -> SysResult<Vec<u8>> {
    let trimmed = domain.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(SysError::InvalidArg("Invalid DNS domain name".into()));
    }

    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, recursion desired
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT

    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return Err(SysError::InvalidArg(format!("Invalid DNS label: {label}")));
        }
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0); // root label
    pkt.extend_from_slice(&(qtype as u16).to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    Ok(pkt)
}

/// Parses an RFC 1035 DNS response wire packet, following compressed name pointers safely.
pub fn parse_dns_response(pkt: &[u8], expected_tx_id: Option<u16>, latency_ms: u64) -> SysResult<DnsAnswer> {
    if pkt.len() < 12 {
        return Err(SysError::Parse("DNS packet shorter than 12 bytes".into()));
    }
    let tx_id = u16::from_be_bytes([pkt[0], pkt[1]]);
    if let Some(expected) = expected_tx_id {
        if tx_id != expected {
            return Err(SysError::Parse(format!(
                "Mismatched DNS tx_id: expected 0x{expected:04x}, got 0x{tx_id:04x}"
            )));
        }
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if (flags & 0x8000) == 0 {
        return Err(SysError::Parse("Packet is not a DNS response".into()));
    }
    let rcode = (flags & 0x000F) as u8;
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;

    let mut offset = 12usize;
    for _ in 0..qdcount {
        offset = skip_dns_name(pkt, offset)?;
        if offset + 4 > pkt.len() {
            return Err(SysError::Parse("Truncated DNS question".into()));
        }
        offset += 4;
    }

    let mut ips = Vec::new();
    let mut txt = Vec::new();
    for _ in 0..ancount {
        offset = skip_dns_name(pkt, offset)?;
        if offset + 10 > pkt.len() {
            return Err(SysError::Parse("Truncated DNS answer header".into()));
        }
        let rtype = u16::from_be_bytes([pkt[offset], pkt[offset + 1]]);
        let _rclass = u16::from_be_bytes([pkt[offset + 2], pkt[offset + 3]]);
        let _ttl = u32::from_be_bytes([
            pkt[offset + 4],
            pkt[offset + 5],
            pkt[offset + 6],
            pkt[offset + 7],
        ]);
        let rdlength = u16::from_be_bytes([pkt[offset + 8], pkt[offset + 9]]) as usize;
        offset += 10;
        if offset + rdlength > pkt.len() {
            return Err(SysError::Parse("Truncated DNS answer rdata".into()));
        }
        let rdata = &pkt[offset..offset + rdlength];
        match rtype {
            1 if rdlength == 4 => {
                ips.push(IpAddr::V4(Ipv4Addr::new(rdata[0], rdata[1], rdata[2], rdata[3])));
            }
            28 if rdlength == 16 => {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(rdata);
                ips.push(IpAddr::V6(Ipv6Addr::from(octets)));
            }
            16 => {
                let mut pos = 0usize;
                while pos < rdata.len() {
                    let slen = rdata[pos] as usize;
                    pos += 1;
                    if pos + slen > rdata.len() {
                        break;
                    }
                    txt.push(String::from_utf8_lossy(&rdata[pos..pos + slen]).to_string());
                    pos += slen;
                }
            }
            _ => {}
        }
        offset += rdlength;
    }

    Ok(DnsAnswer {
        transaction_id: tx_id,
        rcode,
        ips,
        txt,
        latency_ms,
    })
}

fn skip_dns_name(pkt: &[u8], mut offset: usize) -> SysResult<usize> {
    let mut hops = 0usize;
    loop {
        if offset >= pkt.len() {
            return Err(SysError::Parse("DNS name out of bounds".into()));
        }
        let len = pkt[offset];
        if len == 0 {
            return Ok(offset + 1);
        }
        if (len & 0xC0) == 0xC0 {
            if offset + 1 >= pkt.len() {
                return Err(SysError::Parse("Truncated DNS compression pointer".into()));
            }
            return Ok(offset + 2);
        }
        if (len & 0xC0) != 0 {
            return Err(SysError::Parse("Invalid DNS label prefix".into()));
        }
        offset += 1 + (len as usize);
        hops += 1;
        if hops > 128 {
            return Err(SysError::Parse("DNS label loop detected".into()));
        }
    }
}

fn next_tx_id() -> u16 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0x1337);
    ((nanos ^ (nanos >> 16)) & 0xFFFF) as u16
}

// ============================================================================
// Pure-Windows Schannel SSPI TLS Client (`secur32.dll`) for DoT TCP/853
// ============================================================================

const SECPKG_CRED_OUTBOUND: u32 = 2;
const SECURITY_NATIVE_DREP: u32 = 0x10;
const SCHANNEL_CRED_VERSION: u32 = 4;
const SECPKG_ATTR_STREAM_SIZES: u32 = 4;

const SECBUFFER_EMPTY: u32 = 0;
const SECBUFFER_DATA: u32 = 1;
const SECBUFFER_TOKEN: u32 = 2;
const SECBUFFER_EXTRA: u32 = 5;
const SECBUFFER_STREAM_TRAILER: u32 = 6;
const SECBUFFER_STREAM_HEADER: u32 = 7;
const SECBUFFER_VERSION: u32 = 0;

const ISC_REQ_REPLAY_DETECT: u32 = 0x0000_0004;
const ISC_REQ_SEQUENCE_DETECT: u32 = 0x0000_0008;
const ISC_REQ_CONFIDENTIALITY: u32 = 0x0000_0010;
const ISC_REQ_ALLOCATE_MEMORY: u32 = 0x0000_0100;
const ISC_REQ_STREAM: u32 = 0x0000_8000;

const SEC_E_OK: i32 = 0;
const SEC_I_CONTINUE_NEEDED: i32 = 0x0009_0312;
const SEC_I_CONTEXT_EXPIRED: i32 = 0x0009_0317;
const SEC_E_INCOMPLETE_MESSAGE: i32 = 0x8009_0318_u32 as i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SecHandle {
    dw_lower: usize,
    dw_upper: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SecBuffer {
    cb_buffer: u32,
    buffer_type: u32,
    pv_buffer: *mut c_void,
}

impl Default for SecBuffer {
    fn default() -> Self {
        Self {
            cb_buffer: 0,
            buffer_type: SECBUFFER_EMPTY,
            pv_buffer: std::ptr::null_mut(),
        }
    }
}

#[repr(C)]
struct SecBufferDesc {
    ul_version: u32,
    c_buffers: u32,
    p_buffers: *mut SecBuffer,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SecPkgContextStreamSizes {
    cb_header: u32,
    cb_trailer: u32,
    cb_maximum_message: u32,
    c_buffers: u32,
    cb_block_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SchannelCred {
    dw_version: u32,
    c_creds: u32,
    pa_cred: *mut c_void,
    h_root_store: *mut c_void,
    c_mappers: u32,
    aph_mappers: *mut c_void,
    c_supported_algs: u32,
    palg_supported_algs: *mut u32,
    grbit_enabled_protocols: u32,
    dw_minimum_cipher_strength: u32,
    dw_maximum_cipher_strength: u32,
    dw_session_lifespan: u32,
    dw_flags: u32,
    dw_cred_format: u32,
}

#[link(name = "secur32")]
unsafe extern "system" {
    fn AcquireCredentialsHandleW(
        psz_principal: PCWSTR,
        psz_package: PCWSTR,
        f_credential_use: u32,
        pv_logon_id: *const c_void,
        p_auth_data: *const c_void,
        p_get_key_fn: *const c_void,
        pv_get_key_argument: *const c_void,
        ph_credential: *mut SecHandle,
        pts_expiry: *mut i64,
    ) -> HRESULT;

    fn InitializeSecurityContextW(
        ph_credential: *const SecHandle,
        ph_context: *const SecHandle,
        psz_target_name: PCWSTR,
        f_context_req: u32,
        reserved1: u32,
        target_data_rep: u32,
        p_input: *const SecBufferDesc,
        reserved2: u32,
        ph_new_context: *mut SecHandle,
        p_output: *mut SecBufferDesc,
        pf_context_attr: *mut u32,
        pts_expiry: *mut i64,
    ) -> HRESULT;

    fn QueryContextAttributesW(
        ph_context: *const SecHandle,
        ul_attribute: u32,
        p_buffer: *mut c_void,
    ) -> HRESULT;

    fn EncryptMessage(
        ph_context: *const SecHandle,
        f_qop: u32,
        p_message: *const SecBufferDesc,
        message_seq_no: u32,
    ) -> HRESULT;

    fn DecryptMessage(
        ph_context: *const SecHandle,
        p_message: *const SecBufferDesc,
        message_seq_no: u32,
        pf_qop: *mut u32,
    ) -> HRESULT;

    fn FreeContextBuffer(pv_context_buffer: *mut c_void) -> HRESULT;
    fn DeleteSecurityContext(ph_context: *const SecHandle) -> HRESULT;
    fn FreeCredentialsHandle(ph_credential: *const SecHandle) -> HRESULT;
}

/// Native Windows Schannel TLS 1.2/1.3 client stream over `TcpStream`.
pub struct SchannelTlsStream {
    tcp: TcpStream,
    cred: SecHandle,
    ctx: SecHandle,
    has_ctx: bool,
    sizes: SecPkgContextStreamSizes,
    enc_buf: Vec<u8>,
    dec_buf: Vec<u8>,
}

impl SchannelTlsStream {
    pub fn connect(addr: SocketAddr, server_name: &str, timeout: Duration) -> SysResult<Self> {
        let tcp = TcpStream::connect_timeout(&addr, timeout)
            .map_err(|e| SysError::Network(format!("TCP connect {addr}: {e}")))?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));

        let pkg = to_wide_null("Microsoft Unified Security Protocol Provider");
        let sch_cred = SchannelCred {
            dw_version: SCHANNEL_CRED_VERSION,
            c_creds: 0,
            pa_cred: std::ptr::null_mut(),
            h_root_store: std::ptr::null_mut(),
            c_mappers: 0,
            aph_mappers: std::ptr::null_mut(),
            c_supported_algs: 0,
            palg_supported_algs: std::ptr::null_mut(),
            grbit_enabled_protocols: 0, // OS default (TLS 1.2 + TLS 1.3 on Win10/11)
            dw_minimum_cipher_strength: 0,
            dw_maximum_cipher_strength: 0,
            dw_session_lifespan: 0,
            dw_flags: 0x0000_0020 | 0x0000_0010, // SCH_USE_STRONG_CRYPTO | SCH_CRED_NO_DEFAULT_CREDS
            dw_cred_format: 0,
        };

        let mut cred = SecHandle::default();
        let mut expiry = 0i64;
        let hr = unsafe {
            AcquireCredentialsHandleW(
                PCWSTR::null(),
                PCWSTR(pkg.as_ptr()),
                SECPKG_CRED_OUTBOUND,
                std::ptr::null(),
                &sch_cred as *const _ as *const c_void,
                std::ptr::null(),
                std::ptr::null(),
                &mut cred,
                &mut expiry,
            )
        };
        if hr.is_err() {
            return Err(SysError::win32(
                "AcquireCredentialsHandleW(Schannel)",
                windows_core::Error::from_hresult(hr),
            ));
        }

        let mut stream = Self {
            tcp,
            cred,
            ctx: SecHandle::default(),
            has_ctx: false,
            sizes: SecPkgContextStreamSizes::default(),
            enc_buf: Vec::with_capacity(16 * 1024),
            dec_buf: Vec::new(),
        };
        stream.handshake(server_name)?;
        Ok(stream)
    }

    fn handshake(&mut self, server_name: &str) -> SysResult<()> {
        let target_wide = to_wide_null(server_name);
        let req_flags = ISC_REQ_SEQUENCE_DETECT
            | ISC_REQ_REPLAY_DETECT
            | ISC_REQ_CONFIDENTIALITY
            | ISC_REQ_ALLOCATE_MEMORY
            | ISC_REQ_STREAM;

        let mut out_buf = SecBuffer {
            cb_buffer: 0,
            buffer_type: SECBUFFER_TOKEN,
            pv_buffer: std::ptr::null_mut(),
        };
        let mut out_desc = SecBufferDesc {
            ul_version: SECBUFFER_VERSION,
            c_buffers: 1,
            p_buffers: &mut out_buf,
        };
        let mut attrs = 0u32;
        let mut expiry = 0i64;

        let hr = unsafe {
            InitializeSecurityContextW(
                &self.cred,
                std::ptr::null(),
                PCWSTR(target_wide.as_ptr()),
                req_flags,
                0,
                SECURITY_NATIVE_DREP,
                std::ptr::null(),
                0,
                &mut self.ctx,
                &mut out_desc,
                &mut attrs,
                &mut expiry,
            )
        };
        if hr.0 != SEC_I_CONTINUE_NEEDED && hr.0 != SEC_E_OK {
            return Err(SysError::win32(
                "InitializeSecurityContextW(init)",
                windows_core::Error::from_hresult(hr),
            ));
        }
        self.has_ctx = true;
        if !out_buf.pv_buffer.is_null() && out_buf.cb_buffer > 0 {
            let bytes = unsafe {
                std::slice::from_raw_parts(out_buf.pv_buffer as *const u8, out_buf.cb_buffer as usize)
            };
            let write_res = self.tcp.write_all(bytes);
            unsafe {
                let _ = FreeContextBuffer(out_buf.pv_buffer);
            }
            write_res.map_err(|e| SysError::Network(format!("TLS ClientHello write: {e}")))?;
        }

        let mut status = hr.0;
        let mut tmp = [0u8; 8192];
        while status == SEC_I_CONTINUE_NEEDED || status == SEC_E_INCOMPLETE_MESSAGE {
            if status == SEC_E_INCOMPLETE_MESSAGE || self.enc_buf.is_empty() {
                let n = self
                    .tcp
                    .read(&mut tmp)
                    .map_err(|e| SysError::Network(format!("TLS handshake read: {e}")))?;
                if n == 0 {
                    return Err(SysError::Network("TLS handshake EOF".into()));
                }
                self.enc_buf.extend_from_slice(&tmp[..n]);
            }

            let mut in_bufs = [
                SecBuffer {
                    cb_buffer: self.enc_buf.len() as u32,
                    buffer_type: SECBUFFER_TOKEN,
                    pv_buffer: self.enc_buf.as_mut_ptr().cast(),
                },
                SecBuffer::default(),
            ];
            let in_desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 2,
                p_buffers: in_bufs.as_mut_ptr(),
            };
            let mut out_buf = SecBuffer {
                cb_buffer: 0,
                buffer_type: SECBUFFER_TOKEN,
                pv_buffer: std::ptr::null_mut(),
            };
            let mut out_desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 1,
                p_buffers: &mut out_buf,
            };

            let hr = unsafe {
                InitializeSecurityContextW(
                    &self.cred,
                    &self.ctx,
                    PCWSTR(target_wide.as_ptr()),
                    req_flags,
                    0,
                    SECURITY_NATIVE_DREP,
                    &in_desc,
                    0,
                    &mut self.ctx,
                    &mut out_desc,
                    &mut attrs,
                    &mut expiry,
                )
            };
            status = hr.0;

            if status == SEC_E_INCOMPLETE_MESSAGE {
                if !out_buf.pv_buffer.is_null() {
                    unsafe {
                        let _ = FreeContextBuffer(out_buf.pv_buffer);
                    }
                }
                let n = self
                    .tcp
                    .read(&mut tmp)
                    .map_err(|e| SysError::Network(format!("TLS handshake read: {e}")))?;
                if n == 0 {
                    return Err(SysError::Network("TLS handshake incomplete EOF".into()));
                }
                self.enc_buf.extend_from_slice(&tmp[..n]);
                continue;
            }

            if !out_buf.pv_buffer.is_null() && out_buf.cb_buffer > 0 {
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        out_buf.pv_buffer as *const u8,
                        out_buf.cb_buffer as usize,
                    )
                };
                let write_res = self.tcp.write_all(bytes);
                unsafe {
                    let _ = FreeContextBuffer(out_buf.pv_buffer);
                }
                write_res.map_err(|e| SysError::Network(format!("TLS handshake write: {e}")))?;
            }

            if in_bufs[1].buffer_type == SECBUFFER_EXTRA && in_bufs[1].cb_buffer > 0 {
                let extra = in_bufs[1].cb_buffer as usize;
                let drain_len = self.enc_buf.len().saturating_sub(extra);
                self.enc_buf.drain(..drain_len);
            } else {
                self.enc_buf.clear();
            }

            if status != SEC_E_OK && status != SEC_I_CONTINUE_NEEDED {
                return Err(SysError::win32(
                    "InitializeSecurityContextW(step)",
                    windows_core::Error::from_hresult(hr),
                ));
            }
        }

        let hr_sizes = unsafe {
            QueryContextAttributesW(
                &self.ctx,
                SECPKG_ATTR_STREAM_SIZES,
                (&mut self.sizes as *mut SecPkgContextStreamSizes).cast(),
            )
        };
        if hr_sizes.is_err() {
            return Err(SysError::win32(
                "QueryContextAttributesW(STREAM_SIZES)",
                windows_core::Error::from_hresult(hr_sizes),
            ));
        }
        Ok(())
    }

    pub fn write_all_tls(&mut self, data: &[u8]) -> SysResult<()> {
        let max_chunk = (self.sizes.cb_maximum_message as usize).max(1024);
        let hdr_len = self.sizes.cb_header as usize;
        let trl_len = self.sizes.cb_trailer as usize;

        for chunk in data.chunks(max_chunk) {
            let mut buf = vec![0u8; hdr_len + chunk.len() + trl_len];
            buf[hdr_len..hdr_len + chunk.len()].copy_from_slice(chunk);

            let mut sec_bufs = [
                SecBuffer {
                    cb_buffer: hdr_len as u32,
                    buffer_type: SECBUFFER_STREAM_HEADER,
                    pv_buffer: buf.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cb_buffer: chunk.len() as u32,
                    buffer_type: SECBUFFER_DATA,
                    pv_buffer: unsafe { buf.as_mut_ptr().add(hdr_len) }.cast(),
                },
                SecBuffer {
                    cb_buffer: trl_len as u32,
                    buffer_type: SECBUFFER_STREAM_TRAILER,
                    pv_buffer: unsafe { buf.as_mut_ptr().add(hdr_len + chunk.len()) }.cast(),
                },
                SecBuffer::default(),
            ];
            let desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 4,
                p_buffers: sec_bufs.as_mut_ptr(),
            };
            let hr = unsafe { EncryptMessage(&self.ctx, 0, &desc, 0) };
            if hr.is_err() {
                return Err(SysError::win32(
                    "EncryptMessage",
                    windows_core::Error::from_hresult(hr),
                ));
            }
            let total = (sec_bufs[0].cb_buffer + sec_bufs[1].cb_buffer + sec_bufs[2].cb_buffer) as usize;
            self.tcp
                .write_all(&buf[..total])
                .map_err(|e| SysError::Network(format!("TLS write: {e}")))?;
        }
        Ok(())
    }

    pub fn read_exact_tls(&mut self, out: &mut [u8]) -> SysResult<()> {
        let mut filled = 0usize;
        let mut tmp = [0u8; 8192];
        while filled < out.len() {
            if !self.dec_buf.is_empty() {
                let take = (out.len() - filled).min(self.dec_buf.len());
                out[filled..filled + take].copy_from_slice(&self.dec_buf[..take]);
                self.dec_buf.drain(..take);
                filled += take;
                continue;
            }

            if self.enc_buf.is_empty() {
                let n = self
                    .tcp
                    .read(&mut tmp)
                    .map_err(|e| SysError::Network(format!("TLS read: {e}")))?;
                if n == 0 {
                    return Err(SysError::Network("Unexpected TLS EOF".into()));
                }
                self.enc_buf.extend_from_slice(&tmp[..n]);
            }

            let mut bufs = [
                SecBuffer {
                    cb_buffer: self.enc_buf.len() as u32,
                    buffer_type: SECBUFFER_DATA,
                    pv_buffer: self.enc_buf.as_mut_ptr().cast(),
                },
                SecBuffer::default(),
                SecBuffer::default(),
                SecBuffer::default(),
            ];
            let desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 4,
                p_buffers: bufs.as_mut_ptr(),
            };
            let mut qop = 0u32;
            let hr = unsafe { DecryptMessage(&self.ctx, &desc, 0, &mut qop) };
            if hr.0 == SEC_E_INCOMPLETE_MESSAGE {
                let n = self
                    .tcp
                    .read(&mut tmp)
                    .map_err(|e| SysError::Network(format!("TLS read incomplete: {e}")))?;
                if n == 0 {
                    return Err(SysError::Network("Incomplete TLS frame EOF".into()));
                }
                self.enc_buf.extend_from_slice(&tmp[..n]);
                continue;
            }
            if hr.0 == SEC_I_CONTEXT_EXPIRED {
                return Err(SysError::Network("TLS peer closed session".into()));
            }
            if hr.is_err() {
                return Err(SysError::win32(
                    "DecryptMessage",
                    windows_core::Error::from_hresult(hr),
                ));
            }

            for b in &bufs {
                if b.buffer_type == SECBUFFER_DATA && b.cb_buffer > 0 && !b.pv_buffer.is_null() {
                    let slice = unsafe {
                        std::slice::from_raw_parts(b.pv_buffer as *const u8, b.cb_buffer as usize)
                    };
                    self.dec_buf.extend_from_slice(slice);
                }
            }
            if let Some(extra) = bufs
                .iter()
                .find(|b| b.buffer_type == SECBUFFER_EXTRA && b.cb_buffer > 0)
            {
                let extra_len = extra.cb_buffer as usize;
                let drain_len = self.enc_buf.len().saturating_sub(extra_len);
                self.enc_buf.drain(..drain_len);
            } else {
                self.enc_buf.clear();
            }
        }
        Ok(())
    }
}

impl Drop for SchannelTlsStream {
    fn drop(&mut self) {
        unsafe {
            if self.has_ctx {
                let _ = DeleteSecurityContext(&self.ctx);
            }
            let _ = FreeCredentialsHandle(&self.cred);
        }
    }
}

// ============================================================================
// DNS Resolver + Decoy Interception Probe + netsh Setter/Restorer
// ============================================================================

pub struct DnsResolver;

impl DnsResolver {
    pub fn query_udp(
        server_ip: IpAddr,
        domain: &str,
        rtype: DnsRecordType,
        timeout: Duration,
    ) -> SysResult<DnsAnswer> {
        let tx_id = next_tx_id();
        let query = build_dns_query(tx_id, domain, rtype)?;
        let bind_addr = if server_ip.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let sock = UdpSocket::bind(bind_addr)?;
        sock.set_read_timeout(Some(timeout))?;
        sock.set_write_timeout(Some(timeout))?;

        let started = Instant::now();
        sock.send_to(&query, SocketAddr::new(server_ip, 53))?;
        let mut resp = [0u8; 2048];
        let (n, _) = sock.recv_from(&mut resp)?;
        let elapsed = started.elapsed().as_millis() as u64;
        parse_dns_response(&resp[..n], Some(tx_id), elapsed)
    }

    /// Queries DNS-over-TLS (`TCP/853` via native Schannel TLS with RFC 7858 2-byte framing).
    pub fn query_dot(
        server_ip: IpAddr,
        sni_host: &str,
        domain: &str,
        rtype: DnsRecordType,
        timeout: Duration,
    ) -> SysResult<DnsAnswer> {
        let tx_id = next_tx_id();
        let query = build_dns_query(tx_id, domain, rtype)?;
        let mut framed = Vec::with_capacity(2 + query.len());
        framed.extend_from_slice(&(query.len() as u16).to_be_bytes());
        framed.extend_from_slice(&query);

        let started = Instant::now();
        let mut tls = SchannelTlsStream::connect(SocketAddr::new(server_ip, 853), sni_host, timeout)?;
        tls.write_all_tls(&framed)?;

        let mut len_buf = [0u8; 2];
        tls.read_exact_tls(&mut len_buf)?;
        let resp_len = u16::from_be_bytes(len_buf) as usize;
        if resp_len < 12 || resp_len > 16384 {
            return Err(SysError::Parse(format!("Invalid DoT response length {resp_len}")));
        }
        let mut resp = vec![0u8; resp_len];
        tls.read_exact_tls(&mut resp)?;
        let elapsed = started.elapsed().as_millis() as u64;
        parse_dns_response(&resp, Some(tx_id), elapsed)
    }

    pub fn probe_server(server_ip: IpAddr, sni_host: &str, domain: &str, timeout: Duration) -> DnsProbeResult {
        let decoy = probe_decoy_interception(Duration::from_millis(600));
        let udp = Self::query_udp(server_ip, domain, DnsRecordType::A, timeout);
        let dot = Self::query_dot(server_ip, sni_host, domain, DnsRecordType::A, timeout);

        let resolved_ips = dot
            .as_ref()
            .or(udp.as_ref())
            .map(|a| a.ips.clone())
            .unwrap_or_default();

        DnsProbeResult {
            server: server_ip.to_string(),
            sni: sni_host.to_string(),
            udp_ok: udp.is_ok(),
            udp_latency_ms: udp.ok().map(|a| a.latency_ms),
            dot_ok: dot.is_ok(),
            dot_latency_ms: dot.ok().map(|a| a.latency_ms),
            udp_intercepted: decoy.intercepted,
            resolved_ips,
        }
    }
}

/// Sends a UDP/53 query to RFC 5737 TEST-NET-1 decoy `192.0.2.53:53` (port of `scripts/dns-probe.py`).
/// Any reply indicates transparent DNS hijacking/interception on the network path.
pub fn probe_decoy_interception(timeout: Duration) -> DnsInterceptionReport {
    let decoy = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 53));
    let tx_id = next_tx_id();
    let Ok(query) = build_dns_query(tx_id, "example.com", DnsRecordType::A) else {
        return DnsInterceptionReport {
            decoy_ip: "192.0.2.53".into(),
            intercepted: false,
            responder: None,
            latency_ms: 0,
        };
    };

    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return DnsInterceptionReport {
            decoy_ip: "192.0.2.53".into(),
            intercepted: false,
            responder: None,
            latency_ms: 0,
        };
    };
    let _ = sock.set_read_timeout(Some(timeout));
    let started = Instant::now();
    if sock.send_to(&query, SocketAddr::new(decoy, 53)).is_err() {
        return DnsInterceptionReport {
            decoy_ip: "192.0.2.53".into(),
            intercepted: false,
            responder: None,
            latency_ms: started.elapsed().as_millis() as u64,
        };
    }
    let mut buf = [0u8; 512];
    match sock.recv_from(&mut buf) {
        Ok((n, src)) if n >= 12 => DnsInterceptionReport {
            decoy_ip: "192.0.2.53".into(),
            intercepted: true,
            responder: Some(src.to_string()),
            latency_ms: started.elapsed().as_millis() as u64,
        },
        _ => DnsInterceptionReport {
            decoy_ip: "192.0.2.53".into(),
            intercepted: false,
            responder: None,
            latency_ms: started.elapsed().as_millis() as u64,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedDnsConfig {
    Dhcp,
    Static(Vec<String>),
}

/// Manages `netsh` IPv4 DNS changes and automatically restores the original DNS settings on `Drop` or `restore()`.
pub struct DnsRestorer {
    interface_name: String,
    previous: SavedDnsConfig,
    active_override: bool,
}

impl DnsRestorer {
    pub fn snapshot(interface_name: &str) -> SysResult<Self> {
        let previous = read_interface_dns(interface_name)?;
        Ok(Self {
            interface_name: interface_name.to_string(),
            previous,
            active_override: false,
        })
    }

    pub fn previous_config(&self) -> &SavedDnsConfig {
        &self.previous
    }

    pub fn apply_static(&mut self, primary: &str, secondary: Option<&str>) -> SysResult<()> {
        set_interface_dns(&self.interface_name, primary, secondary)?;
        self.active_override = true;
        Ok(())
    }

    pub fn restore(&mut self) -> SysResult<()> {
        let res = match &self.previous {
            SavedDnsConfig::Dhcp => reset_interface_dns_dhcp(&self.interface_name),
            SavedDnsConfig::Static(servers) if !servers.is_empty() => {
                set_interface_dns(
                    &self.interface_name,
                    &servers[0],
                    servers.get(1).map(String::as_str),
                )
            }
            SavedDnsConfig::Static(_) => reset_interface_dns_dhcp(&self.interface_name),
        };
        if res.is_ok() {
            self.active_override = false;
        }
        res
    }
}

impl Drop for DnsRestorer {
    fn drop(&mut self) {
        if self.active_override {
            let _ = self.restore();
        }
    }
}

pub fn read_interface_dns(interface_name: &str) -> SysResult<SavedDnsConfig> {
    let name_arg = format!("name={interface_name}");
    let out = run_hidden("netsh", &["interface", "ipv4", "show", "dnsservers", &name_arg])?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_netsh_dns_output(&text))
}

pub fn parse_netsh_dns_output(text: &str) -> SavedDnsConfig {
    let lower = text.to_ascii_lowercase();
    if lower.contains("dhcp") {
        return SavedDnsConfig::Dhcp;
    }
    let mut ips = Vec::new();
    for line in text.lines() {
        for token in line.split_whitespace() {
            if let Ok(ip) = token.trim().parse::<Ipv4Addr>() {
                ips.push(ip.to_string());
            }
        }
    }
    if ips.is_empty() {
        SavedDnsConfig::Dhcp
    } else {
        SavedDnsConfig::Static(ips)
    }
}

pub fn set_interface_dns(interface_name: &str, primary: &str, secondary: Option<&str>) -> SysResult<()> {
    let _: IpAddr = primary
        .parse()
        .map_err(|_| SysError::InvalidArg(format!("Invalid primary DNS IP: {primary}")))?;
    let name_arg = format!("name={interface_name}");
    let addr_arg = format!("address={primary}");
    let out = run_hidden(
        "netsh",
        &[
            "interface",
            "ipv4",
            "set",
            "dnsservers",
            &name_arg,
            "source=static",
            &addr_arg,
            "validate=no",
        ],
    )?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(SysError::Io(if msg.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            msg
        }));
    }
    if let Some(sec) = secondary {
        let _: IpAddr = sec
            .parse()
            .map_err(|_| SysError::InvalidArg(format!("Invalid secondary DNS IP: {sec}")))?;
        let sec_arg = format!("address={sec}");
        let _ = run_hidden(
            "netsh",
            &[
                "interface",
                "ipv4",
                "add",
                "dnsservers",
                &name_arg,
                &sec_arg,
                "index=2",
                "validate=no",
            ],
        );
    }
    Ok(())
}

pub fn reset_interface_dns_dhcp(interface_name: &str) -> SysResult<()> {
    let name_arg = format!("name={interface_name}");
    let out = run_hidden(
        "netsh",
        &["interface", "ipv4", "set", "dnsservers", &name_arg, "source=dhcp"],
    )?;
    if !out.status.success() {
        return Err(SysError::Io(
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
        ));
    }
    Ok(())
}

// ============================================================================
// WireGuard `.conf` Parser / Validator & Windows Tunnel Launcher
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WireGuardInterface {
    pub private_key: String,
    pub addresses: Vec<String>,
    pub dns: Vec<String>,
    pub listen_port: Option<u16>,
    pub mtu: Option<u16>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WireGuardPeer {
    pub public_key: String,
    pub preshared_key: Option<String>,
    pub allowed_ips: Vec<String>,
    pub endpoint: Option<String>,
    pub persistent_keepalive: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireGuardConfig {
    pub interface: WireGuardInterface,
    pub peers: Vec<WireGuardPeer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireGuardProfileInfo {
    pub name: String,
    pub path: PathBuf,
    pub endpoint: Option<String>,
    pub active: bool,
}

fn validate_wg_key(key: &str, field: &str) -> SysResult<()> {
    let decoded = base64_decode(key.trim())
        .ok_or_else(|| SysError::Parse(format!("Invalid base64 in WireGuard {field}")))?;
    if decoded.len() != 32 {
        return Err(SysError::Parse(format!(
            "WireGuard {field} must decode to 32 bytes (got {})",
            decoded.len()
        )));
    }
    Ok(())
}

fn split_csv(val: &str) -> Vec<String> {
    val.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn parse_wireguard_conf(content: &str) -> SysResult<WireGuardConfig> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Interface,
        Peer,
    }

    let mut sec = Section::None;
    let mut iface = WireGuardInterface::default();
    let mut saw_iface = false;
    let mut peers: Vec<WireGuardPeer> = Vec::new();
    let mut current_peer: Option<WireGuardPeer> = None;

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.eq_ignore_ascii_case("[Interface]") {
            if let Some(p) = current_peer.take() {
                peers.push(p);
            }
            sec = Section::Interface;
            saw_iface = true;
            continue;
        }
        if line.eq_ignore_ascii_case("[Peer]") {
            if let Some(p) = current_peer.take() {
                peers.push(p);
            }
            sec = Section::Peer;
            current_peer = Some(WireGuardPeer::default());
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(SysError::Parse(format!("Invalid WireGuard line: {line}")));
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();

        match sec {
            Section::Interface => match key.as_str() {
                "privatekey" => iface.private_key = val.to_string(),
                "address" => iface.addresses.extend(split_csv(val)),
                "dns" => iface.dns.extend(split_csv(val)),
                "listenport" => {
                    iface.listen_port = Some(
                        val.parse::<u16>()
                            .map_err(|_| SysError::Parse(format!("Invalid ListenPort: {val}")))?,
                    );
                }
                "mtu" => {
                    iface.mtu = Some(
                        val.parse::<u16>()
                            .map_err(|_| SysError::Parse(format!("Invalid MTU: {val}")))?,
                    );
                }
                _ => {}
            },
            Section::Peer => {
                if let Some(peer) = current_peer.as_mut() {
                    match key.as_str() {
                        "publickey" => peer.public_key = val.to_string(),
                        "presharedkey" => peer.preshared_key = Some(val.to_string()),
                        "allowedips" => peer.allowed_ips.extend(split_csv(val)),
                        "endpoint" => peer.endpoint = Some(val.to_string()),
                        "persistentkeepalive" => {
                            peer.persistent_keepalive = Some(val.parse::<u16>().map_err(|_| {
                                SysError::Parse(format!("Invalid PersistentKeepalive: {val}"))
                            })?);
                        }
                        _ => {}
                    }
                }
            }
            Section::None => {
                return Err(SysError::Parse(format!(
                    "Key-value outside [Interface] or [Peer]: {line}"
                )));
            }
        }
    }
    if let Some(p) = current_peer.take() {
        peers.push(p);
    }
    if !saw_iface {
        return Err(SysError::Parse("Missing [Interface] section".into()));
    }
    validate_wg_key(&iface.private_key, "Interface.PrivateKey")?;
    for (idx, peer) in peers.iter().enumerate() {
        validate_wg_key(&peer.public_key, &format!("Peer[{idx}].PublicKey"))?;
        if let Some(psk) = &peer.preshared_key {
            validate_wg_key(psk, &format!("Peer[{idx}].PresharedKey"))?;
        }
        if let Some(ep) = &peer.endpoint {
            if !ep.contains(':') {
                return Err(SysError::Parse(format!("Invalid WireGuard Endpoint: {ep}")));
            }
        }
    }

    Ok(WireGuardConfig {
        interface: iface,
        peers,
    })
}

pub struct WireGuardManager;

impl WireGuardManager {
    pub fn find_wireguard_exe() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from(r"C:\Program Files\WireGuard\wireguard.exe"),
            PathBuf::from(r"C:\Program Files (x86)\WireGuard\wireguard.exe"),
        ];
        candidates.into_iter().find(|p| p.is_file())
    }

    pub fn list_profiles(extra_dir: Option<&Path>) -> Vec<WireGuardProfileInfo> {
        let mut dirs = vec![PathBuf::from(r"C:\ProgramData\WireGuard\Configurations")];
        if let Some(d) = extra_dir {
            dirs.push(d.to_path_buf());
        }
        let mut list = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("conf") {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("wg")
                        .to_string();
                    let endpoint = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|raw| parse_wireguard_conf(&raw).ok())
                        .and_then(|cfg| cfg.peers.first().and_then(|p| p.endpoint.clone()));
                    let active = Self::is_tunnel_active(&name);
                    list.push(WireGuardProfileInfo {
                        name,
                        path,
                        endpoint,
                        active,
                    });
                }
            }
        }
        list
    }

    pub fn is_tunnel_active(tunnel_name: &str) -> bool {
        let svc = format!("WireGuardTunnel${tunnel_name}");
        run_hidden("sc", &["query", &svc])
            .map(|out| {
                let s = String::from_utf8_lossy(&out.stdout);
                s.contains("RUNNING")
            })
            .unwrap_or(false)
    }

    pub fn connect(conf_path: &Path) -> SysResult<()> {
        let raw = std::fs::read_to_string(conf_path)?;
        let _ = parse_wireguard_conf(&raw)?;
        let exe = Self::find_wireguard_exe()
            .ok_or_else(|| SysError::NotFound("wireguard.exe not installed".into()))?;
        let exe_str = exe.to_string_lossy().to_string();
        let path_str = conf_path.to_string_lossy().to_string();
        let out = run_hidden(&exe_str, &["/installtunnelservice", &path_str])?;
        if out.status.success() {
            Ok(())
        } else {
            Err(SysError::Io(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }

    pub fn disconnect(tunnel_name: &str) -> SysResult<()> {
        let exe = Self::find_wireguard_exe()
            .ok_or_else(|| SysError::NotFound("wireguard.exe not installed".into()))?;
        let exe_str = exe.to_string_lossy().to_string();
        let out = run_hidden(&exe_str, &["/uninstalltunnelservice", tunnel_name])?;
        if out.status.success() {
            Ok(())
        } else {
            Err(SysError::Io(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_packet_build_and_compressed_response_parse() {
        let query = build_dns_query(0x4242, "example.com", DnsRecordType::A).unwrap();
        assert_eq!(&query[..2], &[0x42, 0x42]);
        assert_eq!(query[12], 7); // "example"

        // Construct valid DNS response pointing back to question name (0xC0 0x0C) with A record 93.184.216.34
        let mut resp = query.clone();
        resp[2] = 0x81;
        resp[3] = 0x80; // Response, NoError
        resp[6] = 0x00;
        resp[7] = 0x01; // ANCOUNT = 1
        resp.extend_from_slice(&[
            0xC0, 0x0C, // Pointer to offset 12
            0x00, 0x01, // TYPE A
            0x00, 0x01, // CLASS IN
            0x00, 0x00, 0x0E, 0x10, // TTL 3600
            0x00, 0x04, // RDLENGTH 4
            93, 184, 216, 34,
        ]);

        let parsed = parse_dns_response(&resp, Some(0x4242), 12).unwrap();
        assert_eq!(parsed.rcode, 0);
        assert_eq!(parsed.ips, vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))]);
    }

    #[test]
    fn wireguard_conf_parser_validates_keys_and_sections() {
        let conf = r#"
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 10.66.66.2/32
DNS = 1.1.1.1, 9.9.9.9
MTU = 1420

[Peer]
PublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = vpn.example.com:51820
PersistentKeepalive = 25
"#;
        let parsed = parse_wireguard_conf(conf).unwrap();
        assert_eq!(parsed.interface.addresses, vec!["10.66.66.2/32"]);
        assert_eq!(parsed.interface.mtu, Some(1420));
        assert_eq!(parsed.peers.len(), 1);
        assert_eq!(parsed.peers[0].endpoint.as_deref(), Some("vpn.example.com:51820"));

        let bad = "[Interface]\nPrivateKey = too_short\n";
        assert!(parse_wireguard_conf(bad).is_err());
    }

    #[test]
    fn netsh_dns_output_parses_dhcp_and_static() {
        assert_eq!(
            parse_netsh_dns_output("DNS servers configured through DHCP:  192.168.1.1"),
            SavedDnsConfig::Dhcp
        );
        assert_eq!(
            parse_netsh_dns_output("Statically Configured DNS Servers:    1.1.1.1\n                                      8.8.8.8"),
            SavedDnsConfig::Static(vec!["1.1.1.1".into(), "8.8.8.8".into()])
        );
    }
}
