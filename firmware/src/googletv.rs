//! Google TV (and Android TV) over the Android TV Remote protocol v2, the one Google's own
//! remote apps use: a one-time pairing on port 6467 (the TV
//! shows a code), then TLS connections on port 6466 that press keys and open app links.
//! Both ends identify themselves with certificates; the player's is made once with mbedtls
//! and kept in NVS (tv_cert/tv_key, DER). Messages are length-prefixed protobuf, built by
//! hand; the layouts follow the androidtvremote2 project's protocol files.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::os::fd::IntoRawFd;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use esp_idf_svc::mdns::{EspMdns, Interface, Protocol, QueryResult, Type};
use esp_idf_svc::sys::{self, EspError};
use esp_idf_svc::tls::{self, EspTls, X509};
use log::info;

pub const PAIRING_PORT: u16 = 6467;
pub const REMOTE_PORT: u16 = 6466;
const CLIENT_NAME: &str = "NFC Movie Player";
const FEATURES: u64 = 622; // Remote features: keys, power, volume, app links
const STATUS_OK: u64 = 200;
const KEY_POWER: u64 = 26;
const KEY_WAKEUP: u64 = 224;
const SHORT_PRESS: u64 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3); // Fails fast while the TV may be asleep
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(8);
const WAKE_WAIT: Duration = Duration::from_secs(15);

// ---- Protobuf

fn varint(mut n: u64, out: &mut Vec<u8>) {
    while n > 0x7F {
        out.push((n as u8 & 0x7F) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// An integer field.
fn int(number: u64, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    varint(number << 3, &mut out);
    varint(value, &mut out);
    out
}

/// A length-delimited field: a string, bytes or a nested message.
fn bytes(number: u64, value: impl AsRef<[u8]>) -> Vec<u8> {
    let value = value.as_ref();
    let mut out = Vec::new();
    varint(number << 3 | 2, &mut out);
    varint(value.len() as u64, &mut out);
    out.extend_from_slice(value);
    out
}

#[derive(Debug, Clone)]
enum Val {
    Int(u64),
    Bytes(Vec<u8>),
}

type Msg = BTreeMap<u64, Val>;

fn read_varint(data: &[u8], i: &mut usize) -> Result<u64> {
    let (mut n, mut shift) = (0u64, 0);
    loop {
        let b = *data.get(*i).ok_or_else(|| anyhow!("Unreadable message from the TV"))?;
        *i += 1;
        n |= ((b & 0x7F) as u64) << shift;
        shift += 7;
        if b & 0x80 == 0 || shift > 63 {
            return Ok(n);
        }
    }
}

/// A protobuf message as {field number: value}. Nested messages stay bytes.
fn decode(data: &[u8]) -> Result<Msg> {
    let (mut fields, mut i) = (Msg::new(), 0);
    while i < data.len() {
        let key = read_varint(data, &mut i)?;
        let value = match key & 7 {
            0 => Val::Int(read_varint(data, &mut i)?),
            2 => {
                let len = read_varint(data, &mut i)? as usize;
                let v = data.get(i..i + len).ok_or_else(|| anyhow!("Unreadable message from the TV"))?.to_vec();
                i += len;
                Val::Bytes(v)
            }
            1 => {
                i += 8;
                Val::Int(0)
            }
            5 => {
                i += 4;
                Val::Int(0)
            }
            _ => bail!("Unreadable message from the TV"),
        };
        fields.insert(key >> 3, value);
    }
    Ok(fields)
}

fn get_int(msg: &Msg, n: u64) -> Option<u64> {
    match msg.get(&n) {
        Some(Val::Int(v)) => Some(*v),
        _ => None,
    }
}

fn get_msg(msg: &Msg, n: u64) -> Msg {
    match msg.get(&n) {
        Some(Val::Bytes(b)) => decode(b).unwrap_or_default(),
        _ => Msg::new(),
    }
}

// ---- The player's certificate

/// The player's certificate and RSA private key (PKCS#1), both DER.
pub struct Identity {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
}

static IDENTITY: Mutex<Option<Arc<Identity>>> = Mutex::new(None);

pub fn identity() -> Option<Arc<Identity>> {
    IDENTITY.lock().unwrap().clone()
}

pub fn set_identity(identity: Identity) {
    *IDENTITY.lock().unwrap() = Some(Arc::new(identity));
}

unsafe extern "C" fn random(_: *mut c_void, out: *mut u8, len: usize) -> i32 {
    sys::esp_fill_random(out.cast(), len); // Hardware RNG (true random with the radio on)
    0
}

fn check(what: &str, ret: i32) -> Result<i32> {
    if ret < 0 {
        bail!("{what} failed (mbedtls {ret:#x})");
    }
    Ok(ret)
}

/// Makes a new RSA-2048 key and a self-signed certificate for it. Takes a few seconds.
pub fn make_identity() -> Result<Identity> {
    unsafe {
        let mut pk: sys::mbedtls_pk_context = std::mem::zeroed();
        let mut crt: sys::mbedtls_x509write_cert = std::mem::zeroed();
        sys::mbedtls_pk_init(&mut pk);
        sys::mbedtls_x509write_crt_init(&mut crt);
        let result = (|| -> Result<Identity> {
            check("key setup", sys::mbedtls_pk_setup(&mut pk, sys::mbedtls_pk_info_from_type(sys::mbedtls_pk_type_t_MBEDTLS_PK_RSA)))?;
            check("key generation", sys::mbedtls_rsa_gen_key(pk.private_pk_ctx.cast(), Some(random), std::ptr::null_mut(), 2048, 65537))?;
            let mut buf = vec![0u8; 4096];
            let n = check("key export", sys::mbedtls_pk_write_key_der(&mut pk, buf.as_mut_ptr(), buf.len()))? as usize;
            let key = buf[buf.len() - n..].to_vec(); // mbedtls writes at the end of the buffer

            sys::mbedtls_x509write_crt_set_version(&mut crt, sys::MBEDTLS_X509_CRT_VERSION_3 as i32);
            sys::mbedtls_x509write_crt_set_md_alg(&mut crt, sys::mbedtls_md_type_t_MBEDTLS_MD_SHA256);
            sys::mbedtls_x509write_crt_set_subject_key(&mut crt, &mut pk);
            sys::mbedtls_x509write_crt_set_issuer_key(&mut crt, &mut pk);
            let name = c"CN=NFCMP player,O=NFCMP";
            check("certificate name", sys::mbedtls_x509write_crt_set_subject_name(&mut crt, name.as_ptr()))?;
            check("certificate issuer", sys::mbedtls_x509write_crt_set_issuer_name(&mut crt, name.as_ptr()))?;
            let mut serial = [0u8; 8];
            sys::esp_fill_random(serial.as_mut_ptr().cast(), serial.len());
            serial[0] &= 0x7F; // A positive number
            serial[0] |= 0x01;
            check("certificate serial", sys::mbedtls_x509write_crt_set_serial_raw(&mut crt, serial.as_mut_ptr(), serial.len()))?;
            check("certificate dates", sys::mbedtls_x509write_crt_set_validity(&mut crt, c"20260101000000".as_ptr(), c"20491231235959".as_ptr()))?;
            let n = check("certificate", sys::mbedtls_x509write_crt_der(&mut crt, buf.as_mut_ptr(), buf.len(), Some(random), std::ptr::null_mut()))? as usize;
            let cert = buf[buf.len() - n..].to_vec();
            Ok(Identity { cert, key })
        })();
        sys::mbedtls_x509write_crt_free(&mut crt);
        sys::mbedtls_pk_free(&mut pk);
        result
    }
}

// ---- DER, for the RSA public keys hashed into the pairing secret

/// (tag, content start, content end) of the DER element at i.
fn der(data: &[u8], i: usize) -> Option<(u8, usize, usize)> {
    let tag = *data.get(i)?;
    let first = *data.get(i + 1)? as usize;
    let (len, start) = if first < 0x80 {
        (first, i + 2)
    } else {
        let n = first & 0x7F;
        let len = data.get(i + 2..i + 2 + n)?.iter().fold(0usize, |a, b| a << 8 | *b as usize);
        (len, i + 2 + n)
    };
    (start + len <= data.len()).then_some((tag, start, start + len))
}

/// The modulus and exponent of a certificate's RSA key, as unsigned big-endian bytes.
fn public_key(cert: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (_, i, _) = der(cert, 0)?; // Certificate
    let (_, mut i, _) = der(cert, i)?; // TBSCertificate
    if cert.get(i) == Some(&0xA0) {
        i = der(cert, i)?.2; // Version
    }
    for _ in 0..5 {
        i = der(cert, i)?.2; // Serial, signature algorithm, issuer, validity, subject
    }
    let (_, i, _) = der(cert, i)?; // SubjectPublicKeyInfo
    let i = der(cert, i)?.2; // Algorithm
    let (_, i, _) = der(cert, i)?; // BIT STRING
    let (_, i, _) = der(cert, i + 1)?; // RSAPublicKey, after the unused-bits byte
    let (_, ns, ne) = der(cert, i)?;
    let (_, es, ee) = der(cert, ne)?;
    let unsigned = |b: &[u8]| {
        let skip = b.iter().take_while(|&&x| x == 0).count().min(b.len().saturating_sub(1));
        b[skip..].to_vec()
    };
    Some((unsigned(&cert[ns..ne]), unsigned(&cert[es..ee])))
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    unsafe { sys::mbedtls_sha256(data.as_ptr(), data.len(), out.as_mut_ptr(), 0) };
    out
}

// ---- The TLS link

/// A socket esp-tls closes when the connection is dropped.
struct Fd(i32);

impl tls::Socket for Fd {
    fn handle(&self) -> i32 {
        self.0
    }
    fn release(&mut self) -> Result<(), EspError> {
        Ok(())
    }
}

/// A TLS connection to the TV carrying length-prefixed protobuf messages.
struct Link {
    tls: EspTls<Fd>,
    fd: i32,
}

// One thread uses a link at a time (the pairing waits in a Mutex between the app's requests).
unsafe impl Send for Link {}

impl Link {
    fn connect(ip: Ipv4Addr, port: u16, id: &Identity) -> Result<Link> {
        let started = Instant::now();
        let stream = TcpStream::connect_timeout(&SocketAddr::new(IpAddr::V4(ip), port), CONNECT_TIMEOUT)?;
        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
        stream.set_nodelay(true)?;
        let fd = stream.into_raw_fd();
        let mut tls = EspTls::adopt(Fd(fd))?;
        let config = tls::Config {
            client_cert: Some(X509::der(&id.cert)),
            client_key: Some(X509::der(&id.key)),
            skip_common_name: true,
            use_crt_bundle_attach: false, // The TV's certificate is self-signed (pairing checks it instead), so no public CAs
            timeout_ms: HANDSHAKE_TIMEOUT.as_millis() as u32,
            ..Default::default()
        };
        if let Err(e) = tls.negotiate(&ip.to_string(), &config) {
            let mut last = sys::esp_tls_error_handle_t::default();
            let mut code = 0;
            let mut flags = 0;
            unsafe {
                sys::esp_tls_get_error_handle(tls.context_handle(), &mut last);
                sys::esp_tls_get_and_clear_last_error(last, &mut code, &mut flags);
            }
            bail!("TLS handshake with the TV failed: {e} (mbedtls {:#x}, certificate flags {flags:#x})", -code);
        }
        let link = Link { tls, fd };
        link.set_timeout(READ_TIMEOUT);
        info!("Connected to the TV's port {port} in {} ms", started.elapsed().as_millis());
        Ok(link)
    }

    fn set_timeout(&self, d: Duration) {
        let tv = sys::timeval { tv_sec: d.as_secs() as _, tv_usec: d.subsec_micros() as _ };
        unsafe {
            sys::lwip_setsockopt(self.fd, sys::SOL_SOCKET as i32, sys::SO_RCVTIMEO as i32, (&tv as *const sys::timeval).cast(), std::mem::size_of::<sys::timeval>() as u32);
        }
    }

    /// True if data has arrived within ms.
    fn readable(&mut self, ms: u64) -> bool {
        if unsafe { sys::esp_tls_get_bytes_avail(self.tls.context_handle()) } > 0 {
            return true; // Already decrypted
        }
        let mut p = sys::pollfd { fd: self.fd, events: sys::POLLIN as _, revents: 0 };
        unsafe { sys::poll(&mut p, 1, ms as i32) > 0 }
    }

    fn send(&mut self, message: &[u8]) -> Result<()> {
        let mut out = Vec::with_capacity(message.len() + 2);
        varint(message.len() as u64, &mut out);
        out.extend_from_slice(message);
        self.tls.write_all(&out).map_err(|e| anyhow!("Couldn't send to the TV: {e}"))
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> Result<()> {
        let mut got = 0;
        while got < buf.len() {
            match self.tls.read(&mut buf[got..]) {
                Ok(0) => bail!("The TV closed the connection."),
                Ok(n) => got += n,
                Err(e) => bail!("Lost the connection to the TV: {e}"),
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Msg> {
        let (mut len, mut shift) = (0usize, 0);
        loop {
            let mut b = [0u8];
            self.read_exact(&mut b)?;
            len |= ((b[0] & 0x7F) as usize) << shift;
            shift += 7;
            if b[0] & 0x80 == 0 {
                break;
            }
            if shift > 28 {
                bail!("Unreadable message from the TV");
            }
        }
        let mut body = vec![0u8; len];
        self.read_exact(&mut body)?;
        decode(&body)
    }

    /// The TV's certificate (DER).
    fn peer_certificate(&self) -> Option<Vec<u8>> {
        unsafe {
            let ssl = sys::esp_tls_get_ssl_context(self.tls.context_handle()) as *const sys::mbedtls_ssl_context;
            let crt = sys::mbedtls_ssl_get_peer_cert(ssl);
            if ssl.is_null() || crt.is_null() || (*crt).raw.p.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts((*crt).raw.p, (*crt).raw.len).to_vec())
        }
    }
}

// ---- Pairing

/// Why finishing a pairing failed. A typo leaves the pairing open for another try.
pub enum PairError {
    Typo(String),
    Failed(String),
}

/// Pairs the player with the TV: start() makes the TV show a 6-character code, finish(code) sends it back.
pub struct Pairing {
    link: Link,
    id: Arc<Identity>,
}

impl Pairing {
    fn exchange(&mut self, body: Vec<u8>) -> Result<Msg> {
        let mut message = int(1, 2); // Protocol version 2
        message.extend(int(2, STATUS_OK));
        message.extend(body);
        self.link.send(&message)?;
        let reply = self.link.receive()?;
        let status = get_int(&reply, 2);
        if status != Some(STATUS_OK) {
            bail!("The TV turned down the pairing (status {}).", status.unwrap_or(0));
        }
        Ok(reply)
    }

    pub fn start(ip: Ipv4Addr, id: Arc<Identity>) -> Result<Pairing> {
        let link = Link::connect(ip, PAIRING_PORT, &id)?;
        let mut pairing = Pairing { link, id };
        let request = [bytes(1, "nfcmp"), bytes(2, CLIENT_NAME)].concat();
        pairing.exchange(bytes(10, request))?;
        let hex6 = [int(1, 3), int(2, 6)].concat(); // Encoding: hexadecimal, 6 symbols
        pairing.exchange(bytes(20, [bytes(1, &hex6), int(3, 1)].concat()))?; // Options: the player enters the code
        pairing.exchange(bytes(30, [bytes(1, &hex6), int(2, 1)].concat()))?; // Configuration; the TV now shows the code
        info!("📺 The TV is showing a pairing code.");
        Ok(pairing)
    }

    /// Sends the code shown on the TV. Consumes the pairing unless the code was mistyped.
    pub fn finish(mut self, code: &str) -> std::result::Result<(), (Option<Pairing>, PairError)> {
        let code = code.trim().to_uppercase();
        if code.len() != 6 || !code.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err((Some(self), PairError::Typo("The code is 6 letters and numbers, like 3F9A2C.".into())));
        }
        let mine = public_key(&self.id.cert);
        let theirs = self.link.peer_certificate().and_then(|c| public_key(&c));
        let (Some((n1, e1)), Some((n2, e2))) = (mine, theirs) else {
            return Err((None, PairError::Failed("Couldn't read the TV's certificate. Start again.".into())));
        };
        let mut input = [n1, e1, n2, e2].concat();
        let digits: Vec<u8> = (2..6).step_by(2).map(|i| u8::from_str_radix(&code[i..i + 2], 16).unwrap()).collect();
        input.extend(digits);
        let secret = sha256(&input);
        if secret[0] != u8::from_str_radix(&code[..2], 16).unwrap() {
            // The code's first byte checks the rest
            return Err((Some(self), PairError::Typo("That code doesn't match the one on the TV. Check it and try again.".into())));
        }
        self.exchange(bytes(40, bytes(1, secret))).map(|_| ()).map_err(|e| (None, PairError::Failed(e.to_string())))
    }
}

// ---- Remote control

/// A remote-control connection. Answers the TV's setup messages, then sends keys and app links.
pub struct Remote {
    link: Link,
    on: Option<bool>, // Whether the screen is on, once the TV says
}

impl Remote {
    pub fn connect(ip: Ipv4Addr, mac: Option<&str>, id: &Identity) -> Result<Remote> {
        let link = reach(ip, REMOTE_PORT, mac, id)?;
        let mut remote = Remote { link, on: None };
        loop {
            let message = remote.link.receive()?;
            if remote.handle(&message)? {
                break;
            }
        }
        remote.pump(Duration::from_millis(1500), true)?;
        Ok(remote)
    }

    /// Answers one message from the TV. Returns true once the TV says the connection is active.
    fn handle(&mut self, message: &Msg) -> Result<bool> {
        if message.contains_key(&1) {
            // Configure: answer with what this remote does
            let device = [bytes(1, CLIENT_NAME), bytes(2, "NFCMP"), int(3, 1), bytes(4, "1"), bytes(5, "nfcmp"), bytes(6, "1.0")].concat();
            self.link.send(&bytes(1, [int(1, FEATURES), bytes(2, device)].concat()))?;
        } else if message.contains_key(&2) {
            // Set active
            self.link.send(&bytes(2, int(1, FEATURES)))?;
            return Ok(true);
        } else if message.contains_key(&8) {
            // Ping
            let n = get_int(&get_msg(message, 8), 1).unwrap_or(0);
            self.link.send(&bytes(9, int(1, n)))?;
        } else if message.contains_key(&40) {
            // Power state
            self.on = Some(get_int(&get_msg(message, 40), 1).unwrap_or(0) != 0);
        }
        Ok(false)
    }

    /// Answers the TV's messages (pings, power state) for up to `wait`.
    pub fn pump(&mut self, wait: Duration, until_power_known: bool) -> Result<()> {
        let deadline = Instant::now() + wait;
        loop {
            if until_power_known && self.on.is_some() {
                return Ok(());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            if self.link.readable(left.as_millis().min(300) as u64) {
                let message = self.link.receive()?;
                self.handle(&message)?;
            }
        }
    }

    pub fn press(&mut self, key: u64) -> Result<()> {
        self.link.send(&bytes(10, [int(1, key), int(2, SHORT_PRESS)].concat()))
    }

    /// Wakes the TV. Returns true if it was off.
    pub fn turn_on(&mut self) -> Result<bool> {
        if self.on == Some(true) {
            return Ok(false);
        }
        // Power toggles, so only when the TV said it's off
        self.press(if self.on == Some(false) { KEY_POWER } else { KEY_WAKEUP })?;
        Ok(true)
    }

    pub fn open_link(&mut self, link: &str) -> Result<()> {
        self.link.send(&bytes(90, bytes(1, link)))
    }
}

/// Connects to the TV. If it doesn't answer and its address is known, wakes its network with
/// Wake-on-LAN and keeps trying for a while: the TV's network sleeps soon after the screen goes off.
fn reach(ip: Ipv4Addr, port: u16, mac: Option<&str>, id: &Identity) -> Result<Link> {
    let first = match Link::connect(ip, port, id) {
        Ok(link) => return Ok(link),
        Err(e) => e,
    };
    let unreachable = |e: anyhow::Error| anyhow!("Couldn't reach the TV at {ip}. Is it plugged in and on the same Wi-Fi? ({e})");
    let Some(mac) = mac else { return Err(unreachable(first)) };
    info!("The TV's network is asleep; waking it...");
    let deadline = Instant::now() + WAKE_WAIT;
    loop {
        wake_on_lan(ip, mac);
        std::thread::sleep(Duration::from_millis(1500));
        match Link::connect(ip, port, id) {
            Ok(link) => return Ok(link),
            Err(e) if Instant::now() >= deadline => return Err(unreachable(e)),
            Err(_) => {}
        }
    }
}

/// Turns the TV on (if it's off).
pub fn wake(ip: Ipv4Addr, mac: Option<&str>, id: &Identity) -> Result<()> {
    let mut remote = Remote::connect(ip, mac, id)?;
    if remote.turn_on()? {
        remote.pump(Duration::from_secs(3), false)?; // Wait for the TV to wake up
    }
    Ok(())
}

/// Turns the TV on and opens an app link: a web URL the app handles, or the app's own scheme.
pub fn open_link(ip: Ipv4Addr, link: &str, mac: Option<&str>, id: &Identity) -> Result<()> {
    let mut remote = Remote::connect(ip, mac, id)?;
    if remote.turn_on()? {
        remote.pump(Duration::from_secs(3), false)?;
    }
    remote.open_link(link)?;
    remote.pump(Duration::from_secs(1), false)?; // Give the TV a moment before hanging up
    Ok(())
}

/// Wakes a TV whose network is asleep. The TV advertises its Bluetooth address; its Wi-Fi
/// address is one less on the TCL TV, so magic packets go to that, the address and two less.
pub fn wake_on_lan(ip: Ipv4Addr, mac: &str) {
    let Ok(base) = u64::from_str_radix(&mac.replace([':', '-'], ""), 16) else { return };
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return };
    let _ = sock.set_broadcast(true);
    let o = ip.octets();
    let targets = [Ipv4Addr::BROADCAST, Ipv4Addr::new(o[0], o[1], o[2], 255)]; // The /24 guess covers routers that drop the first
    for n in [base.wrapping_sub(1), base, base.wrapping_sub(2)] {
        let mut packet = vec![0xFF; 6];
        for _ in 0..16 {
            packet.extend_from_slice(&n.to_be_bytes()[2..]);
        }
        for target in targets {
            let _ = sock.send_to(&packet, (target, 9));
        }
    }
}

// ---- Finding TVs

/// A Google TV that answered on the network.
pub struct Found {
    pub name: String,
    pub ip: Ipv4Addr,
    pub mac: Option<String>, // Its Bluetooth address, from the mDNS TXT record (bt=)
}

/// Every Google TV that answers an mDNS query for the remote service.
pub fn discover_all(mdns: &EspMdns, timeout: Duration) -> Vec<Found> {
    let blank = || QueryResult { instance_name: None, hostname: None, port: 0, txt: vec![], addr: vec![], interface: Interface::STA, ip_protocol: Protocol::V4 };
    let mut results: Vec<QueryResult> = (0..8).map(|_| blank()).collect();
    let n = match mdns.query(None, Some("_androidtvremote2"), Some("_tcp"), Type::PTR, timeout, results.len(), &mut results) {
        Ok(n) => n,
        Err(e) => {
            info!("mDNS query failed: {e}");
            0
        }
    };
    let mut found: Vec<Found> = Vec::new();
    for r in &results[..n.min(results.len())] {
        let mut ip = r.addr.iter().find_map(|a| match a {
            IpAddr::V4(v4) => Some(*v4),
            _ => None,
        });
        if ip.is_none() {
            if let Some(host) = &r.hostname {
                ip = mdns.query_a(host, Duration::from_secs(2)).ok();
            }
        }
        let Some(ip) = ip else { continue };
        if found.iter().any(|f| f.ip == ip) {
            continue;
        }
        found.push(Found {
            name: r.instance_name.clone().unwrap_or_else(|| "Google TV".into()),
            ip,
            mac: r.txt.iter().find(|(k, _)| k == "bt").map(|(_, v)| v.clone()).filter(|v| !v.is_empty()),
        });
    }
    found
}
