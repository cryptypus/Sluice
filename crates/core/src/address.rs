use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

/// An inclusive range of addresses of one family. Written as `1.2.3.4`,
/// `10.0.0.0/8` or `10.0.0.1-10.0.0.9`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IpRange {
    start: IpAddr,
    end: IpAddr,
}

impl IpRange {
    pub fn new(start: IpAddr, end: IpAddr) -> Result<Self, String> {
        // An IPv4 address written as IPv6 never appears on the wire that way.
        let (start, end) = (start.to_canonical(), end.to_canonical());
        if start.is_ipv4() != end.is_ipv4() {
            return Err("Both ends of a range must be IPv4 or both IPv6.".into());
        }
        if start > end {
            return Err("The first address of a range must not be higher than the last.".into());
        }
        Ok(IpRange { start, end })
    }

    pub fn start(&self) -> IpAddr {
        self.start
    }

    pub fn end(&self) -> IpAddr {
        self.end
    }

    pub fn is_v6(&self) -> bool {
        self.start.is_ipv6()
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        ip.is_ipv4() == self.start.is_ipv4() && self.start <= ip && ip <= self.end
    }

    pub fn overlaps(&self, other: &IpRange) -> bool {
        self.is_v6() == other.is_v6() && self.start <= other.end && other.start <= self.end
    }

    fn from_prefix(ip: IpAddr, bits: u32) -> Result<Self, String> {
        match ip {
            IpAddr::V4(v4) if bits <= 32 => {
                let host = u32::MAX.checked_shr(bits).unwrap_or(0);
                let n = u32::from(v4) & !host;
                Self::new(Ipv4Addr::from(n).into(), Ipv4Addr::from(n | host).into())
            }
            IpAddr::V6(v6) if bits <= 128 => {
                let host = u128::MAX.checked_shr(bits).unwrap_or(0);
                let n = u128::from(v6) & !host;
                Self::new(Ipv6Addr::from(n).into(), Ipv6Addr::from(n | host).into())
            }
            _ => Err("The number after the slash is too large.".into()),
        }
    }

    /// The prefix length, if the range is exactly one network.
    fn prefix(&self) -> Option<u32> {
        let (a, b, width) = match (self.start, self.end) {
            (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a) as u128, u32::from(b) as u128, 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a), u128::from(b), 128),
            _ => return None,
        };
        let host = a ^ b;
        let is_mask = host.wrapping_add(1) & host == 0;
        (is_mask && a & host == 0).then(|| width - (128 - host.leading_zeros()))
    }
}

impl FromStr for IpRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let ip = |t: &str| {
            t.trim()
                .parse::<IpAddr>()
                .map_err(|_| format!("\u{201c}{}\u{201d} is not an IP address.", t.trim()))
        };
        if let Some((a, bits)) = s.split_once('/') {
            let bits = bits.trim().parse().map_err(|_| "The part after the slash must be a number.")?;
            Self::from_prefix(ip(a)?, bits)
        } else if let Some((a, b)) = s.split_once('-') {
            Self::new(ip(a)?, ip(b)?)
        } else {
            let a = ip(s)?;
            Self::new(a, a)
        }
    }
}

impl fmt::Display for IpRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.start == self.end {
            write!(f, "{}", self.start)
        } else if let Some(bits) = self.prefix() {
            write!(f, "{}/{bits}", self.start)
        } else {
            write!(f, "{}-{}", self.start, self.end)
        }
    }
}

impl TryFrom<String> for IpRange {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<IpRange> for String {
    fn from(r: IpRange) -> String {
        r.to_string()
    }
}

/// Inclusive. Written as `443` or `6000-7000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PortRange {
    pub from: u16,
    pub to: u16,
}

impl PortRange {
    pub fn contains(&self, port: u16) -> bool {
        self.from <= port && port <= self.to
    }
}

impl FromStr for PortRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let port = |t: &str| match t.trim().parse::<u16>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err("A port is a number from 1 to 65535.".to_owned()),
        };
        let (from, to) = match s.split_once('-') {
            Some((a, b)) => (port(a)?, port(b)?),
            None => (port(s)?, port(s)?),
        };
        if from > to {
            return Err("The first port of a range must not be higher than the last.".into());
        }
        Ok(PortRange { from, to })
    }
}

impl fmt::Display for PortRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.from == self.to {
            write!(f, "{}", self.from)
        } else {
            write!(f, "{}-{}", self.from, self.to)
        }
    }
}

impl TryFrom<String> for PortRange {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<PortRange> for String {
    fn from(r: PortRange) -> String {
        r.to_string()
    }
}

/// Where a rule applies. `local` and `internet` stand for all addresses of
/// that kind, in both families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Range(IpRange),
    Local,
    Internet,
}

/// Addresses that never leave the own network: private and link-local ones,
/// and those that reach several devices at once.
const LOCAL: &[&str] = &[
    "10.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "255.255.255.255",
    "fc00::/7",
    "fe80::/10",
    "ff00::/8",
];

fn local() -> Vec<IpRange> {
    LOCAL.iter().map(|s| s.parse().expect("a good address")).collect()
}

/// Everything that is not in these ranges, which must be merged.
fn others(ranges: &[IpRange]) -> Vec<IpRange> {
    let number = |ip: IpAddr| match ip {
        IpAddr::V4(a) => u128::from(u32::from(a)),
        IpAddr::V6(a) => u128::from(a),
    };
    let mut out = Vec::new();
    for v6 in [false, true] {
        let ip = |n: u128| if v6 { IpAddr::from(Ipv6Addr::from(n)) } else { IpAddr::from(Ipv4Addr::from(n as u32)) };
        let last = if v6 { u128::MAX } else { u128::from(u32::MAX) };
        let mut next = Some(0u128);
        for r in ranges.iter().filter(|r| r.is_v6() == v6) {
            let Some(from) = next else { break };
            if number(r.start) > from {
                out.push(IpRange { start: ip(from), end: ip(number(r.start) - 1) });
            }
            next = number(r.end).checked_add(1).filter(|n| *n <= last);
        }
        if let Some(from) = next {
            out.push(IpRange { start: ip(from), end: ip(last) });
        }
    }
    out
}

const MAX_ITEMS: usize = 200;

/// Splits a list at commas and line ends, and reads each part.
fn list<T>(s: &str, what: &str, read: impl Fn(&str) -> Result<T, String>) -> Result<Vec<T>, String> {
    let parts: Vec<&str> = s.split([',', ';', '\n']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(format!("Enter at least one {what}."));
    }
    if parts.len() > MAX_ITEMS {
        return Err(format!("A rule can have at most {MAX_ITEMS} of these. Use a blocklist for more addresses."));
    }
    parts.into_iter().map(read).collect()
}

fn joined<T: fmt::Display>(items: &[T], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (i, item) in items.iter().enumerate() {
        write!(f, "{}{item}", if i > 0 { ", " } else { "" })?;
    }
    Ok(())
}

/// One or more places. Written as `10.0.0.0/8, 1.2.3.4` or `internet`. A single
/// address is written as it always was, so older versions can read it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Places(Vec<Place>);

impl Places {
    /// All addresses that are meant, sorted and without overlaps.
    pub fn ranges(&self) -> Vec<IpRange> {
        let all = self.0.iter().flat_map(|p| match p {
            Place::Range(r) => vec![*r],
            Place::Local => local(),
            Place::Internet => others(&merge(local())),
        });
        merge(all.collect())
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        self.ranges().iter().any(|r| r.contains(ip))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Range(r) => r.fmt(f),
            Place::Local => f.write_str("local"),
            Place::Internet => f.write_str("internet"),
        }
    }
}

impl FromStr for Places {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        list(s, "address", |p| match p.to_ascii_lowercase().as_str() {
            "local" => Ok(Place::Local),
            "internet" => Ok(Place::Internet),
            _ => p.parse().map(Place::Range),
        })
        .map(Places)
    }
}

impl fmt::Display for Places {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        joined(&self.0, f)
    }
}

impl TryFrom<String> for Places {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<Places> for String {
    fn from(p: Places) -> String {
        p.to_string()
    }
}

/// One or more ports. Written as `80, 443, 6000-7000`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ports(Vec<PortRange>);

impl Ports {
    pub fn ranges(&self) -> &[PortRange] {
        &self.0
    }
}

impl FromStr for Ports {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        list(s, "port", str::parse).map(Ports)
    }
}

impl fmt::Display for Ports {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        joined(&self.0, f)
    }
}

impl TryFrom<String> for Ports {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<Ports> for String {
    fn from(p: Ports) -> String {
        p.to_string()
    }
}

/// Reads a blocklist: one address, network or range per line. Text after `#`
/// or `;` is ignored, and so is the address column of a hosts-style file.
/// Returns the merged ranges and the numbers of the lines that made no sense.
pub fn parse_blocklist(text: &str) -> (Vec<IpRange>, Vec<usize>) {
    let mut ranges = Vec::new();
    let mut bad = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        match line.parse::<IpRange>() {
            Ok(r) => ranges.push(r),
            Err(_) => bad.push(i + 1),
        }
    }
    (merge(ranges), bad)
}

fn merge(mut ranges: Vec<IpRange>) -> Vec<IpRange> {
    ranges.sort_unstable();
    let mut out: Vec<IpRange> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if last.is_v6() == r.is_v6() && r.start <= last.end => {
                last.end = last.end.max(r.end);
            }
            _ => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn r(s: &str) -> IpRange {
        s.parse().unwrap()
    }

    #[test]
    fn parses_and_prints() {
        for s in ["1.2.3.4", "10.0.0.0/8", "10.0.0.1-10.0.0.9", "2001:db8::/32", "::1", "0.0.0.0/0", "::/0"] {
            assert_eq!(r(s).to_string(), s);
        }
        assert_eq!(r("10.1.2.3/8").to_string(), "10.0.0.0/8");
        assert_eq!(r("::ffff:1.2.3.4").to_string(), "1.2.3.4");
    }

    #[test]
    fn rejects_nonsense() {
        for s in ["", "x", "1.2.3", "1.2.3.4/33", "::/129", "2.0.0.0-1.0.0.0", "1.1.1.1-::1", "1.2.3.4/-1"] {
            assert!(s.parse::<IpRange>().is_err(), "{s}");
        }
        for s in ["", "0", "65536", "9-8", "a"] {
            assert!(s.parse::<PortRange>().is_err(), "{s}");
        }
    }

    #[test]
    fn families_do_not_mix() {
        assert!(!r("0.0.0.0/0").contains("::1".parse().unwrap()));
        assert!(!r("::/0").contains("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn blocklist_merges_and_reports_bad_lines() {
        let (ranges, bad) = parse_blocklist("# list\n1.0.0.0/24 ; note\nnope\n1.0.0.128-1.0.1.5\n\n::1\n");
        assert_eq!(ranges, vec![r("1.0.0.0-1.0.1.5"), r("::1")]);
        assert_eq!(bad, vec![3]);
    }

    #[test]
    fn lists_of_places_and_ports() {
        let p: Places = "10.0.0.0/8, 1.2.3.4\n::1".parse().unwrap();
        assert_eq!(p.to_string(), "10.0.0.0/8, 1.2.3.4, ::1");
        assert_eq!(p.ranges().len(), 3);
        // One address looks the same as in older versions.
        assert_eq!(serde_json::to_string(&"1.2.3.4".parse::<Places>().unwrap()).unwrap(), "\"1.2.3.4\"");
        assert_eq!("443,80 , 6000-7000".parse::<Ports>().unwrap().to_string(), "443, 80, 6000-7000");
        for bad in ["", " , ", "example.com", "1.2.3.4, x"] {
            assert!(bad.parse::<Places>().is_err(), "{bad}");
        }
        for bad in ["", "0", "80, x", "9-8"] {
            assert!(bad.parse::<Ports>().is_err(), "{bad}");
        }
        assert!(vec!["1.1.1.1"; 201].join(",").parse::<Places>().is_err());
    }

    #[test]
    fn local_and_internet_split_all_addresses() {
        let (here, there): (Places, Places) = ("Local".parse().unwrap(), "internet".parse().unwrap());
        for ip in ["192.168.1.1", "10.0.0.0", "10.255.255.255", "172.31.0.1", "169.254.1.1", "239.1.1.1", "255.255.255.255", "fe80::1", "fd00::1", "ff02::1"] {
            assert!(here.contains(ip.parse().unwrap()) && !there.contains(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "9.255.255.255", "11.0.0.0", "172.32.0.0", "223.255.255.255", "255.255.255.254", "0.0.0.0", "2606:4700::1111", "::"] {
            assert!(there.contains(ip.parse().unwrap()) && !here.contains(ip.parse().unwrap()), "{ip}");
        }
        let both: Places = "local, internet".parse().unwrap();
        assert!(both.contains("1.1.1.1".parse().unwrap()) && both.contains("10.1.1.1".parse().unwrap()));
    }

    proptest! {
        #[test]
        fn every_address_is_either_local_or_internet(n: u128, v6: bool) {
            let ip = if v6 { IpAddr::from(Ipv6Addr::from(n)) } else { IpAddr::from(Ipv4Addr::from(n as u32)) };
            let [here, there] = ["local", "internet"].map(|s| s.parse::<Places>().unwrap().contains(ip));
            prop_assert!(here != there);
        }

        #[test]
        fn text_round_trip(a: u128, b: u128, v6: bool) {
            let ip = |n: u128| if v6 { IpAddr::from(Ipv6Addr::from(n)) } else { IpAddr::from(Ipv4Addr::from(n as u32)) };
            let (x, y) = (ip(a).min(ip(b)), ip(a).max(ip(b)));
            if let Ok(range) = IpRange::new(x, y) {
                prop_assert_eq!(range.to_string().parse::<IpRange>().unwrap(), range);
            }
        }

        #[test]
        fn never_panics(s in ".{0,60}") {
            let _ = s.parse::<IpRange>();
            let _ = s.parse::<PortRange>();
            let _ = s.parse::<Places>();
            let _ = s.parse::<Ports>();
            let _ = parse_blocklist(&s);
        }
    }
}
