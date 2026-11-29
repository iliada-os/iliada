//! Paired devices: their names and the certificates stored when they were
//! paired (`trusted.json`, readable by this person only).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paired {
    pub name: String,
    pub device_type: Option<String>,
    /// The certificate (DER, hex) every later connection must present.
    pub cert: String,
}

impl Paired {
    pub fn cert(&self) -> Option<CertificateDer<'static>> {
        hex::decode(&self.cert).ok().map(CertificateDer::from)
    }
}

#[derive(Debug, Default)]
pub struct Trust {
    path: PathBuf,
    devices: BTreeMap<String, Paired>,
}

impl Trust {
    pub fn load(dir: &Path) -> Trust {
        let path = dir.join("trusted.json");
        let devices = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Trust { path, devices }
    }

    pub fn get(&self, device_id: &str) -> Option<&Paired> {
        self.devices.get(device_id)
    }

    pub fn devices(&self) -> &BTreeMap<String, Paired> {
        &self.devices
    }

    pub fn pair(&mut self, device_id: &str, paired: Paired) -> Result<()> {
        self.devices.insert(device_id.to_owned(), paired);
        self.save()
    }

    pub fn forget(&mut self, device_id: &str) -> Result<()> {
        if self.devices.remove(device_id).is_some() {
            self.save()?;
        }
        Ok(())
    }

    fn save(&self) -> Result<()> {
        let json = serde_json::to_vec_pretty(&self.devices)?;
        crate::identity::write_private(&self.path, &json).context("saving the paired devices")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_persist_and_can_be_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Trust::load(dir.path());
        let p = Paired { name: "Phone".into(), device_type: Some("phone".into()), cert: hex::encode([1u8, 2, 3]) };
        t.pair("a", p.clone()).unwrap();
        let again = Trust::load(dir.path());
        assert_eq!(again.get("a"), Some(&p));
        assert_eq!(again.get("a").unwrap().cert().unwrap().as_ref(), &[1, 2, 3]);
        let mut t = again;
        t.forget("a").unwrap();
        assert!(Trust::load(dir.path()).get("a").is_none());
    }
}
