//! Which address of this computer a phone can reach, on a Mac and on Linux.

use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// An address of a network card.
struct Card {
    name: String,
    ip: Ipv4Addr,
    /// It leads to one other end only, as the tunnel of a VPN does.
    tunnel: bool,
}

/// The address that is used to get out of this network, or that of a card here
/// while a VPN has taken its place.
pub fn addresses() -> Vec<Ipv4Addr> {
    pick(outward(), &cards()).into_iter().collect()
}

/// Nothing is sent for that.
fn outward() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn pick(outward: Option<Ipv4Addr>, cards: &[Card]) -> Option<Ipv4Addr> {
    let tunnel = |ip| cards.iter().any(|c| c.ip == ip && c.tunnel);
    if let Some(ip) = outward.filter(|ip| !tunnel(*ip)) {
        return Some(ip);
    }
    // Wi-Fi and cable, and not what virtual machines and containers make up.
    let real = |c: &&Card| !c.tunnel && c.ip.is_private() && ["en", "eth", "wl"].iter().any(|p| c.name.starts_with(p));
    cards.iter().find(real).map(|c| c.ip).or(outward)
}

/// The addresses of all cards that are up.
fn cards() -> Vec<Card> {
    let mut all = vec![];
    let mut first = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut first) } != 0 {
        return all;
    }
    let mut at = first;
    while let Some(card) = unsafe { at.as_ref() } {
        at = card.ifa_next;
        let Some(address) = (unsafe { card.ifa_addr.as_ref() }) else { continue };
        let is = |flag: libc::c_int| card.ifa_flags as libc::c_int & flag != 0;
        if i32::from(address.sa_family) != libc::AF_INET || !is(libc::IFF_UP) || is(libc::IFF_LOOPBACK) {
            continue;
        }
        let address = unsafe { &*card.ifa_addr.cast::<libc::sockaddr_in>() };
        all.push(Card {
            name: unsafe { CStr::from_ptr(card.ifa_name) }.to_string_lossy().into_owned(),
            ip: Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr)),
            tunnel: is(libc::IFF_POINTOPOINT),
        });
    }
    unsafe { libc::freeifaddrs(first) };
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vpn_does_not_take_the_place_of_the_network() {
        let here = Ipv4Addr::new(192, 168, 1, 4);
        let vpn = Ipv4Addr::new(10, 8, 0, 2);
        let card = |name: &str, ip, tunnel| Card { name: name.into(), ip, tunnel };
        let cards = [card("utun4", vpn, true), card("bridge100", Ipv4Addr::new(192, 168, 64, 1), false), card("en0", here, false)];
        assert_eq!(pick(Some(vpn), &cards), Some(here));
        assert_eq!(pick(Some(here), &cards), Some(here));
        // No way out, but still a network.
        assert_eq!(pick(None, &cards), Some(here));
        // Nothing better is known.
        assert_eq!(pick(Some(vpn), &cards[..2]), Some(vpn));
        assert_eq!(pick(None, &[]), None);
    }

    #[test]
    fn the_cards_of_this_computer_are_read() {
        assert!(cards().iter().all(|c| !c.name.is_empty() && !c.ip.is_loopback()));
    }
}
