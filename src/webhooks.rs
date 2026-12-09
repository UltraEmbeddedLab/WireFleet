//! Webhooks go from the server to a URL a workspace's manager typed, so unless the instance allows
//! it, they may only reach public addresses: otherwise anyone who can sign up could make the server
//! call itself, cloud metadata endpoints, or other machines on its network.
//!
//! The check happens on the addresses the request connects to, not on the URL's text, so a name
//! that resolves to a private address, or starts doing so later, is refused as well. Webhooks don't
//! follow redirects, which could lead anywhere.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use laravel::config::Section;
use laravel::http::client::reqwest::dns::{Addrs, Name, Resolve, Resolving};
use laravel::http::client::{self, PendingRequest, reqwest};

/// Where trigger webhooks may go.
#[derive(Debug, Clone, Section)]
pub struct Webhooks {
    /// Lets webhooks reach loopback, private and link-local addresses, such as a home automation
    /// server on the same network. Leave it off when people you don't trust can sign up.
    #[env("WEBHOOK_ALLOW_PRIVATE", default = false)]
    pub allow_private: bool,
}

/// A `POST` to a webhook, refused when it would reach an address that isn't public.
pub fn post(url: &str) -> laravel::Result<PendingRequest> {
    let request = client::post(url).configure_transport(|transport| {
        let transport = transport.redirect(reqwest::redirect::Policy::none());
        match allows_private() {
            true => transport,
            false => transport.no_proxy().dns_resolver(Arc::new(PublicOnly)),
        }
    });
    if allows_private() {
        return Ok(request);
    }

    // Names go through `PublicOnly`; addresses written in the URL never reach a resolver...
    let url = reqwest::Url::parse(url)?;
    let host = url.host_str().unwrap_or_default();
    let literal = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>();
    if literal.is_ok_and(|ip| !is_public(ip)) {
        return Err(laravel::Error::msg("webhooks may only reach public addresses"));
    }

    Ok(request)
}

fn allows_private() -> bool {
    laravel::config().section::<Webhooks>().allow_private
}

/// Resolves names like the system does, keeping only public addresses.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err(format!("{} has no public address", name.as_str()).into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

/// Whether an address is on the public internet, rather than this machine, a private network, or
/// a range reserved for something else.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(mapped) => is_public_v4(mapped),
            None => is_public_v6(ip),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        // Shared address space for carrier-grade NAT (100.64.0.0/10)...
        || (a == 100 && (64..128).contains(&b))
        // Protocol assignments (192.0.0.0/24) and benchmarking (198.18.0.0/15)...
        || (a == 192 && b == 0 && ip.octets()[2] == 0)
        || (a == 198 && (18..20).contains(&b))
        // Reserved for future use (240.0.0.0/4)...
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        // Unique local (fc00::/7) and link-local (fe80::/10) addresses...
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
        // Documentation (2001:db8::/32)...
        || (first == 0x2001 && ip.segments()[1] == 0x0db8)
        // IPv4-compatible and NAT64 addresses carry an IPv4 address this check can't see...
        || ip.segments()[..6] == [0; 6]
        || (first == 0x0064 && ip.segments()[1] == 0xff9b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_public() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.0.205",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private} isn't public");
        }

        for public in ["1.1.1.1", "93.184.215.14", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
            assert!(is_public(public.parse().unwrap()), "{public} is public");
        }
    }
}
