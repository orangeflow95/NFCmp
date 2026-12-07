//! A small HTTP client: one request, the whole reply.

use std::time::Duration;

use anyhow::{anyhow, Result};
use esp_idf_svc::http::client::{Configuration, EspHttpConnection};
use esp_idf_svc::http::Method;
use serde_json::Value;

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Result<Value> {
        serde_json::from_slice(&self.body).map_err(|e| anyhow!("unreadable reply ({e})"))
    }
}

const MAX_BODY: usize = 512 * 1024; // Jellyfin's /Sessions can be long; PSRAM has room

pub fn request(method: Method, url: &str, headers: &[(&str, &str)], body: &[u8], timeout: Duration) -> Result<Reply> {
    let mut conn = EspHttpConnection::new(&Configuration {
        timeout: Some(timeout),
        crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach), // plex.tv is HTTPS
        buffer_size: Some(2048),
        ..Default::default()
    })?;
    let length = body.len().to_string();
    let mut all: Vec<(&str, &str)> = headers.to_vec();
    if method != Method::Get {
        all.push(("Content-Length", &length));
    }
    conn.initiate_request(method, url, &all)?;
    if !body.is_empty() {
        conn.write_all(body)?;
    }
    conn.initiate_response()?;
    let status = conn.status();
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        let n = conn.read(&mut buf)?;
        if n == 0 || out.len() > MAX_BODY {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(Reply { status, body: out })
}

pub fn get(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<Reply> {
    request(Method::Get, url, headers, &[], timeout)
}
