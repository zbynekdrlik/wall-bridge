//! Where the dashboard is, as seen from this PC and from the LAN.

use std::net::{IpAddr, UdpSocket};

/// The dashboard on this PC; it holds whatever address the network gives the PC.
pub const LOCAL_URL: &str = "http://127.0.0.1:8930/";

/// The address of this PC on the network that leads out (its LAN), read now: it can change
/// while the tray runs. Connecting a UDP socket only picks the route, nothing is sent.
pub fn lan_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("192.0.2.1", 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

/// The URL for other machines, or the local one when this PC has no network.
pub fn dashboard_url(ip: Option<IpAddr>) -> String {
    match ip {
        Some(ip) if !ip.is_unspecified() => format!("http://{ip}:8930/"),
        _ => LOCAL_URL.into(),
    }
}
