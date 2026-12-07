//! What a card holds: one NDEF text record with
//! versioned key=value pairs, e.g. `v1;svc=netflix;type=show;id=81591296;t=Nobody Wants This`.
//! Nothing on the card names a TV. Cards are NTAG215: 4-byte pages, user memory from page 4.
//! Keep in step with the app's CardRecord.swift.

use std::collections::BTreeMap;

use anyhow::{bail, Result};
use serde_json::Value;

use crate::config;

pub const FIRST_PAGE: u8 = 4;
pub const MAX_BYTES: usize = 512; // NTAG215 has 504 bytes of user memory
pub const CC_NTAG215: [u8; 4] = [0xE1, 0x10, 0x3E, 0x00]; // Capability container of a blank NDEF NTAG215

pub type Fields = BTreeMap<String, String>;

/// The record's fields, or None if it isn't a v1 record with svc and id.
pub fn parse(text: &str) -> Option<Fields> {
    let mut parts = text.split(';');
    if parts.next()? != "v1" {
        return None;
    }
    let mut fields = Fields::new();
    for part in parts {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        if !key.is_empty() {
            fields.insert(key.to_string(), value.to_string());
        }
    }
    let ok = fields.get("svc").is_some_and(|s| !s.is_empty()) && fields.get("id").is_some_and(|s| !s.is_empty());
    ok.then_some(fields)
}

/// Why the player can't play these fields, or None.
pub fn problem(fields: &Fields) -> Option<String> {
    let svc = fields.get("svc").map(String::as_str).unwrap_or("");
    let Some(service) = config::service(svc) else { return Some(format!("Unknown service '{svc}'.")) };
    if service.needs_type && fields.get("type").is_none_or(|t| t.is_empty()) {
        return Some(format!("The {svc} record is missing type."));
    }
    None
}

/// Roku deep link mediaType for a card type.
pub fn media_type(kind: Option<&str>) -> &'static str {
    match kind {
        Some("show") => "series",
        Some("episode") => "episode",
        _ => "movie",
    }
}

/// The cards.json entry for a record's fields: {"app", "id", "title", "media_type"}.
pub fn to_card(fields: &Fields) -> Value {
    let svc = fields.get("svc").map(String::as_str).unwrap_or("");
    let id = fields.get("id").cloned().unwrap_or_default();
    let title = fields.get("t").filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| id.clone());
    serde_json::json!({
        "app": config::service(svc).map(|s| s.roku).unwrap_or(""),
        "id": id,
        "title": title,
        "media_type": media_type(fields.get("type").map(String::as_str)),
    })
}

/// A record for a card cached in cards.json before cards held their own records.
pub fn record_from_card(card: &Value) -> Option<String> {
    let id = card.get("id")?.as_str()?;
    let (svc, kind) = match card.get("app").and_then(Value::as_str) {
        None => {
            // Learned from Jellyfin: {"id", "title", "type"} with a Jellyfin item type
            let kind = match card.get("type").and_then(Value::as_str) {
                Some("Episode") => "episode",
                Some("Series") => "show",
                _ => "movie",
            };
            ("jellyfin", kind)
        }
        Some(app) => {
            let svc = config::SERVICES.iter().find(|s| s.roku == app)?.svc;
            let kind = match card.get("media_type").and_then(Value::as_str) {
                Some("series") => "show",
                Some("episode") => "episode",
                _ => "movie",
            };
            (svc, kind)
        }
    };
    let title = card.get("title").and_then(Value::as_str).unwrap_or("").replace(';', ",");
    Some(format!("v1;svc={svc};type={kind};id={id};t={title}"))
}

/// The bytes for user memory: an NDEF message TLV holding one text record, then the terminator.
pub fn encode(text: &str) -> Result<Vec<u8>> {
    let mut payload = vec![0x02, b'e', b'n']; // Status byte (UTF-8, 2-letter language), language
    payload.extend_from_slice(text.as_bytes());
    if payload.len() > 250 {
        bail!("Record is too long for one card");
    }
    let mut record = vec![0xD1, 1, payload.len() as u8, b'T']; // Short well-known record, type "T"
    record.extend(payload);
    let mut out = vec![0x03, record.len() as u8];
    out.extend(record);
    out.push(0xFE);
    Ok(out)
}

pub enum Decoded {
    More,
    Done(Option<String>),
}

/// Reads the NDEF message out of user memory read so far.
pub fn decode(memory: &[u8]) -> Decoded {
    let mut i = 0;
    while i < memory.len() {
        let tag = memory[i];
        if tag == 0x00 {
            i += 1; // Padding
            continue;
        }
        if tag == 0xFE {
            return Decoded::Done(None); // Terminator: no NDEF message
        }
        if i + 2 > memory.len() {
            return Decoded::More;
        }
        let (mut length, mut start) = (memory[i + 1] as usize, i + 2);
        if length == 0xFF {
            if i + 4 > memory.len() {
                return Decoded::More;
            }
            length = (memory[i + 2] as usize) << 8 | memory[i + 3] as usize;
            start = i + 4;
        }
        if start + length > memory.len() {
            return if start + length <= MAX_BYTES { Decoded::More } else { Decoded::Done(None) };
        }
        if tag == 0x03 {
            return Decoded::Done(text_of(&memory[start..start + length]));
        }
        i = start + length; // Skip lock and memory control TLVs
    }
    Decoded::More
}

/// The text of the first record if it's an NDEF text record.
fn text_of(message: &[u8]) -> Option<String> {
    if message.len() < 3 {
        return None;
    }
    let (header, type_len) = (message[0], message[1] as usize);
    let (payload_len, mut i) = if header & 0x10 != 0 {
        (message[2] as usize, 3)
    } else {
        if message.len() < 6 {
            return None;
        }
        (u32::from_be_bytes(message[2..6].try_into().ok()?) as usize, 6)
    };
    let mut id_len = 0;
    if header & 0x08 != 0 {
        id_len = *message.get(i)? as usize;
        i += 1;
    }
    let record_type = message.get(i..i + type_len)?;
    i += type_len + id_len;
    if header & 0x07 != 1 || record_type != b"T" {
        return None;
    }
    let payload = message.get(i..(i + payload_len).min(message.len()))?;
    let skip = 1 + (*payload.first()? & 0x3F) as usize;
    String::from_utf8(payload.get(skip..)?.to_vec()).ok()
}

/// Page access to the card on the reader (the PN532, or a fake in tests).
pub trait Tag {
    /// Four pages (16 bytes) starting at page.
    fn read_pages(&mut self, page: u8) -> Result<[u8; 16]>;
    fn write_page(&mut self, page: u8, data: [u8; 4]) -> Result<()>;
}

/// The text record on the card, or None (blank or not an NDEF card).
pub fn read_text(tag: &mut impl Tag) -> Result<Option<String>> {
    let mut memory = Vec::new();
    while memory.len() < MAX_BYTES {
        memory.extend(tag.read_pages(FIRST_PAGE + (memory.len() / 4) as u8)?);
        if let Decoded::Done(text) = decode(&memory) {
            return Ok(text);
        }
    }
    Ok(None)
}

/// Writes text as the card's only record, then reads it back. Page 4 is blanked first and
/// written last, so a card pulled away halfway reads as blank rather than half a record.
pub fn write_text(tag: &mut impl Tag, text: &str) -> Result<()> {
    let mut cc: [u8; 4] = tag.read_pages(3)?[..4].try_into()?;
    if cc[0] != 0xE1 {
        if cc.iter().any(|&b| b != 0) {
            bail!("This card isn't NDEF-formatted. Use an NTAG215 card.");
        }
        tag.write_page(3, CC_NTAG215)?; // One-time format of a factory-blank tag
        cc = CC_NTAG215;
    }
    let mut data = encode(text)?;
    while data.len() % 4 != 0 {
        data.push(0);
    }
    if data.len() > cc[2] as usize * 8 {
        bail!("The record doesn't fit on this card. Use an NTAG215.");
    }
    tag.write_page(FIRST_PAGE, [0x03, 0x00, 0xFE, 0x00])?; // Empty NDEF message while writing
    for (n, chunk) in data.chunks(4).enumerate().skip(1) {
        tag.write_page(FIRST_PAGE + n as u8, chunk.try_into()?)?;
    }
    tag.write_page(FIRST_PAGE, data[..4].try_into()?)?;
    if read_text(tag)?.as_deref() != Some(text) {
        bail!("The card didn't read back what was written");
    }
    Ok(())
}
