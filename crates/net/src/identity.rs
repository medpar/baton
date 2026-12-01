//! Device identity: id, Ed25519 key and a long-lived self-signed certificate.

use std::fs;
use std::path::Path;

use baton_core::protocol::{fingerprint, new_device_id};

use crate::NetError;

#[derive(Clone)]
pub struct Identity {
    pub device_id: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("device_id", &self.device_id)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    fs::write(path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> Result<Self, NetError> {
        fs::create_dir_all(dir)?;
        let id_path = dir.join("device_id");
        let cert_path = dir.join("identity.der");
        let key_path = dir.join("identity.key");
        if let (Ok(id), Ok(cert_der), Ok(key_der)) = (
            fs::read_to_string(&id_path),
            fs::read(&cert_path),
            fs::read(&key_path),
        ) {
            let id = id.trim().to_string();
            if id.len() == 32
                && rcgen::KeyPair::try_from(key_der.as_slice()).is_ok()
                && !cert_der.is_empty()
            {
                let fingerprint = fingerprint(&cert_der);
                return Ok(Self {
                    device_id: id,
                    cert_der,
                    key_der,
                    fingerprint,
                });
            }
            tracing::warn!("stored identity is invalid; creating a new one");
        }
        let device_id = new_device_id();
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519)
            .map_err(|e| NetError::Cert(e.to_string()))?;
        let mut params = rcgen::CertificateParams::new(vec!["baton".to_string()])
            .map_err(|e| NetError::Cert(e.to_string()))?;
        params.distinguished_name.push(
            rcgen::DnType::CommonName,
            format!("Baton {}", &device_id[..8]),
        );
        params.not_before = rcgen::date_time_ymd(2025, 1, 1);
        params.not_after = rcgen::date_time_ymd(2125, 1, 1);
        let cert = params
            .self_signed(&key)
            .map_err(|e| NetError::Cert(e.to_string()))?;
        let cert_der = cert.der().to_vec();
        let key_der = key.serialize_der();
        write_private(&key_path, &key_der)?;
        fs::write(&cert_path, &cert_der)?;
        fs::write(&id_path, &device_id)?;
        let fingerprint = fingerprint(&cert_der);
        Ok(Self {
            device_id,
            cert_der,
            key_der,
            fingerprint,
        })
    }

    /// Short human-readable fingerprint, e.g. `3f2a 9c1d 77e0`.
    pub fn short_fingerprint(&self) -> String {
        short(&self.fingerprint)
    }
}

pub fn short(fp: &str) -> String {
    fp.chars()
        .take(12)
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}
