//! Fixed settings with no secrets.

use std::time::Duration;

pub const JELLYFIN_APP_ID: &str = "592369"; // Roku channel ID of the Jellyfin app
pub const PLEX_APP_ID: &str = "13535"; // Roku channel ID of the Plex app
/// A link that plays a Jellyfin item on Google TV, handled by Nautilus (the user's fork of the
/// Jellyfin Android TV app). The TCL Google TV refuses market:// and intent: links.
pub const JELLYFIN_GOOGLETV_LINK: &str = "nautilus://play/{id}";

/// Session "Client" name of the Jellyfin TV app, per kind of TV.
pub fn jellyfin_client(tv: &str) -> &'static str {
    if tv == "googletv" { "Android TV" } else { "Jellyfin Roku" }
}

/// Player "product" name of the Plex TV app, per kind of TV.
pub fn plex_product(tv: &str) -> &'static str {
    if tv == "googletv" { "Plex for Android (TV)" } else { "Plex for Roku" }
}

/// How a Google TV opens a service: one link, or one per card type.
pub enum GoogleLink {
    None,
    One(&'static str),
    PerType { movie: &'static str, show: &'static str },
}

/// A card record's "svc": the app on each kind of TV, and the fields it needs.
pub struct Service {
    pub svc: &'static str,
    pub roku: &'static str,
    pub googletv: GoogleLink,
    pub needs_type: bool, // Every service needs "id"; most also need "type"
}

pub const SERVICES: &[Service] = &[
    // Netflix on Google TV: the /deeplink form of its Continue Watching tiles, cut down to the
    // title ID and source_type 27, plays straight away (TCL Google TV, Dec 6, 2026).
    Service { svc: "netflix", roku: "12", googletv: GoogleLink::One("https://www.netflix.com/deeplink?payload=m%3D{id}%26source_type%3D27"), needs_type: true },
    Service { svc: "jellyfin", roku: JELLYFIN_APP_ID, googletv: GoogleLink::None, needs_type: false },
    Service { svc: "plex", roku: PLEX_APP_ID, googletv: GoogleLink::None, needs_type: true },
    // Disney+ on Google TV: /play/<entity id> plays (show tested Dec 6, 2026).
    Service { svc: "disney", roku: "291097", googletv: GoogleLink::One("https://www.disneyplus.com/play/{id}"), needs_type: true },
    Service { svc: "hulu", roku: "2285", googletv: GoogleLink::One("https://www.hulu.com/watch/{id}"), needs_type: true },
    Service { svc: "prime", roku: "13", googletv: GoogleLink::One("https://www.primevideo.com/detail/{id}"), needs_type: true },
    Service { svc: "appletv", roku: "551012", googletv: GoogleLink::PerType { movie: "https://tv.apple.com/movie/{id}", show: "https://tv.apple.com/show/{id}" }, needs_type: true },
    Service { svc: "max", roku: "61322", googletv: GoogleLink::PerType { movie: "https://play.max.com/movie/{id}", show: "https://play.max.com/show/{id}" }, needs_type: true },
    Service { svc: "youtube", roku: "837", googletv: GoogleLink::One("https://www.youtube.com/watch?v={id}"), needs_type: false },
];

pub fn service(svc: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|s| s.svc == svc)
}

// PN532 on I2C: SDA GPIO 8, SCL GPIO 9 (taken from the peripherals in main.rs)

pub const LEARN_TIMEOUT: Duration = Duration::from_secs(120);
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(120);
pub const PAIR_TIMEOUT: Duration = Duration::from_secs(300);
