//! Roku TVs and players over Roku's External Control Protocol:
//! plain HTTP on port 8060, found with SSDP.

use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use esp_idf_svc::http::Method;

use crate::http;

fn post(ip: Ipv4Addr, path: &str) -> Result<()> {
    let reply = http::request(Method::Post, &format!("http://{ip}:8060/{path}"), &[], &[], Duration::from_secs(5))?;
    if reply.status >= 400 {
        bail!("The Roku answered {} to {path}", reply.status);
    }
    Ok(())
}

pub fn wake(ip: Ipv4Addr) -> Result<()> {
    post(ip, "keypress/PowerOn")?;
    std::thread::sleep(Duration::from_secs(3)); // Wait for the TV to wake up
    Ok(())
}

/// Turns the TV on and deep links the app straight into the title.
pub fn play(ip: Ipv4Addr, app_id: &str, content_id: &str, media_type: &str) -> Result<()> {
    wake(ip)?;
    post(ip, &format!("launch/{app_id}?contentId={}&mediaType={media_type}", crate::web::quote(content_id)))
}

/// The name the Roku was given ("Living Room Roku"), or None.
fn name(ip: Ipv4Addr) -> Option<String> {
    let reply = http::get(&format!("http://{ip}:8060/query/device-info"), &[], Duration::from_secs(3)).ok()?;
    let info = String::from_utf8_lossy(&reply.body);
    for tag in ["user-device-name", "friendly-device-name", "friendly-model-name"] {
        let open = format!("<{tag}>");
        let Some(start) = info.find(&open) else { continue };
        let rest = &info[start + open.len()..];
        let name = rest[..rest.find('<').unwrap_or(rest.len())].trim();
        if !name.is_empty() {
            return Some(name.replace("&amp;", "&").replace("&apos;", "'"));
        }
    }
    None
}

/// Every Roku that answers SSDP: (name, ip). Names cost one request per Roku.
pub fn discover_all(timeout: Duration, names: bool) -> Vec<(String, Ipv4Addr)> {
    let mut ips: Vec<Ipv4Addr> = Vec::new();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        let search = b"M-SEARCH * HTTP/1.1\r\nHost: 239.255.255.250:1900\r\nMan: \"ssdp:discover\"\r\nST: roku:ecp\r\n\r\n";
        for _ in 0..2 {
            let _ = sock.send_to(search, ("239.255.255.250", 1900)); // UDP can drop one, so ask twice
        }
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 1024];
        while let Some(left) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
            let _ = sock.set_read_timeout(Some(left));
            let Ok((n, _)) = sock.recv_from(&mut buf) else { break };
            for line in String::from_utf8_lossy(&buf[..n]).split("\r\n") {
                // LOCATION: http://192.168.1.20:8060/
                if line.to_lowercase().starts_with("location:") {
                    let host = line.split("//").nth(1).unwrap_or("").split([':', '/']).next().unwrap_or("");
                    if let Ok(ip) = host.parse() {
                        if !ips.contains(&ip) {
                            ips.push(ip);
                        }
                    }
                }
            }
        }
    }
    ips.into_iter().map(|ip| ((if names { name(ip) } else { None }).unwrap_or_else(|| "Roku".into()), ip)).collect()
}
