use crate::remote_server::SERVICE_TYPE;
use anyhow::Result;
use log::{info, warn};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::thread;

/// A Handy transcription server discovered on the LAN over mDNS. `addr` is a
/// URL-ready host (IPv6 is bracketed); `model`/`backend` come from the TXT record.
#[derive(Clone, Debug, Serialize, Type)]
pub struct RemoteServer {
    pub name: String,
    pub addr: String,
    pub port: u16,
    pub model: Option<String>,
    pub backend: Option<String>,
}

static REGISTRY: OnceLock<Mutex<HashMap<String, RemoteServer>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, RemoteServer>> {
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Start the background mDNS browser that keeps the discovered-server registry
/// up to date. Idempotent enough to call once at startup.
pub fn start() {
    thread::spawn(|| {
        if let Err(e) = browse() {
            warn!("Handy server discovery stopped: {}", e);
        }
    });
}

fn browse() -> Result<()> {
    let mdns = ServiceDaemon::new()?;
    let rx = mdns.browse(SERVICE_TYPE)?;
    info!("Discovering Handy servers on {}", SERVICE_TYPE);

    while let Ok(event) = rx.recv() {
        match event {
            ServiceEvent::ServiceResolved(info) => {
                let ips: Vec<IpAddr> = info.addresses.iter().map(|a| a.to_ip_addr()).collect();
                let Some(addr) = url_host(&ips) else {
                    continue;
                };
                let name = instance_name(&info.fullname);
                let entry = RemoteServer {
                    name: name.clone(),
                    addr,
                    port: info.port,
                    model: info.get_property_val_str("model").map(str::to_string),
                    backend: info.get_property_val_str("backend").map(str::to_string),
                };
                info!(
                    "Discovered Handy server '{}' at {}:{}",
                    name, entry.addr, entry.port
                );
                registry().lock().unwrap().insert(name, entry);
            }
            ServiceEvent::ServiceRemoved(_ty, fullname) => {
                let name = instance_name(&fullname);
                if registry().lock().unwrap().remove(&name).is_some() {
                    info!("Handy server '{}' went away", name);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn list() -> Vec<RemoteServer> {
    let mut servers: Vec<RemoteServer> = registry().lock().unwrap().values().cloned().collect();
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    servers
}

/// Prefer a routable IPv4 address, then any non-loopback, then anything.
/// IPv6 is bracketed so it drops straight into an `http://host:port` URL.
fn url_host(ips: &[IpAddr]) -> Option<String> {
    let chosen = ips
        .iter()
        .find(|ip| ip.is_ipv4() && !ip.is_loopback())
        .or_else(|| ips.iter().find(|ip| !ip.is_loopback()))
        .or_else(|| ips.first())?;
    Some(match chosen {
        IpAddr::V6(v6) => format!("[{}]", v6),
        other => other.to_string(),
    })
}

fn instance_name(fullname: &str) -> String {
    fullname
        .split_once('.')
        .map(|(instance, _)| instance.to_string())
        .unwrap_or_else(|| fullname.to_string())
}
