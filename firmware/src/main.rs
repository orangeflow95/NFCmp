//! NFCMP movie card player, Rust firmware for the ESP32-S3.
//! Joins the saved Wi-Fi (or opens setup mode), announces nfc-player.local and serves the
//! player's API, reads cards and plays them on the TV.

mod api;
mod card;
mod config;
mod googletv;
mod http;
mod player;
mod pn532;
mod roku;
mod settings;
mod servers;
mod setup;
mod tv;
mod update;
mod web;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::handle::RawHandle;
use esp_idf_svc::hal::i2c::{I2cConfig, I2cDriver};
use esp_idf_svc::hal::prelude::*;
use esp_idf_svc::http::server::{Configuration as HttpConfig, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::mdns::EspMdns;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{AuthMethod, ClientConfiguration, Configuration, EspWifi, WifiEvent};
use log::{info, warn};
use serde_json::json;

use settings::Settings;

pub const VERSION: &str = "0.4";
const HOSTNAME: &str = "nfc-player";
const WIFI_TIMEOUT: Duration = Duration::from_secs(45);

fn main() -> Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    info!("NFCMP player {VERSION} (Rust)");

    let peripherals = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;
    let settings = Arc::new(Mutex::new(Settings::load(nvs.clone())?));
    let mut wifi = EspWifi::new(peripherals.modem, sysloop.clone(), Some(nvs))?;
    // PN532 on I2C: SDA GPIO 8, SCL GPIO 9
    let (mut sda, mut scl) = (peripherals.pins.gpio8, peripherals.pins.gpio9);
    pn532::recover_bus(&mut sda, &mut scl)?;
    let i2c = I2cDriver::new(peripherals.i2c0, sda, scl, &I2cConfig::new().baudrate(100.kHz().into())
        .timeout(Duration::from_millis(50).into()))?; // The PN532 stretches the clock while busy

    let wants_setup = settings.lock().unwrap().take_setup_request()?;
    let ip = if wants_setup { None } else { connect(&mut wifi, &sysloop, &settings.lock().unwrap()).map_err(|e| warn!("Wi-Fi: {e}")).ok() };
    let Some(ip) = ip else { setup::run(wifi, sysloop, settings) };
    info!("Wi-Fi connected: {ip}");

    let mut mdns = EspMdns::take()?;
    mdns.set_hostname(HOSTNAME)?;
    mdns.set_instance_name("NFCMP player")?;
    mdns.add_service(None, "_http", "_tcp", 80, &[])?;
    tv::set_mdns(mdns); // Also used to find Google TVs
    api::ensure_identity(settings.clone());
    if let Ok(info) = wifi.sta_netif().get_ip_info() {
        let mask = u32::MAX.checked_shl(32 - info.subnet.mask.0 as u32).unwrap_or(0);
        servers::set_broadcast(info.ip, std::net::Ipv4Addr::from(mask));
    }
    let s = settings.clone();
    std::thread::Builder::new().stack_size(16384).spawn(move || {
        find_tv(&s);
        servers::set_up(&s); // Find the media server and sign in
    })?;

    let player = player::Player::new(settings.clone());
    // The card reader starts on its own thread, so the app can reach the player while it does
    let p = player.clone();
    std::thread::Builder::new().stack_size(16384).spawn(move || match pn532::Pn532::new(i2c) {
        Ok(reader) => {
            info!("NFC reader ready: {}", reader.firmware);
            info!("{} card(s) linked. Waiting for a tap...", p.lock().unwrap().card_count());
            player::run(p, reader)
        }
        Err(e) => warn!("{e}"),
    })?;
    let _server = serve(settings.clone(), player)?;
    info!("Ready at http://{HOSTNAME}.local/");
    update::keep_running_firmware();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        api::tick();
        if !wifi.is_connected().unwrap_or(false) {
            warn!("Wi-Fi dropped; reconnecting");
            let _ = wifi.connect();
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

/// Joins the saved Wi-Fi with power saving off (power saving delays replies by up to 2 s).
fn connect(wifi: &mut EspWifi<'static>, sysloop: &EspSystemEventLoop, settings: &Settings) -> Result<String> {
    let Some(ssid) = settings.get("wifi_ssid") else { bail!("no Wi-Fi saved") };
    let password = settings.get("wifi_password").unwrap_or("");
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: ssid.try_into().map_err(|_| anyhow::anyhow!("Wi-Fi name too long"))?,
        password: password.try_into().map_err(|_| anyhow::anyhow!("Wi-Fi password too long"))?,
        auth_method: if password.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
        ..Default::default()
    }))?;
    wifi.start()?;
    let host = std::ffi::CString::new(HOSTNAME)?; // The router's name for the player, set before DHCP
    unsafe {
        esp_idf_svc::sys::esp_netif_set_hostname(wifi.sta_netif().handle(), host.as_ptr());
        esp_idf_svc::sys::esp_wifi_set_ps(esp_idf_svc::sys::wifi_ps_type_t_WIFI_PS_NONE);
    }
    info!("Connecting to Wi-Fi {ssid}...");
    // The driver tries each access point of a mesh in turn and reports StaDisconnected when it gives up
    let gave_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = gave_up.clone();
    let _subscription = sysloop.subscribe::<WifiEvent, _>(move |event| {
        if let WifiEvent::StaDisconnected(_) = event {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    })?;
    wifi.connect()?;
    let started = Instant::now();
    loop {
        let ip = wifi.sta_netif().get_ip_info()?.ip;
        let connected = wifi.is_connected()?;
        if connected && !ip.is_unspecified() {
            info!("Joined in {} ms", started.elapsed().as_millis());
            return Ok(ip.to_string());
        }
        // Routers with protected management frames ignore a player that restarted without saying
        // goodbye until their security check times out (about 20 s on a mesh), so allow time
        if started.elapsed() > WIFI_TIMEOUT && (!connected || started.elapsed() > WIFI_TIMEOUT + Duration::from_secs(15)) {
            bail!("couldn't join {ssid}");
        }
        if gave_up.swap(false, std::sync::atomic::Ordering::Relaxed) {
            info!("Still joining {ssid}; trying again");
            std::thread::sleep(Duration::from_millis(500));
            let _ = wifi.connect();
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn serve(settings: Arc<Mutex<Settings>>, player: player::Shared) -> Result<EspHttpServer<'static>> {
    let mut server = EspHttpServer::new(&HttpConfig { stack_size: 16384, uri_match_wildcard: true, ..Default::default() })?;
    let s = settings.clone();
    server.fn_handler("/", Method::Get, move |req| {
        let html = {
            let s = s.lock().unwrap();
            let mut html = String::from("<h2>NFC Movie Player</h2>");
            for problem in [servers::problem(), tv::problem(&s)].into_iter().flatten() {
                html += &format!("<p class=e>⚠️ {}</p>", web::escape(&problem));
            }
            if let (Some(kind), Some(ip)) = (tv::kind(&s), s.get("tv_ip")) {
                html += &format!("<p>TV: {} at {ip}.</p>", web::escape(s.get("tv_name").unwrap_or(tv::kind_name(Some(kind)))));
            }
            html + &format!("<p>Set up the TV and pick titles for your cards in the NFCMP app.</p><p><a href=/setup>Change Wi-Fi</a></p><p>Firmware {VERSION} (Rust)</p>")
        };
        web::send_page(req, &html)
    })?;
    for method in [Method::Get, Method::Post] {
        let p = player.clone();
        server.fn_handler("/write", method, move |mut req| {
            let form = web::form(&mut req)?;
            let reply = if method == Method::Post {
                p.lock().unwrap().start_write(form.get("record").map(String::as_str).unwrap_or(""), form.contains_key("cancel"))
            } else {
                p.lock().unwrap().write_state()
            };
            web::send_json(req, &reply)
        })?;
    }
    let s = settings.clone();
    server.fn_handler("/setup", Method::Get, move |mut req| {
        if !web::form(&mut req)?.contains_key("confirm") {
            return web::send_page(req, &format!("<h2>Change Wi-Fi</h2><p>The player will restart and open its own Wi-Fi network, <b>{}</b>. \
Join it on your phone to pick a different Wi-Fi. The TV and media server are set up in the NFCMP app.</p>\
<form action=/setup><button class=t name=confirm value=1>Restart in Wi-Fi setup</button></form>", setup::AP_NAME));
        }
        s.lock().unwrap().request_setup()?;
        web::send_page(req, &format!("<h2>Restarting…</h2><p>Join the <b>{}</b> Wi-Fi network on your phone.</p>", setup::AP_NAME))?;
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            restart();
        });
        Ok::<(), anyhow::Error>(())
    })?;
    api::register(&mut server, settings.clone())?;
    update::register(&mut server)?;
    server.fn_handler("/api/wifi", Method::Post, move |req| {
        settings.lock().unwrap().request_setup()?;
        web::send_json(req, &json!({"ok": true}))?;
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            restart();
        });
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(server)
}

/// Restarts the player, leaving the Wi-Fi first so the router lets it straight back in.
pub fn restart() -> ! {
    unsafe {
        esp_idf_svc::sys::esp_wifi_disconnect();
        std::thread::sleep(Duration::from_millis(300));
        esp_idf_svc::sys::esp_restart();
    }
}

/// Finds the TV if one is chosen but its address isn't known, and learns a Google TV's
/// Bluetooth address (for Wake-on-LAN) if it was set up before the player kept it.
fn find_tv(settings: &Arc<Mutex<Settings>>) {
    let (kind, ip, mac) = {
        let s = settings.lock().unwrap();
        (tv::kind(&s), s.get("tv_ip").map(String::from), s.get("tv_mac").is_some())
    };
    let Some(kind) = kind else {
        info!("No TV chosen yet. Open the NFCMP app to finish setting up.");
        return;
    };
    let name = tv::kind_name(Some(kind));
    match ip {
        None => {
            info!("Looking for the {name}...");
            match tv::discover(kind) {
                Some((ip, found_mac)) => {
                    let mut s = settings.lock().unwrap();
                    s.set("tv_ip", ip.to_string());
                    if let Some(m) = found_mac {
                        s.set("tv_mac", m);
                    }
                    let _ = s.save();
                    info!("Found the {name} at {ip}.");
                }
                None => warn!("No {name} found. Is it on the same Wi-Fi? Choose it again in the NFCMP app."),
            }
        }
        Some(ip) if kind == "googletv" && !mac => {
            if let Some(m) = ip.parse().ok().and_then(tv::mac_of) {
                let mut s = settings.lock().unwrap();
                s.set("tv_mac", m);
                let _ = s.save();
            }
        }
        Some(_) => {}
    }
}
