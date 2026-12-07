//! Wi-Fi setup mode. The player opens its own open network,
//! "NFC Movie Player", at 192.168.4.1. The NFCMP app joins it and uses:
//!   GET  /api/setup       {setup, version, networks: [{ssid, rssi, secure}], savedSsid}; rescan=1 scans again
//!   POST /api/setup/wifi  wifi_ssid, wifi_password (blank keeps the saved one): starts the Wi-Fi test
//!   GET  /api/setup/wifi  {state: idle|joining|joined|failed, ssid, ip, error}
//! The test joins the home Wi-Fi while the setup network stays up. Joining moves the setup network
//! to the home Wi-Fi's channel, which can drop the phone for a moment, so the app starts the test
//! and then asks for the result. On success the settings are saved and the player restarts.
//! A phone without the app gets a captive page asking for the same thing.

use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::http::server::{Configuration as HttpConfig, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi, WifiEvent};
use log::{info, warn};
use serde_json::{json, Value};

use crate::settings::Settings;
use crate::web;

pub const AP_NAME: &str = "NFC Movie Player";
const AP_IP: &str = "192.168.4.1";
const PORTAL_TIMEOUT: Duration = Duration::from_secs(300); // With saved Wi-Fi, retry it after this long unvisited
const JOIN_TIMEOUT: Duration = Duration::from_secs(20);
const RESTART_AFTER_JOIN: Duration = Duration::from_secs(8); // So the app hears the result

// ESP-IDF disconnect reasons
const WRONG_PASSWORD: [u16; 4] = [15, 202, 204, 2]; // 4-way handshake timeout, auth fail, handshake timeout, auth expire
const NOT_FOUND: u16 = 201;

#[derive(Clone, Copy, PartialEq)]
enum TestState {
    Idle,
    Joining,
    Joined,
    Failed,
}

struct Shared {
    networks: Vec<Value>,
    state: TestState,
    ssid: Option<String>,
    ip: Option<String>,
    error: Option<String>,
    started: Instant,
    last_reason: Option<u16>,
    pending: Option<(String, String)>, // Wi-Fi being tested
    visited: Instant,
}

impl Shared {
    fn report(&self) -> Value {
        let state = match self.state {
            TestState::Idle => "idle",
            TestState::Joining => "joining",
            TestState::Joined => "joined",
            TestState::Failed => "failed",
        };
        json!({"state": state, "ssid": self.ssid, "ip": self.ip, "error": self.error})
    }
}

fn ap_config() -> AccessPointConfiguration {
    AccessPointConfiguration {
        ssid: AP_NAME.try_into().unwrap(),
        auth_method: AuthMethod::None,
        channel: 1,
        max_connections: 4,
        ..Default::default()
    }
}

fn client_config(ssid: &str, password: &str) -> ClientConfiguration {
    ClientConfiguration {
        ssid: ssid.try_into().unwrap_or_default(),
        password: password.try_into().unwrap_or_default(),
        auth_method: if password.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
        ..Default::default()
    }
}

/// Nearby networks, strongest first, one per name.
fn scan(wifi: &mut EspWifi<'static>) -> Vec<Value> {
    let mut found = wifi.scan().unwrap_or_default();
    found.sort_by_key(|ap| -(ap.signal_strength as i32));
    let mut seen = Vec::<String>::new();
    let mut out = Vec::new();
    for ap in found {
        let name = ap.ssid.to_string();
        if name.is_empty() || seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        let secure = ap.auth_method.is_some_and(|a| a != AuthMethod::None);
        out.push(json!({"ssid": name, "rssi": ap.signal_strength, "secure": secure}));
    }
    out
}

/// Runs the setup network until the home Wi-Fi is saved, then restarts. Never returns.
pub fn run(wifi: EspWifi<'static>, sysloop: EspSystemEventLoop, settings: Arc<Mutex<Settings>>) -> ! {
    if let Err(e) = run_inner(wifi, sysloop, settings) {
        warn!("Setup mode failed: {e:?}");
    }
    std::thread::sleep(Duration::from_secs(2));
    restart()
}

fn restart() -> ! {
    crate::restart()
}

fn run_inner(mut wifi: EspWifi<'static>, sysloop: EspSystemEventLoop, settings: Arc<Mutex<Settings>>) -> Result<()> {
    let _ = wifi.stop();
    wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
    wifi.start()?;
    let networks = scan(&mut wifi);
    info!("Found {} Wi-Fi networks", networks.len());
    wifi.set_configuration(&Configuration::Mixed(ClientConfiguration::default(), ap_config()))?;
    if !wifi.is_started()? {
        wifi.start()?;
    }
    let had_wifi = settings.lock().unwrap().get("wifi_ssid").is_some();
    let shared = Arc::new(Mutex::new(Shared {
        networks,
        state: TestState::Idle,
        ssid: None,
        ip: None,
        error: None,
        started: Instant::now(),
        last_reason: None,
        pending: None,
        visited: Instant::now(),
    }));

    // Why the test's join failed, from the Wi-Fi driver
    let events = shared.clone();
    let _subscription = sysloop.subscribe::<WifiEvent, _>(move |event| {
        if let WifiEvent::StaDisconnected(info) = event {
            events.lock().unwrap().last_reason = Some(info.reason());
        }
    })?;

    std::thread::Builder::new().stack_size(6144).spawn(captive_dns)?;

    let wifi = Arc::new(Mutex::new(wifi));
    let _server = serve(shared.clone(), settings.clone(), wifi.clone())?;
    info!("Setup mode: join the Wi-Fi network '{AP_NAME}' (or open http://{AP_IP}/).");

    let mut restart_at: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let mut s = shared.lock().unwrap();
        if s.state == TestState::Joining {
            let w = wifi.lock().unwrap();
            let ip = w.sta_netif().get_ip_info().ok().map(|i| i.ip).filter(|ip| !ip.is_unspecified());
            if w.is_connected().unwrap_or(false) && ip.is_some() {
                drop(w);
                s.state = TestState::Joined;
                s.ip = ip.map(|i| i.to_string());
                if let Some((ssid, password)) = s.pending.take() {
                    let mut st = settings.lock().unwrap();
                    st.set("wifi_ssid", ssid.as_str());
                    st.set("wifi_password", password.as_str());
                    st.save()?;
                    info!("Joined {ssid} at {}. Settings saved.", s.ip.as_deref().unwrap_or("?"));
                }
                restart_at = Some(Instant::now() + RESTART_AFTER_JOIN);
            } else {
                drop(w);
                let wrong = s.last_reason.is_some_and(|r| WRONG_PASSWORD.contains(&r));
                if wrong || s.started.elapsed() > JOIN_TIMEOUT {
                    let ssid = s.ssid.clone().unwrap_or_default();
                    s.error = Some(if wrong {
                        format!("The password for {ssid} didn't work. Check it and try again.")
                    } else if s.last_reason == Some(NOT_FOUND) {
                        format!("The player can't see {ssid}. It needs a 2.4 GHz network, close enough to reach.")
                    } else {
                        format!("The player couldn't join {ssid}. Check the password, and that it's a 2.4 GHz network.")
                    });
                    s.state = TestState::Failed;
                    s.pending = None;
                    let _ = wifi.lock().unwrap().disconnect();
                }
            }
        }
        if restart_at.is_some_and(|t| Instant::now() >= t) {
            info!("Restarting onto the home Wi-Fi...");
            restart();
        }
        if had_wifi && s.state != TestState::Joining && s.visited.elapsed() > PORTAL_TIMEOUT {
            info!("No changes made in setup mode. Restarting to try the Wi-Fi again.");
            restart();
        }
    }
}

fn serve(shared: Arc<Mutex<Shared>>, settings: Arc<Mutex<Settings>>, wifi: Arc<Mutex<EspWifi<'static>>>) -> Result<EspHttpServer<'static>> {
    let mut server = EspHttpServer::new(&HttpConfig { stack_size: 12288, uri_match_wildcard: true, ..Default::default() })?;
    for method in [Method::Get, Method::Post] {
        let (shared, settings, wifi) = (shared.clone(), settings.clone(), wifi.clone());
        server.fn_handler("/*", method, move |mut req| -> Result<()> {
            shared.lock().unwrap().visited = Instant::now();
            let path = web::path(&req);
            let host = req.header("Host").unwrap_or(AP_IP).split(':').next().unwrap_or("").to_string();
            let form = web::form(&mut req)?;
            if path == "/api/setup" {
                if form.contains_key("rescan") && shared.lock().unwrap().state != TestState::Joining {
                    let found = scan(&mut wifi.lock().unwrap());
                    if !found.is_empty() {
                        shared.lock().unwrap().networks = found;
                    }
                }
                let s = shared.lock().unwrap();
                let saved = settings.lock().unwrap().get("wifi_ssid").map(str::to_string);
                return web::send_json(req, &json!({"setup": true, "version": crate::VERSION, "networks": s.networks, "savedSsid": saved}));
            }
            if path == "/api/setup/wifi" && method == Method::Post {
                let (ssid, password) = match chosen(&form, &settings.lock().unwrap()) {
                    Ok(v) => v,
                    Err(problem) => return web::send_json(req, &json!({"state": "failed", "error": problem})),
                };
                let reply = {
                    let mut s = shared.lock().unwrap();
                    let mut w = wifi.lock().unwrap();
                    let _ = w.disconnect();
                    w.set_configuration(&Configuration::Mixed(client_config(&ssid, &password), ap_config()))?;
                    w.connect()?;
                    s.state = TestState::Joining;
                    s.ssid = Some(ssid.clone());
                    s.ip = None;
                    s.error = None;
                    s.last_reason = None;
                    s.started = Instant::now();
                    s.pending = Some((ssid, password));
                    s.report()
                };
                return web::send_json(req, &reply);
            }
            if path == "/api/setup/wifi" {
                let reply = shared.lock().unwrap().report();
                return web::send_json(req, &reply);
            }
            if host != AP_IP {
                return web::redirect(req, &format!("http://{AP_IP}/")); // A phone checking for internet
            }
            if path == "/save" && method == Method::Post {
                return match chosen(&form, &settings.lock().unwrap()) {
                    Err(problem) => web::send_page(req, &form_page(&shared.lock().unwrap().networks, &form, Some(&problem))),
                    Ok((ssid, password)) => {
                        {
                            let mut st = settings.lock().unwrap();
                            st.set("wifi_ssid", ssid.as_str());
                            st.set("wifi_password", password.as_str());
                            st.save()?;
                        }
                        web::send_page(req, &format!("<h2>✅ Connecting…</h2><p>The player is joining <b>{}</b>.</p>\
<p><b>Next:</b> switch your phone back to your home Wi-Fi and open the <b>NFCMP</b> app. It finds the player and walks you through choosing your TV.</p>\
<p class=h>If the password was wrong, the <b>{AP_NAME}</b> network comes back in a minute so you can try again.</p>", web::escape(&ssid)))?;
                        std::thread::spawn(|| {
                            std::thread::sleep(Duration::from_secs(2));
                            restart();
                        });
                        Ok(())
                    }
                };
            }
            web::send_page(req, &form_page(&shared.lock().unwrap().networks, &form, None))
        })?;
    }
    Ok(server)
}

/// The Wi-Fi name and password from a form; a blank password keeps the saved one.
fn chosen(form: &std::collections::HashMap<String, String>, settings: &Settings) -> Result<(String, String), String> {
    let ssid = form.get("wifi_ssid").map(|s| s.trim().to_string()).unwrap_or_default();
    if ssid.is_empty() {
        return Err("Pick your Wi-Fi network.".into());
    }
    let mut password = form.get("wifi_password").cloned().unwrap_or_default();
    if password.is_empty() {
        password = settings.get("wifi_password").unwrap_or("").to_string();
    }
    Ok((ssid, password))
}

fn form_page(networks: &[Value], form: &std::collections::HashMap<String, String>, error: Option<&str>) -> String {
    let options: String = networks
        .iter()
        .filter_map(|n| n["ssid"].as_str())
        .map(|name| format!("<option value=\"{}\">", web::escape(name)))
        .collect();
    let error = error.map(|e| format!("<p class=e>{}</p>", web::escape(e))).unwrap_or_default();
    let ssid = web::escape(form.get("wifi_ssid").map(String::as_str).unwrap_or(""));
    format!(
        "<h2>Connect your movie player</h2>{error}\
<p>Pick your home Wi-Fi. Once the player is on it, the NFCMP app finds it and sets up the rest.</p>\
<form method=post action=/save>\
<input class=t name=wifi_ssid list=nets value=\"{ssid}\" placeholder=\"Wi-Fi name\" required autocapitalize=off autocorrect=off>\
<datalist id=nets>{options}</datalist>\
<input class=t type=password name=wifi_password placeholder=\"Wi-Fi password\">\
<p class=h>The player needs a 2.4 GHz network. Most home Wi-Fi has one.</p>\
<button class=t>Connect</button></form>"
    )
}

/// Answers every DNS lookup with the player's own address, so phones open the setup page.
fn captive_dns() {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:53") else {
        warn!("Captive DNS couldn't start");
        return;
    };
    let ip = [192u8, 168, 4, 1];
    let mut buf = [0u8; 512];
    loop {
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        let query = &buf[..n];
        let mut end = 12; // Skip the header, then walk the question's name labels
        while end < query.len() && query[end] != 0 {
            end += query[end] as usize + 1;
        }
        if end + 5 > query.len() {
            continue;
        }
        let is_a = query[end + 1..end + 3] == [0, 1];
        let mut reply = Vec::with_capacity(n + 16);
        reply.extend_from_slice(&query[..2]);
        reply.extend_from_slice(&[0x81, 0x80, 0, 1, 0, if is_a { 1 } else { 0 }, 0, 0, 0, 0]);
        reply.extend_from_slice(&query[12..end + 5]);
        if is_a {
            reply.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 0x3C, 0, 4]);
            reply.extend_from_slice(&ip);
        }
        let _ = sock.send_to(&reply, from);
    }
}
