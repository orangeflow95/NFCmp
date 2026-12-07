//! Personal media servers, Jellyfin or Plex: finding them on the
//! network, signing in, searching the library for the app, and reading what the TV is
//! playing for learn mode. The Plex parts follow Plex's public APIs but haven't been tested
//! on a real server.

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{bail, Result};
use esp_idf_svc::http::Method;
use log::{info, warn};
use serde_json::{json, Value};

use crate::config;
use crate::http;
use crate::settings::Settings;
use crate::tv;
use crate::web::quote;

pub const SERVERS: &[(&str, &str)] = &[("jellyfin", "Jellyfin"), ("plex", "Plex")];
pub const SERVER_KEYS: &[&str] = &["media_server", "server_url", "server_user", "server_password", "server_token"];
const PRODUCT: &str = "NFC Movie Player";
const TIMEOUT: Duration = Duration::from_secs(10);

static PROBLEM: Mutex<Option<String>> = Mutex::new(None); // Why the sign-in failed, if it did
static BROADCAST: OnceLock<Ipv4Addr> = OnceLock::new();

pub fn problem() -> Option<String> {
    PROBLEM.lock().unwrap().clone()
}

pub fn set_broadcast(ip: Ipv4Addr, mask: Ipv4Addr) {
    let _ = BROADCAST.set(Ipv4Addr::from(u32::from(ip) | !u32::from(mask)));
}

pub fn kind_name(kind: &str) -> &'static str {
    SERVERS.iter().find(|(k, _)| *k == kind).map(|(_, n)| *n).unwrap_or("media server")
}

/// The player's Wi-Fi MAC, so Jellyfin sees the same device each time.
fn device_id() -> String {
    let mut mac = [0u8; 6];
    unsafe { esp_idf_svc::sys::esp_efuse_mac_get_default(mac.as_mut_ptr()) };
    mac.iter().map(|b| format!("{b:02x}")).collect()
}

/// The server's kind, address and token, read so the settings lock isn't held over the network.
#[derive(Clone)]
pub struct Server {
    pub kind: String,
    pub url: String,
    pub token: String,
}

/// The signed-in server, or None.
pub fn signed_in(s: &Settings) -> Option<Server> {
    let kind = s.get("media_server").filter(|k| SERVERS.iter().any(|(id, _)| id == k))?;
    Some(Server { kind: kind.into(), url: s.get("server_url")?.into(), token: s.get("server_token")?.into() })
}

fn jellyfin(server: &Server, path: &str) -> Result<Value> {
    let auth = format!("MediaBrowser Token=\"{}\"", server.token);
    let reply = http::get(&format!("{}{path}", server.url), &[("Authorization", &auth)], TIMEOUT)?;
    if reply.status >= 400 {
        bail!("Jellyfin answered {}", reply.status);
    }
    reply.json()
}

/// Broadcasts a discovery message. The first answer and its sender, or None.
fn ask_network(message: &[u8], port: u16) -> Option<(String, Ipv4Addr)> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_broadcast(true).ok()?;
    sock.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    // The subnet's broadcast address: 255.255.255.255 didn't reach the server in testing
    let target = *BROADCAST.get().unwrap_or(&Ipv4Addr::BROADCAST);
    sock.send_to(message, (target, port)).ok()?;
    let mut buf = [0u8; 1024];
    let (n, from) = sock.recv_from(&mut buf).ok()?;
    let std::net::IpAddr::V4(ip) = from.ip() else { return None };
    Some((String::from_utf8_lossy(&buf[..n]).into_owned(), ip))
}

/// Finds a Jellyfin or Plex server on the network. Its base URL, or None.
pub fn discover(kind: &str) -> Option<String> {
    if kind == "jellyfin" {
        let (reply, _) = ask_network(b"Who is JellyfinServer?", 7359)?;
        let v: Value = serde_json::from_str(&reply).ok()?;
        return Some(v["Address"].as_str()?.trim_end_matches('/').to_string());
    }
    let (reply, ip) = ask_network(b"M-SEARCH * HTTP/1.1\r\n\r\n", 32414)?; // Plex "GDM"
    let port = reply
        .split("\r\n")
        .find_map(|l| l.to_lowercase().starts_with("port:").then(|| l[5..].trim().to_string()))
        .unwrap_or_else(|| "32400".into());
    Some(format!("http://{ip}:{port}"))
}

/// Why sign-in failed: the user's mistake (Err(Wrong)) or the network.
enum SignIn {
    Wrong(String),
    Unreachable(String),
}

fn jellyfin_login(url: &str, user: &str, password: &str) -> Result<String, SignIn> {
    let auth = format!("MediaBrowser Client=\"{PRODUCT}\", Device=\"ESP32\", DeviceId=\"{}\", Version=\"1.0\"", device_id());
    let body = json!({"Username": user, "Pw": password}).to_string();
    let reply = http::request(Method::Post, &format!("{url}/Users/AuthenticateByName"), &[("Authorization", &auth), ("Content-Type", "application/json")], body.as_bytes(), TIMEOUT)
        .map_err(|e| SignIn::Unreachable(e.to_string()))?;
    match reply.status {
        200 => reply.json().ok().and_then(|v| v["AccessToken"].as_str().map(String::from)).ok_or(SignIn::Unreachable("unreadable reply".into())),
        401 => Err(SignIn::Wrong("wrong username or password".into())),
        n => Err(SignIn::Wrong(format!("the server answered {n}"))),
    }
}

fn plex_login(user: &str, password: &str) -> Result<String, SignIn> {
    let id = device_id();
    let body = format!("login={}&password={}&rememberMe=true", quote(user), quote(password));
    let headers = [("X-Plex-Client-Identifier", id.as_str()), ("X-Plex-Product", PRODUCT), ("Accept", "application/json"), ("Content-Type", "application/x-www-form-urlencoded")];
    let reply = http::request(Method::Post, "https://plex.tv/api/v2/users/signin", &headers, body.as_bytes(), TIMEOUT).map_err(|e| SignIn::Unreachable(e.to_string()))?;
    match reply.status {
        200 | 201 => reply.json().ok().and_then(|v| v["authToken"].as_str().map(String::from)).ok_or(SignIn::Unreachable("unreadable reply".into())),
        401 => Err(SignIn::Wrong("wrong email/username or password".into())),
        n => Err(SignIn::Wrong(format!("plex.tv answered {n}"))),
    }
}

/// Finds the media server and signs in, if that hasn't happened yet. Setup mode can't, because
/// the player isn't on the home Wi-Fi then. Records a problem for the app, or clears it.
pub fn set_up(settings: &Arc<Mutex<Settings>>) {
    let problem = set_up_inner(settings);
    if let Some(p) = &problem {
        warn!("⚠️ {p}");
    }
    *PROBLEM.lock().unwrap() = problem;
}

fn set_up_inner(settings: &Arc<Mutex<Settings>>) -> Option<String> {
    let (kind, url, user, password, token) = {
        let s = settings.lock().unwrap();
        let kind = s.get("media_server").filter(|k| SERVERS.iter().any(|(id, _)| id == k))?.to_string();
        let get = |k| s.get(k).map(String::from);
        (kind, get("server_url"), get("server_user").unwrap_or_default(), get("server_password"), get("server_token"))
    };
    let name = kind_name(&kind);
    let url = match url {
        Some(url) => url,
        None => {
            info!("Looking for the {name} server...");
            let Some(url) = discover(&kind) else {
                return Some(format!("Couldn't find a {name} server on the Wi-Fi. Enter its address in settings."));
            };
            info!("Found {name} at {url}.");
            let mut s = settings.lock().unwrap();
            s.set("server_url", url.as_str());
            let _ = s.save();
            url
        }
    };
    if token.is_some() {
        return None;
    }
    let Some(password) = password else { return Some(format!("Enter your {name} sign-in in settings.")) };
    info!("Signing in to {name}...");
    let token = match if kind == "jellyfin" { jellyfin_login(&url, &user, &password) } else { plex_login(&user, &password) } {
        Ok(token) => token,
        Err(SignIn::Wrong(e)) => return Some(format!("Couldn't sign in to {name}: {e}.")),
        Err(SignIn::Unreachable(e)) => return Some(format!("Couldn't reach {name} to sign in ({e}). It will try again on the next restart.")),
    };
    let mut s = settings.lock().unwrap();
    s.set("server_token", token);
    s.remove("server_password"); // Only the token is kept
    let _ = s.save();
    info!("Signed in to {name}.");
    None
}

/// The /library JSON for the app: the media server's movies and shows matching text, each
/// with the server's item ID and, when the server knows it, the TMDB ID.
pub fn library(settings: &Arc<Mutex<Settings>>, text: &str) -> Value {
    let (kind, server) = {
        let s = settings.lock().unwrap();
        (s.get("media_server").map(String::from), signed_in(&s))
    };
    let Some(server) = server.filter(|s| s.kind == "jellyfin") else {
        return json!({"server": null, "items": []}); // Plex search isn't built yet
    };
    if text.trim().is_empty() {
        return json!({"server": kind, "items": []});
    }
    let path = format!("/Items?searchTerm={}&IncludeItemTypes=Movie,Series&Recursive=true&Fields=ProviderIds&Limit=20", quote(text));
    match jellyfin(&server, &path) {
        Ok(v) => {
            let items: Vec<Value> = v["Items"]
                .as_array()
                .map(|a| a.as_slice())
                .unwrap_or_default()
                .iter()
                .map(|item| {
                    let id = item["Id"].as_str().unwrap_or("");
                    json!({
                        "id": id,
                        "title": item["Name"].as_str().unwrap_or("Untitled"),
                        "year": item["ProductionYear"],
                        "kind": if item["Type"] == "Series" { "tv" } else { "movie" },
                        "tmdb": item["ProviderIds"]["Tmdb"],
                        "poster": format!("{}/Items/{id}/Images/Primary?maxHeight=300", server.url),
                    })
                })
                .collect();
            json!({"server": kind, "items": items})
        }
        Err(e) => json!({"server": kind, "items": [], "error": e.to_string()}),
    }
}

/// A cards.json entry for what the TV is playing from the media server, or None.
pub fn now_playing(server: &Server, tv_kind: &str, tv_ip: &str) -> Result<Option<Value>> {
    if server.kind == "plex" {
        return plex_now_playing(server, tv_kind);
    }
    let sessions = jellyfin(server, "/Sessions?activeWithinSeconds=600")?;
    for session in sessions.as_array().map(|a| a.as_slice()).unwrap_or_default() {
        let item = &session["NowPlayingItem"];
        // The TV's Jellyfin app: same address as the TV, or the TV app's client name
        let on_tv = session["RemoteEndPoint"] == tv_ip || session["Client"] == config::jellyfin_client(tv_kind);
        if item.is_object() && on_tv {
            return Ok(Some(json!({"id": item["Id"], "title": item["Name"].as_str().unwrap_or("Unknown Movie"), "type": item["Type"]})));
        }
    }
    Ok(None)
}

fn plex_now_playing(server: &Server, tv_kind: &str) -> Result<Option<Value>> {
    let reply = http::get(&format!("{}/status/sessions", server.url), &[("X-Plex-Token", &server.token), ("Accept", "application/json")], TIMEOUT)?;
    let v = reply.json()?;
    for item in v["MediaContainer"]["Metadata"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
        let product = item["Player"]["product"].as_str().unwrap_or("");
        let kind = item["type"].as_str().unwrap_or("");
        if product.contains(config::plex_product(tv_kind)) && matches!(kind, "movie" | "episode") {
            let mut title = item["title"].as_str().unwrap_or("Unknown Movie").to_string();
            if let Some(show) = item["grandparentTitle"].as_str() {
                title = format!("{show}: {title}");
            }
            return Ok(Some(json!({"app": config::PLEX_APP_ID, "id": item["ratingKey"], "title": title, "media_type": kind})));
        }
    }
    Ok(None)
}

pub fn tv_target(s: &Settings) -> (String, String) {
    (tv::kind(s).unwrap_or("").to_string(), s.get("tv_ip").unwrap_or("").to_string())
}
