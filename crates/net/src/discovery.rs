//! mDNS (Bonjour) advertisement and discovery of other Baton computers.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};

use baton_core::protocol::{MDNS_SERVICE, Os};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::sync::mpsc;

use crate::{Identity, NetError};

/// A Baton computer seen on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub device_id: String,
    pub name: String,
    pub os: Os,
    pub version: String,
    /// First 16 hex digits of its certificate fingerprint.
    pub fp_prefix: String,
    pub addrs: Vec<SocketAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryEvent {
    Found(Found),
    Lost(String),
}

pub struct Discovery {
    daemon: ServiceDaemon,
    fullname: String,
    instance: String,
    host: String,
    port: u16,
    identity_fp: String,
    device_id: String,
}

fn props(device_id: &str, name: &str, fp: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert("id".into(), device_id.to_string());
    m.insert("n".into(), name.chars().take(60).collect());
    m.insert("os".into(), Os::current().as_str().into());
    m.insert("v".into(), baton_core::APP_VERSION.into());
    m.insert("fp".into(), fp.chars().take(16).collect());
    m
}

impl Discovery {
    pub fn start(
        identity: &Identity,
        name: &str,
        port: u16,
        tx: mpsc::UnboundedSender<DiscoveryEvent>,
    ) -> Result<Self, NetError> {
        let daemon = ServiceDaemon::new().map_err(|e| NetError::Discovery(e.to_string()))?;
        let instance = identity.device_id[..16].to_string();
        let host = format!("baton-{}.local.", &identity.device_id[..8]);
        let info = ServiceInfo::new(
            MDNS_SERVICE,
            &instance,
            &host,
            "",
            port,
            props(&identity.device_id, name, &identity.fingerprint),
        )
        .map_err(|e| NetError::Discovery(e.to_string()))?
        .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon
            .register(info)
            .map_err(|e| NetError::Discovery(e.to_string()))?;

        let rx = daemon
            .browse(MDNS_SERVICE)
            .map_err(|e| NetError::Discovery(e.to_string()))?;
        let own = identity.device_id.clone();
        std::thread::Builder::new()
            .name("baton-mdns".into())
            .spawn(move || {
                // fullname -> device id, to report removals.
                let mut names: HashMap<String, String> = HashMap::new();
                while let Ok(ev) = rx.recv() {
                    match ev {
                        ServiceEvent::ServiceResolved(info) => {
                            let txt = &info.txt_properties;
                            let Some(id) = txt.get_property_val_str("id").map(str::to_string)
                            else {
                                continue;
                            };
                            if id == own {
                                continue;
                            }
                            let mut addrs: Vec<SocketAddr> = info
                                .get_addresses_v4()
                                .into_iter()
                                .filter(|a| !a.is_loopback() && !a.is_link_local())
                                .map(|a| SocketAddr::new(IpAddr::V4(a), info.get_port()))
                                .collect();
                            addrs.sort();
                            if addrs.is_empty() {
                                continue;
                            }
                            names.insert(info.get_fullname().to_string(), id.clone());
                            let found = Found {
                                device_id: id,
                                name: txt
                                    .get_property_val_str("n")
                                    .unwrap_or("Computer")
                                    .to_string(),
                                os: Os::parse(txt.get_property_val_str("os").unwrap_or("")),
                                version: txt.get_property_val_str("v").unwrap_or("").to_string(),
                                fp_prefix: txt.get_property_val_str("fp").unwrap_or("").to_string(),
                                addrs,
                            };
                            if tx.send(DiscoveryEvent::Found(found)).is_err() {
                                break;
                            }
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            if let Some(id) = names.remove(&fullname) {
                                if tx.send(DiscoveryEvent::Lost(id)).is_err() {
                                    break;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|e| NetError::Discovery(e.to_string()))?;

        Ok(Self {
            daemon,
            fullname,
            instance,
            host,
            port,
            identity_fp: identity.fingerprint.clone(),
            device_id: identity.device_id.clone(),
        })
    }

    /// Re-advertise with a new computer name.
    pub fn set_name(&self, name: &str) {
        let _ = self.daemon.unregister(&self.fullname);
        if let Ok(info) = ServiceInfo::new(
            MDNS_SERVICE,
            &self.instance,
            &self.host,
            "",
            self.port,
            props(&self.device_id, name, &self.identity_fp),
        ) {
            let _ = self.daemon.register(info.enable_addr_auto());
        }
    }

    pub fn shutdown(&self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}
