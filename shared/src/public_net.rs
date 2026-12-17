//! Which addresses a page fetch may reach, shared so `bla` and the desktop app refuse the same ones. A model can be
//! led to any address, so only the public internet counts: nothing on this computer, its network or the provider's,
//! and no address that only names one of those in another form (IPv4 inside IPv6, 6to4, NAT64).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether an address is on the public internet.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0                                       // this network
        || a == 10                                 // private
        || (a == 100 && (64..=127).contains(&b))   // carrier-grade NAT
        || a == 127                                // loopback
        || (a == 169 && b == 254)                  // link-local, cloud metadata
        || (a == 172 && (16..=31).contains(&b))    // private
        || (a == 192 && b == 0 && c == 0)          // protocol assignments
        || (a == 192 && b == 0 && c == 2)          // documentation
        || (a == 192 && b == 88 && c == 99)        // 6to4 relay
        || (a == 192 && b == 168)                  // private
        || (a == 198 && (18..=19).contains(&b))    // benchmarking
        || (a == 198 && b == 51 && c == 100)       // documentation
        || (a == 203 && b == 0 && c == 113)        // documentation
        || a >= 224) // multicast, reserved, broadcast
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let v4 = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
    // An IPv4 address written as IPv6 goes where the IPv4 address goes.
    if let Some(inner) = ip.to_ipv4_mapped() {
        return is_public_v4(inner);
    }
    if s[..6] == [0; 6] {
        // ::, ::1 and the old IPv4-compatible form.
        return s[6] != 0 && is_public_v4(v4(s[6], s[7]));
    }
    if s[0] == 0x64 && s[1] == 0xff9b {
        // NAT64, well-known (64:ff9b::/96) and local (64:ff9b:1::/48).
        return s[2] == 0 && s[3..6] == [0; 3] && is_public_v4(v4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        // 6to4 carries the IPv4 address it reaches.
        return is_public_v4(v4(s[1], s[2]));
    }
    !(s[0] == 0x0100 && s[1..4] == [0; 3]          // discard
        || s[0] == 0x2001 && s[1] < 0x0200         // Teredo, benchmarking, ORCHID and other special ranges
        || s[0] == 0x2001 && s[1] == 0x0db8        // documentation
        || s[0] == 0x3fff && s[1] < 0x1000         // documentation
        || s[0] & 0xfe00 == 0xfc00                 // unique local
        || s[0] & 0xffc0 == 0xfe80                 // link-local
        || s[0] & 0xffc0 == 0xfec0                 // site-local
        || s[0] & 0xff00 == 0xff00) // multicast
}

/// Whether a host, as written in an address, may be fetched before it is looked up: no local names and no address
/// literal outside the public internet. A name passing this must still resolve to public addresses only.
pub fn is_public_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host == "localhost" || [".local", ".localhost", ".internal", ".lan", ".home.arpa", ".intranet", ".corp"].iter().any(|s| host.ends_with(s)) {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => is_public_ip(ip),
        // A bare name like "intranet" resolves through local search domains; digits alone are an address in disguise.
        Err(_) => host.contains('.') && !host.split('.').all(is_number),
    }
}

/// A label some resolvers read as part of an address: 127, 0177, 0x7f.
fn is_number(label: &str) -> bool {
    match label.strip_prefix("0x") {
        Some(hex) => hex.chars().all(|c| c.is_ascii_hexdigit()),
        None => !label.is_empty() && label.chars().all(|c| c.is_ascii_digit()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_in_every_form_are_refused() {
        for ip in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "192.0.0.8", "198.18.0.1",
            "240.0.0.1", "255.255.255.255", "224.0.0.1", "::", "::1", "::127.0.0.1", "::ffff:10.0.0.1", "64:ff9b::7f00:1", "64:ff9b:1::1",
            "2002:7f00:1::", "2002:c0a8:101::1", "fc00::1", "fd12::1", "fe80::1", "fec0::1", "ff02::1", "2001:db8::1", "2001::1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "134.94.0.1", "2a00:1450:4001::1", "64:ff9b::808:808", "2002:808:808::1", "::ffff:8.8.8.8"] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn local_names_are_refused_before_lookup() {
        for host in ["localhost", "printer.local", "x.internal", "nas.lan", "intranet", "127.0.0.1", "[::1]", "2130706433", "0x7f.1", "017700000001", "example.org."] {
            assert_eq!(is_public_host(host), host == "example.org.", "{host}");
        }
        assert!(is_public_host("[2a00:1450:4001::1]"));
        assert!(is_public_host("fz-juelich.de"));
        assert!(is_public_host("cafe.de"));
        assert!(is_public_host("1and1.de"));
        assert!(!is_public_host("0x7f.0.0.1"));
    }
}
