//! Addresses of services, compared the way that decides where a sign-in may be sent.

/// The scheme with the host and port of `url`, and its path without a query; none for one that names a user or is no
/// web address.
pub fn split(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http") {
        return None;
    }
    let rest = rest.split(['?', '#']).next()?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let usual = if scheme == "https" { ":443" } else { ":80" };
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix(usual).unwrap_or(&host);
    let is_plain = |letter: char| !letter.is_whitespace() && !letter.is_control() && !matches!(letter, '@' | '\\');
    (!host.is_empty() && host.chars().all(is_plain)).then(|| (format!("{scheme}://{host}"), path.to_owned()))
}

/// The host of `url` with its port, as a person reads whose address it is, or `url` where it has none.
pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit('@').next().unwrap_or(host)
}

pub fn is_https(url: &str) -> bool {
    split(url).is_some_and(|(origin, _)| origin.starts_with("https://"))
}

/// Whether `resource`, as a service calls itself, stands for `url`: the same address or one above it on the same host.
pub fn belongs(url: &str, resource: &str) -> bool {
    let (Some((own, path)), Some((origin, above))) = (split(url), split(resource)) else {
        return false;
    };
    let (path, above) = (path.trim_end_matches('/'), above.trim_end_matches('/'));
    let below = path.strip_prefix(above);
    own == origin && below.is_some_and(|below| below.is_empty() || below.starts_with('/'))
}

/// The host of `url` alone, without its port and the brackets of a number.
pub(crate) fn bare_host(url: &str) -> Option<String> {
    let (origin, _) = split(url)?;
    let (_, host) = origin.split_once("://")?;
    let bare = host.trim_start_matches('[');
    let bare = bare
        .split_once(']')
        .map_or_else(|| bare.split(':').next().unwrap_or(bare), |(ip, _)| ip);
    Some(bare.to_owned())
}

/// Whether a browser may be sent to `url` as far as its name tells: over HTTPS to a host that neither says it is in the
/// user's own network nor writes that in a way only browsers read, such as `127.1` or `%6cocalhost`.
pub fn is_outward(url: &str) -> bool {
    let Some(host) = bare_host(url).filter(|_| is_https(url)) else {
        return false;
    };
    let host = host.strip_suffix('.').unwrap_or(&host);
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':');
    let last = host.rsplit('.').next().unwrap_or(host);
    let is_number = !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()) || last.starts_with("0x");
    let is_odd = is_number && host.parse::<std::net::Ipv4Addr>().is_err();
    !host.is_empty() && host.bytes().all(is_plain) && !is_odd && !is_inward(host)
}

/// Why a browser is not sent to an address.
#[derive(Debug)]
pub enum NotOutward {
    /// It is, or leads, into the user's own network.
    Inward,
    /// Nobody knows where it leads.
    Unknown(std::io::Error),
}

/// Looks up where `url` leads from this machine, which may take as long as the network does; its name may lead
/// elsewhere from another.
pub fn leads_outward(url: &str) -> Result<(), NotOutward> {
    let host = bare_host(url).filter(|_| is_outward(url)).ok_or(NotOutward::Inward)?;
    let found = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 443)).map_err(NotOutward::Unknown)?;
    all_public(found.map(|address| address.ip()))
}

fn all_public(mut found: impl Iterator<Item = std::net::IpAddr>) -> Result<(), NotOutward> {
    if found.all(ide_net::is_public) {
        Ok(())
    } else {
        Err(NotOutward::Inward)
    }
}

/// Whether `host` itself says that it is in the user's own network, as a number or a name without a public ending does.
pub(crate) fn is_inward(host: &str) -> bool {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return !ide_net::is_public(ip);
    }
    let ending = host.rsplit('.').next().unwrap_or(host);
    let is_name = !host.contains('.') || matches!(ending, "local" | "lan" | "home" | "internal" | "box" | "localhost");
    is_name || host.ends_with(".ts.net")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_the_one_that_answers() {
        assert_eq!(host_of("https://mcp.linear.app/mcp?x"), "mcp.linear.app");
        assert_eq!(host_of("http://localhost:11434/v1"), "localhost:11434");
        assert_eq!(host_of("https://known.example@other.example/a"), "other.example");
        assert_eq!(host_of("other"), "other");
    }

    #[test]
    fn a_browser_is_sent_to_public_hosts_alone() {
        for good in [
            "https://login.example.com/authorize?x=1",
            "https://login.example.com:8443/",
            "https://1.1.1.1/",
            "https://[2606:4700::1111]/",
        ] {
            assert!(is_outward(good), "{good}");
        }
        for bad in [
            "http://login.example.com/",
            "https://localhost/",
            "https://localhost./",
            "https://nas.local/",
            "https://nas.local./",
            "https://192.168.1.1/",
            "https://169.254.169.254/latest",
            "https://[::1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://127.1/",
            "https://0x7f.0.0.1/",
            "https://010.0.0.1/",
            "https://2130706433/",
            "https://%6cocalhost.example/",
            "https://１27.0.0.1/",
            "https://user@login.example.com/",
            "file:///etc/hosts",
        ] {
            assert!(!is_outward(bad), "{bad}");
            assert!(matches!(leads_outward(bad), Err(NotOutward::Inward)), "{bad}");
        }
        let found = |all: &[&str]| all_public(all.iter().map(|ip| ip.parse().unwrap()));
        assert!(found(&["1.1.1.1", "2606:4700::1111"]).is_ok());
        assert!(found(&["1.1.1.1", "192.168.1.1"]).is_err(), "one of them is enough");
    }

    #[test]
    fn an_address_belongs_to_its_own_host_and_path_alone() {
        let url = "https://Mcp.example:443/a/mcp?x=1";
        for same in [
            "https://mcp.example",
            "https://mcp.example/",
            "https://mcp.example/a",
            "https://mcp.example/a/mcp",
        ] {
            assert!(belongs(url, same), "{same}");
        }
        for other in [
            "https://mcp.example/a/m",
            "http://mcp.example",
            "https://mcp.example:8443",
            "https://example",
            "https://mcp.example@evil.example",
            "mcp.example",
        ] {
            assert!(!belongs(url, other), "{other}");
        }
        assert!(is_https("HTTPS://a.example") && !is_https("http://a.example") && !is_https("file:///a"));
    }
}
