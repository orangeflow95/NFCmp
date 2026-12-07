//! Minimal PN532 driver over I2C: read a card's UID, and read or
//! write NTAG pages through InDataExchange on the card the last read_uid() found.

use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use esp_idf_svc::hal::delay::BLOCK;
use esp_idf_svc::hal::i2c::I2cDriver;

use crate::card::Tag;

const ADDR: u8 = 0x24;
const HOST_TO_PN532: u8 = 0xD4;
const PN532_TO_HOST: u8 = 0xD5;
const ACK: [u8; 6] = [0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00];

const CMD_GET_FIRMWARE_VERSION: u8 = 0x02;
const CMD_SAM_CONFIGURATION: u8 = 0x14;
const CMD_RF_CONFIGURATION: u8 = 0x32;
const CMD_IN_LIST_PASSIVE_TARGET: u8 = 0x4A;
const CMD_IN_DATA_EXCHANGE: u8 = 0x40;

const NTAG_READ: u8 = 0x30; // Returns 4 pages (16 bytes)
const NTAG_WRITE: u8 = 0xA2; // Writes 1 page (4 bytes)

/// Frees an I2C bus left mid-transfer: the ESP32 can restart while the PN532 is sending, and the
/// PN532 (still powered) then holds SDA low until it gets the rest of its clock pulses.
pub fn recover_bus(sda: &mut (impl esp_idf_svc::hal::gpio::OutputPin + esp_idf_svc::hal::gpio::InputPin), scl: &mut (impl esp_idf_svc::hal::gpio::OutputPin + esp_idf_svc::hal::gpio::InputPin)) -> Result<()> {
    use esp_idf_svc::hal::gpio::{PinDriver, Pull};
    let mut sda = PinDriver::input(sda)?;
    sda.set_pull(Pull::Up)?;
    let mut scl = PinDriver::input_output_od(scl)?;
    scl.set_pull(Pull::Up)?;
    let delay = || esp_idf_svc::hal::delay::Ets::delay_us(5);
    scl.set_high()?;
    delay();
    let stuck = sda.is_low() || scl.is_low();
    for _ in 0..18 {
        if sda.is_high() && scl.is_high() {
            break;
        }
        scl.set_low()?;
        delay();
        scl.set_high()?;
        delay();
    }
    if stuck {
        log::info!("I2C bus was stuck; now SDA {}, SCL {}", if sda.is_high() { "high" } else { "LOW" }, if scl.is_high() { "high" } else { "LOW" });
    }
    Ok(())
}

pub struct Pn532 {
    i2c: I2cDriver<'static>,
    pub firmware: String,
}

impl Pn532 {
    pub fn new(i2c: I2cDriver<'static>) -> Result<Self> {
        let mut reader = Pn532 { i2c, firmware: String::new() };
        // The PN532 can ignore the first few messages while it wakes up
        let mut version = None;
        for attempt in 0..10 {
            match reader.call(CMD_GET_FIRMWARE_VERSION, &[], Duration::from_secs(1)) {
                Ok(v) => {
                    version = Some(v);
                    break;
                }
                Err(e) => log::info!("PN532 attempt {attempt}: {e:?}"),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let v = version.ok_or_else(|| anyhow!("PN532 not found. Check the wiring and that the board's switches are set to I2C."))?;
        if v.len() >= 3 {
            reader.firmware = format!("PN5{:02x} v{}.{}", v[0], v[1], v[2]);
        }
        reader.call(CMD_SAM_CONFIGURATION, &[0x01, 0x14, 0x01], Duration::from_secs(1))?; // Normal mode
        // Look for a card a couple of times, then report "no card" instead of waiting forever
        reader.call(CMD_RF_CONFIGURATION, &[0x05, 0xFF, 0x01, 0x02], Duration::from_secs(1))?;
        Ok(reader)
    }

    /// The UID of a card on the reader as upper-case hex, or None.
    pub fn read_uid(&mut self) -> Option<String> {
        let data = self.call(CMD_IN_LIST_PASSIVE_TARGET, &[0x01, 0x00], Duration::from_secs(1)).ok()?; // 1 card, ISO14443A
        if data.len() < 6 || data[0] == 0 {
            return None;
        }
        let uid_len = data[5] as usize;
        Some(data.get(6..6 + uid_len)?.iter().map(|b| format!("{b:02X}")).collect())
    }

    fn exchange(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let mut params = vec![0x01]; // Target 1
        params.extend_from_slice(data);
        let resp = self.call(CMD_IN_DATA_EXCHANGE, &params, Duration::from_secs(1))?;
        if resp.is_empty() || resp[0] & 0x3F != 0 {
            bail!("Card didn't answer. Hold it still on the reader.");
        }
        Ok(resp[1..].to_vec())
    }

    /// Sends a command and returns the response data.
    fn call(&mut self, cmd: u8, params: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let mut body = vec![HOST_TO_PN532, cmd];
        body.extend_from_slice(params);
        let len = body.len() as u8;
        let mut frame = vec![0x00, 0x00, 0xFF, len, len.wrapping_neg()];
        frame.extend_from_slice(&body);
        frame.push(body.iter().fold(0u8, |a, b| a.wrapping_add(*b)).wrapping_neg());
        frame.push(0x00);
        self.i2c.write(ADDR, &frame, BLOCK)?;

        if !self.wait_ready(timeout) || self.read(ACK.len())? != ACK {
            bail!("PN532 did not acknowledge command");
        }
        if !self.wait_ready(timeout) {
            bail!("PN532 response timed out");
        }
        // Response frame: 00 00 FF LEN LCS D5 CMD+1 DATA... DCS 00
        let resp = self.read(32)?;
        let i = resp.windows(2).position(|w| w == [0x00, 0xFF]).ok_or_else(|| anyhow!("PN532 sent a bad frame"))?;
        if i + 4 >= resp.len() {
            bail!("PN532 sent a bad frame");
        }
        let length = resp[i + 2] as usize;
        if (resp[i + 2].wrapping_add(resp[i + 3])) != 0 || i + 5 + length > resp.len() {
            bail!("PN532 sent a bad frame length");
        }
        let body = &resp[i + 4..i + 4 + length];
        if body.iter().fold(resp[i + 4 + length], |a, b| a.wrapping_add(*b)) != 0 {
            bail!("PN532 sent a bad checksum");
        }
        if body.len() < 2 || body[0] != PN532_TO_HOST || body[1] != cmd + 1 {
            bail!("PN532 sent an unexpected response");
        }
        Ok(body[2..].to_vec())
    }

    /// Polls the status byte until the PN532 has data for us.
    fn wait_ready(&mut self, timeout: Duration) -> bool {
        let start = Instant::now();
        let mut status = [0u8; 1];
        while start.elapsed() < timeout {
            // The PN532 doesn't answer on I2C while it's busy
            if self.i2c.read(ADDR, &mut status, 20).is_ok() && status[0] & 0x01 != 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Every I2C read starts with a status byte, so skip it.
    fn read(&mut self, n: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; n + 1];
        self.i2c.read(ADDR, &mut buf, BLOCK)?;
        Ok(buf[1..].to_vec())
    }
}

impl Tag for Pn532 {
    fn read_pages(&mut self, page: u8) -> Result<[u8; 16]> {
        let data = self.exchange(&[NTAG_READ, page])?;
        data.get(..16).and_then(|d| d.try_into().ok()).ok_or_else(|| anyhow!("Card sent a short read"))
    }

    fn write_page(&mut self, page: u8, data: [u8; 4]) -> Result<()> {
        self.exchange(&[NTAG_WRITE, page, data[0], data[1], data[2], data[3]])?;
        Ok(())
    }
}

/// Reports each tap once, even if the card stays on the reader. The card has to leave the
/// reader for more than a second before the same card counts again.
pub struct TapReader {
    last_uid: Option<String>,
    last_seen: Instant,
}

impl TapReader {
    pub fn new() -> Self {
        TapReader { last_uid: None, last_seen: Instant::now() }
    }

    pub fn poll(&mut self, reader: &mut Pn532) -> Option<String> {
        let Some(uid) = reader.read_uid() else {
            if self.last_seen.elapsed() > Duration::from_secs(1) {
                self.last_uid = None; // The card was removed
            }
            return None;
        };
        self.last_seen = Instant::now();
        if self.last_uid.as_deref() == Some(uid.as_str()) {
            return None;
        }
        self.last_uid = Some(uid.clone());
        Some(uid)
    }
}
