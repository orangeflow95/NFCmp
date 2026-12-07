//! The JSON API the NFCMP app uses to finish setting up the player once it's on the home
//! Wi-Fi: choose the TV, pair a Google TV, test the TV. GETs or
//! form-encoded POSTs, JSON replies. Like the status page, there's no sign-in.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use esp_idf_svc::http::server::EspHttpServer;
use esp_idf_svc::http::Method;
use log::{info, warn};
use serde_json::{json, Value};

use crate::googletv::{self, PairError, Pairing};
use crate::settings::Settings;
use crate::{config, servers, tv, web, VERSION};

type Shared = Arc<Mutex<Settings>>;

/// A Google TV showing a code, and when to give up on it.
static PAIRING: Mutex<Option<(Pairing, Instant)>> = Mutex::new(None);

pub fn cancel_pairing() {
    PAIRING.lock().unwrap().take();
}

/// Ends a pairing nobody finished. Called from the main loop.
pub fn tick() {
    let mut p = PAIRING.lock().unwrap();
    if p.as_ref().is_some_and(|(_, deadline)| Instant::now() >= *deadline) {
        p.take();
        info!("Pairing timed out.");
    }
}

/// The home Wi-Fi's name and signal at the player, for spotting a weak connection.
fn wifi() -> Value {
    let mut ap: esp_idf_svc::sys::wifi_ap_record_t = unsafe { std::mem::zeroed() };
    if unsafe { esp_idf_svc::sys::esp_wifi_sta_get_ap_info(&mut ap) } != 0 {
        return Value::Null;
    }
    let len = ap.ssid.iter().position(|&b| b == 0).unwrap_or(ap.ssid.len());
    json!({"ssid": String::from_utf8_lossy(&ap.ssid[..len]), "rssi": ap.rssi})
}

/// Everything the app's setup screens show.
pub fn status(s: &Settings) -> Value {
    let kind = tv::kind(s);
    let ready = !tv::needs_identity(s) || googletv::identity().is_some();
    let mut kinds: Vec<Value> = tv::KINDS.iter().map(|(k, n)| json!({"id": k, "name": n, "available": true})).collect();
    kinds.extend(tv::COMING_SOON.iter().map(|(k, n)| json!({"id": k, "name": n, "available": false})));
    let server = s.get("media_server").filter(|k| matches!(*k, "jellyfin" | "plex"));
    json!({
        "version": VERSION,
        "wifi": wifi(),
        "tv": {
            "kind": kind,
            "name": s.get("tv_name").filter(|_| kind.is_some()).unwrap_or(tv::kind_name(kind)),
            "ip": s.get("tv_ip"),
            "paired": if kind == Some("googletv") { Some(s.flag("tv_paired")) } else { None },
            "pairingReady": ready, // False while the Google TV certificate is still being made
            "pairing": PAIRING.lock().unwrap().is_some(),
            "problem": tv::problem(s),
        },
        "tvKinds": kinds,
        "server": {
            "kind": server,
            "url": s.get("server_url"),
            "user": s.get("server_user"),
            "signedIn": servers::signed_in(s).is_some(),
            "problem": servers::problem(),
        },
    })
}

/// kind=roku|googletv, ip=<address> (blank: find it), name=<the TV's own name, from /api/tvs>.
fn set_tv(settings: &Shared, form: &std::collections::HashMap<String, String>) -> Result<Value> {
    let field = |k: &str| form.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
    let kind = field("kind");
    if !tv::KINDS.iter().any(|(k, _)| *k == kind) {
        return Ok(json!({"error": "That TV isn't supported yet."}));
    }
    let typed = field("ip");
    let mut mac = None;
    let ip: Ipv4Addr = if typed.is_empty() {
        match tv::discover(&kind) {
            Some((ip, found_mac)) => {
                mac = found_mac;
                ip
            }
            None => return Ok(json!({"error": format!("Couldn't find a {} on this Wi-Fi. Make sure it's on, or enter its IP address.", tv::kind_name(Some(&kind)))})),
        }
    } else {
        match typed.parse() {
            Ok(ip) => ip,
            Err(_) => return Ok(json!({"error": "That isn't an IP address. It looks like 192.168.1.20."})),
        }
    };
    if kind == "googletv" && mac.is_none() {
        mac = tv::mac_of(ip); // For waking it from deep sleep later
    }
    let mut s = settings.lock().unwrap();
    if Some(kind.as_str()) != s.get("tv") || Some(ip.to_string().as_str()) != s.get("tv_ip") {
        s.remove("tv_paired"); // A different TV: pair again
        s.remove("tv_mac");
        cancel_pairing();
    }
    s.set("tv", kind.as_str());
    s.set("tv_ip", ip.to_string());
    let name: String = field("name").chars().take(60).collect();
    s.set("tv_name", if name.is_empty() { tv::kind_name(Some(&kind)).to_string() } else { name });
    if let Some(mac) = mac {
        s.set("tv_mac", mac);
    }
    s.save()?;
    info!("📺 TV set to {} at {ip}.", tv::kind_name(Some(&kind)));
    Ok(status(&s))
}

fn start_pairing(settings: &Shared) -> Value {
    let (ip, kind) = {
        let s = settings.lock().unwrap();
        (s.get("tv_ip").and_then(|ip| ip.parse::<Ipv4Addr>().ok()), tv::kind(&s))
    };
    let (Some(ip), Some("googletv")) = (ip, kind) else { return json!({"error": "Choose your Google TV first."}) };
    let Some(id) = googletv::identity() else {
        return json!({"error": "The player is still getting ready for Google TV. The first time takes a minute.", "notReady": true});
    };
    cancel_pairing();
    match Pairing::start(ip, id) {
        Ok(pairing) => {
            *PAIRING.lock().unwrap() = Some((pairing, Instant::now() + config::PAIR_TIMEOUT));
            json!({"ok": true})
        }
        Err(e) => {
            warn!("Pairing: {e:#}");
            if e.to_string().contains("turned down") {
                json!({"error": e.to_string()})
            } else {
                json!({"error": format!("Couldn't reach the TV at {ip}. Make sure it's on and on the same Wi-Fi."), "detail": format!("{e:#}")})
            }
        }
    }
}

fn finish_pairing(settings: &Shared, code: &str) -> Result<Value> {
    let Some((pairing, deadline)) = PAIRING.lock().unwrap().take() else {
        return Ok(json!({"error": "The code ran out. Start pairing again."}));
    };
    match pairing.finish(code) {
        Ok(()) => {}
        Err((still_open, PairError::Typo(message))) => {
            if let Some(p) = still_open {
                *PAIRING.lock().unwrap() = Some((p, deadline)); // The TV still shows the code
            }
            return Ok(json!({"error": message}));
        }
        Err((_, PairError::Failed(message))) => {
            warn!("Pairing: {message}");
            return Ok(json!({"error": "The TV stopped pairing. Start again."}));
        }
    }
    let ip = settings.lock().unwrap().get("tv_ip").and_then(|ip| ip.parse().ok());
    let mac = if settings.lock().unwrap().get("tv_mac").is_none() { ip.and_then(tv::mac_of) } else { None }; // The TV is surely awake now
    let mut s = settings.lock().unwrap();
    s.set("tv_paired", true);
    if let Some(mac) = mac {
        s.set("tv_mac", mac);
    }
    s.save()?;
    info!("📺 Paired with the Google TV.");
    Ok(json!({"ok": true}))
}

/// kind=jellyfin|plex|(blank for none), url (blank: find it), user, password (blank keeps the sign-in).
fn set_server(settings: &Shared, form: &std::collections::HashMap<String, String>) -> Result<Value> {
    let field = |k: &str| form.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
    let kind = field("kind");
    if !servers::SERVERS.iter().any(|(k, _)| *k == kind) {
        let mut s = settings.lock().unwrap();
        for key in servers::SERVER_KEYS {
            s.remove(key);
        }
        s.save()?;
        servers::set_up(settings); // Clears the problem
        return Ok(status(&s));
    }
    let name = servers::kind_name(&kind);
    let mut url = field("url").trim_end_matches('/').to_string();
    if !url.is_empty() && !url.starts_with("http") {
        url = format!("http://{url}");
    }
    let user = field("user");
    let password = form.get("password").cloned().unwrap_or_default(); // Passwords keep their spaces
    if user.is_empty() {
        return Ok(json!({"error": format!("Enter your {name} username.")}));
    }
    {
        let mut s = settings.lock().unwrap();
        let changed = Some(kind.as_str()) != s.get("media_server") || Some(user.as_str()) != s.get("server_user") || (!url.is_empty() && Some(url.as_str()) != s.get("server_url"));
        if !password.is_empty() || changed {
            if password.is_empty() {
                return Ok(json!({"error": format!("Enter your {name} password.")}));
            }
            s.remove("server_token"); // Sign in again
            s.set("server_password", password);
        }
        if Some(kind.as_str()) != s.get("media_server") || !url.is_empty() {
            s.set("server_url", url); // Blank: find it on the network
        }
        s.set("media_server", kind.as_str());
        s.set("server_user", user);
        s.save()?;
    }
    servers::set_up(settings);
    Ok(status(&settings.lock().unwrap()))
}

/// Adds the /api/ handlers (except /api/wifi, which main.rs owns).
pub fn register(server: &mut EspHttpServer<'static>, settings: Shared) -> Result<()> {
    let s = settings.clone();
    server.fn_handler("/api/status", Method::Get, move |req| web::send_json(req, &status(&s.lock().unwrap())))?;
    server.fn_handler("/api/tvs", Method::Get, |req| web::send_json(req, &json!({"tvs": tv::discover_all()})))?;
    let s = settings.clone();
    server.fn_handler("/api/tv", Method::Post, move |mut req| {
        let form = web::form(&mut req)?;
        let reply = set_tv(&s, &form).unwrap_or_else(|e| json!({"error": e.to_string()}));
        web::send_json(req, &reply)
    })?;
    let s = settings.clone();
    server.fn_handler("/api/tv/test", Method::Post, move |req| {
        let target = tv::target(&s.lock().unwrap());
        let reply = match target.and_then(|t| tv::wake(&t)) {
            Ok(()) => json!({"ok": true}),
            Err(e) => json!({"error": e.to_string()}),
        };
        web::send_json(req, &reply)
    })?;
    let s = settings.clone();
    server.fn_handler("/api/pair/start", Method::Post, move |req| web::send_json(req, &start_pairing(&s)))?;
    let s = settings.clone();
    server.fn_handler("/api/pair/finish", Method::Post, move |mut req| {
        let form = web::form(&mut req)?;
        let reply = finish_pairing(&s, form.get("code").map(String::as_str).unwrap_or("")).unwrap_or_else(|e| json!({"error": e.to_string()}));
        web::send_json(req, &reply)
    })?;
    let s = settings.clone();
    server.fn_handler("/api/server", Method::Post, move |mut req| {
        let form = web::form(&mut req)?;
        let reply = set_server(&s, &form).unwrap_or_else(|e| json!({"error": e.to_string()}));
        web::send_json(req, &reply)
    })?;
    let s = settings.clone();
    server.fn_handler("/library", Method::Get, move |mut req| {
        let form = web::form(&mut req)?;
        web::send_json(req, &servers::library(&s, form.get("q").map(String::as_str).unwrap_or("")))
    })?;
    server.fn_handler("/api/pair/cancel", Method::Post, |req| {
        cancel_pairing();
        web::send_json(req, &json!({"ok": true}))
    })?;
    Ok(())
}

/// Makes the Google TV certificate in the background if it might be needed and isn't saved yet.
pub fn ensure_identity(settings: Shared) {
    {
        let s = settings.lock().unwrap();
        if let (Some(cert), Some(key)) = (s.load_blob("tv_cert"), s.load_blob("tv_key")) {
            googletv::set_identity(googletv::Identity { cert, key });
            return;
        }
        if !tv::needs_identity(&s) {
            return;
        }
    }
    let spawned = std::thread::Builder::new().stack_size(24576).spawn(move || {
        info!("Making the player's Google TV certificate...");
        let started = Instant::now();
        match googletv::make_identity() {
            Ok(id) => {
                let mut s = settings.lock().unwrap();
                // The key first: a certificate without its key would never be used
                if s.save_blob("tv_key", &id.key).and_then(|_| s.save_blob("tv_cert", &id.cert)).is_ok() {
                    info!("Google TV certificate ready in {} s.", started.elapsed().as_secs());
                    googletv::set_identity(id);
                }
            }
            Err(e) => warn!("Couldn't make the Google TV certificate: {e:#}"),
        }
    });
    if let Err(e) = spawned {
        warn!("{e}");
    }
}
