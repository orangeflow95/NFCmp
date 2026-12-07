//! The TV the player drives, picked in the NFCMP app: finding it,
//! turning it on, and opening a card's title in the right app. Cards name only the service
//! and its ID, so the same card plays on any kind of TV.

use std::net::Ipv4Addr;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use esp_idf_svc::mdns::EspMdns;
use serde_json::{json, Value};

use crate::card::Fields;
use crate::config::{self, GoogleLink};
use crate::googletv;
use crate::roku;
use crate::settings::Settings;

pub const KINDS: &[(&str, &str)] = &[("roku", "Roku"), ("googletv", "Google TV")];
pub const COMING_SOON: &[(&str, &str)] = &[("samsung", "Samsung")];

static MDNS: OnceLock<EspMdns> = OnceLock::new();

/// Keeps the mDNS service for finding TVs (set once, after Wi-Fi connects).
pub fn set_mdns(mdns: EspMdns) {
    let _ = MDNS.set(mdns);
}

/// "roku", "googletv", or None until a TV is chosen in the app.
pub fn kind(s: &Settings) -> Option<&'static str> {
    let tv = s.get("tv")?;
    KINDS.iter().find(|(k, _)| *k == tv).map(|(k, _)| *k)
}

pub fn kind_name(kind: Option<&str>) -> &'static str {
    KINDS.iter().find(|(k, _)| Some(*k) == kind).map(|(_, n)| *n).unwrap_or("TV")
}

/// Whether to make the Google TV certificate: for a Google TV, or before any TV is chosen,
/// so it's ready if the user picks one.
pub fn needs_identity(s: &Settings) -> bool {
    matches!(kind(s), Some("googletv") | None)
}

/// What stops cards playing on the TV, for the app and the status page, or None.
pub fn problem(s: &Settings) -> Option<String> {
    let Some(kind) = kind(s) else { return Some("Choose your TV in the NFCMP app.".into()) };
    if s.get("tv_ip").is_none() {
        return Some(format!("No {} found. Is it on the same Wi-Fi? Enter its IP address in settings.", kind_name(Some(kind))));
    }
    if kind == "googletv" && !s.flag("tv_paired") {
        return Some("The player isn't paired with the Google TV yet.".into());
    }
    None
}

/// The TV to talk to, read from the settings so the lock isn't held over the network.
pub struct Target {
    pub kind: &'static str,
    pub ip: Ipv4Addr,
    pub mac: Option<String>,
}

pub fn target(s: &Settings) -> Result<Target> {
    let kind = kind(s).ok_or_else(|| anyhow!("Choose your TV in the NFCMP app."))?;
    let ip = s.get("tv_ip").and_then(|ip| ip.parse().ok()).ok_or_else(|| anyhow!("The TV's address isn't set. Choose it in the NFCMP app."))?;
    Ok(Target { kind, ip, mac: s.get("tv_mac").map(str::to_string) })
}

fn identity() -> Result<std::sync::Arc<googletv::Identity>> {
    googletv::identity().ok_or_else(|| anyhow!("The player is still getting ready for Google TV."))
}

/// The app link that opens a card's title on Google TV.
pub fn googletv_link(fields: &Fields) -> Result<String> {
    let svc = fields.get("svc").map(String::as_str).unwrap_or("");
    let id = fields.get("id").map(String::as_str).unwrap_or("");
    let link = if svc == "jellyfin" {
        config::JELLYFIN_GOOGLETV_LINK // Nautilus, the user's fork of the Jellyfin TV app
    } else {
        match config::service(svc).map(|s| &s.googletv) {
            Some(GoogleLink::One(link)) => link,
            Some(GoogleLink::PerType { movie, show }) => {
                if fields.get("type").map(String::as_str) == Some("show") { show } else { movie }
            }
            _ => bail!("{svc} cards can't play on Google TV yet."),
        }
    };
    Ok(link.replace("{id}", id))
}

/// Turns the TV on.
pub fn wake(t: &Target) -> Result<()> {
    match t.kind {
        "googletv" => googletv::wake(t.ip, t.mac.as_deref(), &*identity()?),
        _ => roku::wake(t.ip),
    }
}

/// Turns the TV on and opens the card's title.
pub fn play(t: &Target, fields: &Fields) -> Result<()> {
    match t.kind {
        "googletv" => googletv::open_link(t.ip, &googletv_link(fields)?, t.mac.as_deref(), &*identity()?),
        _ => {
            let svc = fields.get("svc").map(String::as_str).unwrap_or("");
            let app = config::service(svc).map(|s| s.roku).ok_or_else(|| anyhow!("Unknown service '{svc}'."))?;
            let media_type = crate::card::media_type(fields.get("type").map(String::as_str));
            roku::play(t.ip, app, fields.get("id").map(String::as_str).unwrap_or(""), media_type)
        }
    }
}

/// Every Roku and Google TV that answers on the network, for the app's TV list: [{kind, name, ip}].
/// Both searches run at once (about 3 s, plus a name lookup per Roku).
pub fn discover_all() -> Vec<Value> {
    let rokus = std::thread::Builder::new().stack_size(12288).spawn(|| roku::discover_all(Duration::from_secs(3), true));
    let mut found: Vec<Value> = Vec::new();
    if let Some(mdns) = MDNS.get() {
        found.extend(
            googletv::discover_all(mdns, Duration::from_secs(3))
                .into_iter()
                .map(|tv| json!({"kind": "googletv", "name": tv.name, "ip": tv.ip.to_string(), "mac": tv.mac})),
        );
    }
    if let Ok(Ok(rokus)) = rokus.map(|t| t.join()) {
        let rokus = rokus.into_iter().map(|(name, ip)| json!({"kind": "roku", "name": name, "ip": ip.to_string()}));
        found.splice(0..0, rokus); // Rokus first, as before
    }
    found
}

/// The first TV of a kind on the network: (ip, its Bluetooth address for a Google TV).
pub fn discover(kind: &str) -> Option<(Ipv4Addr, Option<String>)> {
    if kind == "roku" {
        return roku::discover_all(Duration::from_secs(3), false).first().map(|(_, ip)| (*ip, None));
    }
    let tv = googletv::discover_all(MDNS.get()?, Duration::from_secs(3)).into_iter().next()?;
    Some((tv.ip, tv.mac))
}

/// A Google TV's Bluetooth address, for Wake-on-LAN, while it's awake.
pub fn mac_of(ip: Ipv4Addr) -> Option<String> {
    let mdns = MDNS.get()?;
    googletv::discover_all(mdns, Duration::from_millis(2500)).into_iter().find(|tv| tv.ip == ip)?.mac
}
