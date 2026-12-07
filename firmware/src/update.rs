//! Firmware updates over Wi-Fi. POST /api/update with the app image (`espflash save-image`) as
//! the body writes it to the other app slot and restarts into it. If the new firmware doesn't
//! get on the Wi-Fi and start its web server, the bootloader goes back to the old one.
//! For development: anyone on the Wi-Fi can send an image. A product needs signed images.

use std::time::Duration;

use anyhow::{bail, Result};
use esp_idf_svc::http::server::EspHttpServer;
use esp_idf_svc::http::Method;
use esp_idf_svc::ota::EspOta;
use log::{info, warn};
use serde_json::json;

use crate::web;

pub fn register(server: &mut EspHttpServer<'static>) -> Result<()> {
    server.fn_handler("/api/update", Method::Post, |mut req| {
        let reply = match receive(&mut req) {
            Ok(size) => json!({"ok": true, "bytes": size}),
            Err(e) => {
                warn!("Update failed: {e:#}");
                json!({"error": format!("{e:#}")})
            }
        };
        let ok = reply["ok"] == true;
        web::send_json(req, &reply)?;
        if ok {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(1));
                crate::restart();
            });
        }
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(())
}

fn receive(req: &mut web::Req) -> Result<usize> {
    let expected: usize = req.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if expected == 0 {
        bail!("send the firmware image as the request body");
    }
    let mut ota = EspOta::new()?;
    let mut update = ota.initiate_update()?;
    info!("Receiving a firmware update ({expected} bytes)...");
    let mut buf = vec![0u8; 4096];
    let mut size = 0;
    while size < expected {
        let n = match req.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = update.abort();
                bail!("upload stopped after {size} bytes: {e:?}");
            }
        };
        if let Err(e) = update.write(&buf[..n]) {
            let _ = update.abort();
            bail!("not a firmware image for this player ({e})");
        }
        size += n;
    }
    if size < expected {
        let _ = update.abort();
        bail!("upload stopped after {size} of {expected} bytes");
    }
    update.complete()?; // Checks the image and boots it next time
    info!("Update received ({size} bytes). Restarting into it.");
    Ok(size)
}

/// Called once the firmware is on the Wi-Fi with its web server up: keeps it. Until then,
/// a restart (crash, power cut) goes back to the previous firmware.
pub fn keep_running_firmware() {
    match EspOta::new().and_then(|mut ota| ota.mark_running_slot_valid()) {
        Ok(()) => {}
        Err(e) => warn!("Couldn't mark this firmware as good: {e}"),
    }
}
