//! What phones need of systems other than Windows: which addresses of this
//! computer they can reach, and how much room there is.

use std::ffi::{CStr, CString};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// A connection of this computer.
#[derive(Clone, Debug, PartialEq)]
struct Link {
    name: String,
    ip: Ipv4Addr,
    /// Only to one other end, as a tunnel is. No phone is there.
    tunnel: bool,
}

/// Those that a phone could be on too, the likeliest first: the one that leads
/// out of this network, then real ones, unlike those of virtual machines.
fn sorted(mut links: Vec<Link>, out: Option<Ipv4Addr>, real: impl Fn(&str) -> bool) -> Vec<Ipv4Addr> {
    links.retain(|l| !l.tunnel && !l.ip.is_loopback() && !l.ip.is_link_local() && !l.ip.is_unspecified());
    links.sort_by_key(|l| (Some(l.ip) != out, !real(&l.name), !l.ip.is_private()));
    links.into_iter().map(|l| l.ip).collect()
}

/// The address that is used to get out of this network. Nothing is sent for that.
/// With a tunnel that takes everything, it is the one of the tunnel.
fn out() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

/// `real` tells by its name whether a connection has a device of its own.
pub fn addresses(real: impl Fn(&str) -> bool) -> Vec<Ipv4Addr> {
    sorted(links(), out(), real)
}

fn links() -> Vec<Link> {
    let (mut all, mut first) = (vec![], std::ptr::null_mut());
    unsafe {
        if libc::getifaddrs(&mut first) != 0 {
            return all;
        }
        let mut next = first;
        while let Some(one) = next.as_ref() {
            next = one.ifa_next;
            let has = |flag: libc::c_int| one.ifa_flags & flag as libc::c_uint != 0;
            if one.ifa_addr.is_null() || one.ifa_name.is_null() || !has(libc::IFF_UP) || !has(libc::IFF_RUNNING) {
                continue;
            }
            if libc::c_int::from((*one.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let at = one.ifa_addr.cast::<libc::sockaddr_in>().read_unaligned();
            all.push(Link {
                name: CStr::from_ptr(one.ifa_name).to_string_lossy().into_owned(),
                ip: Ipv4Addr::from(u32::from_be(at.sin_addr.s_addr)),
                tunnel: has(libc::IFF_POINTOPOINT),
            });
        }
        libc::freeifaddrs(first);
    }
    all
}

/// Bytes that the user can still write there.
pub fn free(folder: &Path) -> Option<u64> {
    let folder = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut about: libc::statvfs = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::statvfs(folder.as_ptr(), &mut about) };
    (done == 0).then(|| (about.f_bavail as u64).saturating_mul(about.f_frsize as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunnel_is_never_where_the_phone_is() {
        let link = |name: &str, ip: [u8; 4], tunnel| Link { name: name.into(), ip: ip.into(), tunnel };
        let all = vec![
            link("lo", [127, 0, 0, 1], false), link("bridge0", [172, 17, 0, 1], false), link("tun0", [10, 8, 0, 2], true),
            link("real1", [169, 254, 3, 4], false), link("real2", [192, 168, 1, 20], false),
        ];
        let real = |name: &str| name.starts_with("real");
        let (home, virt) = (Ipv4Addr::from([192, 168, 1, 20]), Ipv4Addr::from([172, 17, 0, 1]));
        // Everything goes through the tunnel, or nothing leads anywhere.
        assert_eq!(sorted(all.clone(), Some([10, 8, 0, 2].into()), real), [home, virt]);
        assert_eq!(sorted(all.clone(), None, real), [home, virt]);
        // A bridge may be how this computer is on the network.
        assert_eq!(sorted(all, Some(virt), real), [virt, home]);
    }

    #[test]
    fn this_computer_can_be_asked() {
        assert!(free(&std::env::temp_dir()).is_some_and(|f| f > 0));
        assert_eq!(free(Path::new("/no such folder")), None);
        assert!(links().iter().any(|l| l.ip.is_loopback()));
        assert!(addresses(|_| true).iter().all(|a| !a.is_loopback()));
    }
}
