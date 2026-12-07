//! Shared HTTP helpers for the setup portal and the player's API.

use anyhow::Result;
use esp_idf_svc::http::server::{EspHttpConnection, Request};
use esp_idf_svc::io::Write;
use serde_json::Value;
use std::collections::HashMap;

/// color-scheme makes the page follow the phone's light or dark mode; .h is a hint, .e an error.
pub const PAGE_HEAD: &str = r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">
<meta name=color-scheme content="light dark"><title>NFCMP</title><style>:root{color-scheme:light dark}
body{font-family:-apple-system,sans-serif;max-width:30em;margin:2em auto;padding:0 1em}
.t{font-size:1.1em;width:100%;padding:.6em;margin:.4em 0;box-sizing:border-box}label{display:inline-block;margin:.5em 1em .5em 0}
.h{color:#666;font-size:.9em;margin:.2em 0 1em}h3{margin:1.5em 0 .3em}.e{color:#c00}
@media (prefers-color-scheme:dark){.h{color:#aaa}.e{color:#ff6b6b}}</style>"#;

pub type Req<'a, 'b> = Request<&'a mut EspHttpConnection<'b>>;

pub fn unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// URL-encodes a value for a query string.
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse_form(text: &str) -> HashMap<String, String> {
    text.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (unquote(k), unquote(v)))
        .collect()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The request's path without the query string.
pub fn path(req: &Req) -> String {
    req.uri().split('?').next().unwrap_or("/").to_string()
}

/// The query string merged with a form-encoded body.
pub fn form(req: &mut Req) -> Result<HashMap<String, String>> {
    let mut fields = parse_form(req.uri().split_once('?').map(|(_, q)| q).unwrap_or(""));
    let mut body = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = req.read(&mut buf)?;
        if n == 0 || body.len() > 8192 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    fields.extend(parse_form(&String::from_utf8_lossy(&body)));
    Ok(fields)
}

pub fn send_json(req: Req, value: &Value) -> Result<()> {
    let mut resp = req.into_response(200, None, &[("Content-Type", "application/json"), ("Connection", "close")])?;
    resp.write_all(value.to_string().as_bytes())?;
    Ok(())
}

pub fn send_page(req: Req, body: &str) -> Result<()> {
    let mut resp = req.into_response(200, None, &[("Content-Type", "text/html; charset=utf-8"), ("Connection", "close")])?;
    resp.write_all(PAGE_HEAD.as_bytes())?;
    resp.write_all(body.as_bytes())?;
    Ok(())
}

pub fn redirect(req: Req, to: &str) -> Result<()> {
    req.into_response(302, Some("Found"), &[("Location", to), ("Connection", "close")])?;
    Ok(())
}
