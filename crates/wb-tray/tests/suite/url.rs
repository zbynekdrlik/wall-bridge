//! The addresses the tray opens and copies: the PC's own, never a fixed one.
use std::net::{IpAddr, Ipv4Addr};
use wb_tray::url::{dashboard_url, LOCAL_URL};

#[test]
fn the_copied_url_has_the_address_of_this_pc() {
    let ip = IpAddr::V4(Ipv4Addr::new(10, 77, 9, 21));
    assert_eq!(dashboard_url(Some(ip)), "http://10.77.9.21:8930/");
}

#[test]
fn without_a_network_it_is_the_local_page() {
    assert_eq!(dashboard_url(None), LOCAL_URL);
    assert_eq!(
        dashboard_url(Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED))),
        LOCAL_URL
    );
}
