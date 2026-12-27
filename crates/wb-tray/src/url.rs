//! Where the dashboard is, as seen from this PC and from the LAN.

use std::net::IpAddr;

/// The dashboard on this PC; it holds whatever address the network gives the PC.
pub const LOCAL_URL: &str = "http://127.0.0.1:8930/";

/// The URL for other machines, or the local one when this PC has no network.
pub fn dashboard_url(ip: Option<IpAddr>) -> String {
    match ip {
        Some(ip) => format!("http://{ip}:8930/"),
        _ => LOCAL_URL.into(),
    }
}
