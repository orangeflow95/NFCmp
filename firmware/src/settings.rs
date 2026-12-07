//! The player's settings, stored as one JSON document in NVS
//! (wifi_ssid, wifi_password, tv, tv_ip, tv_name, tv_mac, tv_paired, media_server,
//! server_url, server_user, server_token, server_password). Holds real secrets: never log it.

use anyhow::Result;
use esp_idf_svc::nvs::{EspNvs, EspNvsPartition, NvsDefault};
use serde_json::{Map, Value};

const NAMESPACE: &str = "nfcmp";
const KEY: &str = "settings";
const MAX_LEN: usize = 8192;

pub struct Settings {
    nvs: EspNvs<NvsDefault>,
    pub values: Map<String, Value>,
}

impl Settings {
    pub fn load(partition: EspNvsPartition<NvsDefault>) -> Result<Self> {
        let nvs = EspNvs::new(partition, NAMESPACE, true)?;
        let mut buf = vec![0u8; MAX_LEN];
        let values = match nvs.get_raw(KEY, &mut buf)? {
            Some(bytes) => serde_json::from_slice::<Map<String, Value>>(bytes).unwrap_or_default(),
            None => Map::new(),
        };
        let mut settings = Settings { nvs, values };
        settings.migrate();
        Ok(settings)
    }

    /// Settings saved before the player supported other TVs had roku_ip.
    fn migrate(&mut self) {
        if let Some(ip) = self.values.remove("roku_ip") {
            self.values.entry("tv").or_insert_with(|| Value::from("roku"));
            self.values.entry("tv_ip").or_insert(ip);
        }
    }

    pub fn save(&mut self) -> Result<()> {
        let bytes = serde_json::to_vec(&self.values)?;
        self.nvs.set_raw(KEY, &bytes)?;
        Ok(())
    }

    /// A string setting, None if missing or empty.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
    }

    pub fn flag(&self, key: &str) -> bool {
        self.values.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.values.insert(key.to_string(), value.into());
    }

    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    /// Another NVS document (the cards list, the Google TV identity).
    pub fn load_blob(&self, key: &str) -> Option<Vec<u8>> {
        let len = self.nvs.blob_len(key).ok()??;
        let mut buf = vec![0u8; len];
        self.nvs.get_blob(key, &mut buf).ok()?.map(|b| b.to_vec())
    }

    pub fn save_blob(&mut self, key: &str, data: &[u8]) -> Result<()> {
        self.nvs.set_blob(key, data)?;
        Ok(())
    }

    /// Restart into Wi-Fi setup on the next boot (the app's "Move to another Wi-Fi").
    pub fn request_setup(&mut self) -> Result<()> {
        self.nvs.set_u8("setup", 1)?;
        Ok(())
    }

    /// True once after request_setup().
    pub fn take_setup_request(&mut self) -> Result<bool> {
        let wanted = self.nvs.get_u8("setup")?.unwrap_or(0) == 1;
        if wanted {
            self.nvs.remove("setup")?;
        }
        Ok(wanted)
    }
}
