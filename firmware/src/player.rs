//! What happens when a card is tapped, and the
//! app's "Write on player" (POST /write record=<text>, cancel=1; GET /write).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{info, warn};
use serde_json::{json, Map, Value};

use crate::card::{self, Fields};
use crate::config;
use crate::pn532::{Pn532, TapReader};
use crate::settings::Settings;
use crate::servers;
use crate::tv;

const CARDS_KEY: &str = "cards";

/// State shared between the card reader and the web server.
pub struct Player {
    pub settings: Arc<Mutex<Settings>>,
    cards: Map<String, Value>, // UID hex -> cards.json entry, the cards this player has seen
    pending: Option<(String, Instant)>, // A record from the app, waiting for a card
    write_state: Value, // What GET /write reports
}

pub type Shared = Arc<Mutex<Player>>;

impl Player {
    pub fn new(settings: Arc<Mutex<Settings>>) -> Shared {
        let cards = settings
            .lock()
            .unwrap()
            .load_blob(CARDS_KEY)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Arc::new(Mutex::new(Player { settings, cards, pending: None, write_state: json!({"state": "idle"}) }))
    }

    pub fn card_count(&self) -> usize {
        self.cards.len()
    }

    fn save_cards(&mut self) {
        let bytes = serde_json::to_vec(&self.cards).unwrap_or_default();
        if let Err(e) = self.settings.lock().unwrap().save_blob(CARDS_KEY, &bytes) {
            warn!("Couldn't save the cards list: {e}");
        }
    }

    /// POST /write: record=<text> waits for the next card tapped; cancel=1 stops waiting.
    pub fn start_write(&mut self, record: &str, cancel: bool) -> Value {
        if cancel {
            self.pending = None;
            self.write_state = json!({"state": "idle"});
            return self.write_state.clone();
        }
        let text = record.trim();
        let fields = card::parse(text);
        let reason = match &fields {
            Some(f) => card::problem(f),
            None => Some("That isn't a card record.".to_string()),
        };
        if let Some(reason) = reason {
            return json!({"state": "failed", "error": reason});
        }
        let title = card::to_card(fields.as_ref().unwrap())["title"].clone();
        self.pending = Some((text.to_string(), Instant::now() + config::WRITE_TIMEOUT));
        self.write_state = json!({"state": "waiting", "title": title});
        info!("📝 Tap a card to write {title} to it.");
        self.write_state.clone()
    }

    pub fn write_state(&self) -> Value {
        self.write_state.clone()
    }

    /// Ends a card write nobody finished.
    fn expire(&mut self) {
        if self.pending.as_ref().is_some_and(|(_, deadline)| Instant::now() >= *deadline) {
            self.pending = None;
            self.write_state = json!({"state": "expired"});
            info!("⌛ No card was tapped. Write cancelled.");
        }
    }
}

/// Reads cards forever. Runs on its own thread.
pub fn run(player: Shared, mut reader: Pn532) {
    let mut taps = TapReader::new();
    loop {
        player.lock().unwrap().expire();
        if let Some(uid) = taps.poll(&mut reader) {
            info!("[NFC] Card tapped: {uid}");
            if let Err(e) = handle_tap(&player, &mut reader, &mut taps, &uid) {
                warn!("Tap: {e:?}");
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn handle_tap(player: &Shared, reader: &mut Pn532, taps: &mut TapReader, uid: &str) -> Result<()> {
    let pending = player.lock().unwrap().pending.clone();
    if let Some((text, _)) = pending {
        return write_pending(player, reader, uid, &text);
    }
    let text = card::read_text(reader).unwrap_or_else(|e| {
        info!("Couldn't read the card's record: {e}");
        None
    });
    if let Some(fields) = text.as_deref().and_then(card::parse) {
        if let Some(reason) = card::problem(&fields) {
            warn!("⚠️ {reason}");
            return Ok(());
        }
        let entry = card::to_card(&fields);
        {
            let mut p = player.lock().unwrap();
            if p.cards.get(uid) != Some(&entry) {
                p.cards.insert(uid.to_string(), entry); // Keep a list of cards seen
                p.save_cards();
            }
        }
        play(player, &fields);
        return Ok(());
    }
    let known = player.lock().unwrap().cards.get(uid).cloned();
    if let Some(record) = known.as_ref().and_then(card::record_from_card) {
        if let Some(fields) = card::parse(&record) {
            play(player, &fields);
            // A card from before cards held their own records
            match card::write_text(reader, &record) {
                Ok(()) => info!("💾 Saved the title onto the card itself."),
                Err(_) => info!("Tap the card again to save the title onto the card itself."),
            }
            return Ok(());
        }
    }
    learn(player, reader, taps, uid);
    Ok(())
}

/// Locks whatever starts playing on the media server's TV app to the card. Any tap cancels.
/// Only the media server can say what's playing; streaming cards are linked from the app.
fn learn(player: &Shared, reader: &mut Pn532, taps: &mut TapReader, uid: &str) {
    let (server, target, kind, ip) = {
        let p = player.lock().unwrap();
        let s = p.settings.lock().unwrap();
        let (kind, ip) = servers::tv_target(&s);
        (servers::signed_in(&s), tv::target(&s), kind, ip)
    };
    let Some(server) = server else {
        info!("Blank card. Link it to a title from the iPhone app.");
        return;
    };
    info!("New card! Start something in the {} app on the TV within {} s to lock it to this card.", servers::kind_name(&server.kind), config::LEARN_TIMEOUT.as_secs());
    if let Err(e) = target.and_then(|t| tv::wake(&t)) {
        warn!("TV Error: {e:#}");
    }
    // Ignore whatever is already playing, unless it gets stopped and started again
    let before = servers::now_playing(&server, &kind, &ip).unwrap_or_else(|e| {
        warn!("Media Server Error: {e:#}");
        None
    });
    let before_id = before.as_ref().map(|b| b["id"].clone());
    let mut stopped = before.is_none();
    let deadline = Instant::now() + config::LEARN_TIMEOUT;
    while Instant::now() < deadline {
        // Check every 3 seconds, watching for a cancel tap in between
        let wait = Instant::now() + Duration::from_secs(3);
        while Instant::now() < wait {
            if taps.poll(reader).is_some() {
                info!("❌ Cancelled. Card not linked.");
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let found = match servers::now_playing(&server, &kind, &ip) {
            Ok(found) => found,
            Err(e) => {
                warn!("Media Server Error: {e:#}");
                continue;
            }
        };
        match found {
            None => stopped = true,
            Some(entry) if stopped || Some(&entry["id"]) != before_id.as_ref() => {
                let title = entry["title"].clone();
                {
                    let mut p = player.lock().unwrap();
                    p.cards.insert(uid.to_string(), entry.clone());
                    p.save_cards();
                }
                info!("🔒 Locked {title} to card {uid}.");
                if let Some(record) = card::record_from_card(&entry) {
                    match card::write_text(reader, &record) {
                        Ok(()) => info!("💾 Saved the title onto the card itself."),
                        Err(_) => info!("Tap the card again to save the title onto the card itself."),
                    }
                }
                return;
            }
            Some(_) => {}
        }
    }
    info!("⌛ Timed out waiting for something to play. Card not linked.");
}

/// Writes the record the app sent to the card just tapped.
fn write_pending(player: &Shared, reader: &mut Pn532, uid: &str, text: &str) -> Result<()> {
    if let Err(e) = card::write_text(reader, text) {
        warn!("❌ Couldn't write the card: {e}");
        let mut p = player.lock().unwrap();
        p.write_state["error"] = json!(format!("{e} Tap the card again."));
        return Ok(());
    }
    let entry = card::to_card(&card::parse(text).unwrap_or_default());
    let mut p = player.lock().unwrap();
    p.pending = None;
    let title = entry["title"].clone();
    p.cards.insert(uid.to_string(), entry);
    p.save_cards();
    p.write_state = json!({"state": "written", "title": title});
    info!("✅ Wrote {title} to card {uid}.");
    Ok(())
}

/// Plays a card's title on the TV.
fn play(player: &Shared, fields: &Fields) {
    let title = fields.get("t").or(fields.get("id")).cloned().unwrap_or_default();
    let target = {
        let p = player.lock().unwrap();
        let s = p.settings.lock().unwrap();
        tv::target(&s)
    };
    info!("▶ Playing '{title}'");
    let started = Instant::now();
    match target.and_then(|t| tv::play(&t, fields)) {
        Ok(()) => info!("▶ Sent '{title}' to the TV in {} ms.", started.elapsed().as_millis()),
        Err(e) => warn!("TV Error: {e:#}"),
    }
}
