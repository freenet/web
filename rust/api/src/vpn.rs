//! Which addresses belong to which VPN provider, so that a provider whose users
//! keep getting banned can be refused invites as a whole for a while. See
//! [`crate::invite_blocklist`] for when that happens. Being in these lists alone
//! blocks nobody.
//!
//! Two kinds of source, fetched once a day:
//!
//! - What the address registries say a provider itself holds (Mozilla) or
//!   announces (Proton).
//! - The server addresses each provider publishes, as collected by the
//!   [gluetun](https://github.com/qdm12/gluetun-servers) project. Users often
//!   leave through another address than the one they connect to, but one beside
//!   it, so a server stands for its whole subnet. That is only safe in a data
//!   centre: some servers sit in the network of an ordinary internet provider,
//!   whose customers are then next to them. A server therefore stands for its
//!   subnet only if it is in X4BNet's list of hosting networks, and otherwise,
//!   as for IPv6, just for itself.
//!
//! Apple's iCloud Private Relay is left out on purpose. It is switched on for
//! many ordinary iPhone users, so blocking it would hit far more than one
//! attacker.
//!
//! If a source cannot be read, the ranges last known for its provider stay in
//! use, also after a restart.

use ipnet::{IpNet, IpSubnets, Ipv4Subnets, Ipv6Subnets};
use log::{error, info, warn};
use serde::{Deserialize, Deserializer};
use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;
use std::{fs, io, io::Write};

use crate::invite_blocklist::{address_net, parse_net, subnet_of, without_comment};

const REFRESH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// The wait after a refresh in which any source failed.
const RETRY_INTERVAL: Duration = Duration::from_secs(60 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
/// The largest source is about 5 MB.
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// Every range a provider has in the registries is smaller than these. A larger
/// one is a mistake that could take in ordinary internet users.
const SHORTEST_IPV4_PREFIX: u8 = 16;
const SHORTEST_IPV6_PREFIX: u8 = 32;

/// The hosting lists have over 10,000 ranges each. With a cut-off one, servers
/// would quietly stop standing for their subnets.
const MIN_HOSTING_RANGES: usize = 1000;

const HOSTING_LISTS: [&str; 2] = [
    "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/datacenter/ipv4.txt",
    "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt",
];

#[derive(Clone, Copy)]
enum Source {
    /// The networks registered to an organisation at ARIN.
    ArinOrg(&'static str),
    /// The networks an autonomous system announces, from RIPEstat.
    Announced(u32),
    /// A file name in gluetun's collection.
    Servers(&'static str),
}

impl Source {
    fn url(self) -> String {
        match self {
            Self::ArinOrg(org) => format!("https://whois.arin.net/rest/org/{org}/nets.json"),
            Self::Announced(asn) => {
                format!("https://stat.ripe.net/data/announced-prefixes/data.json?resource=AS{asn}")
            }
            Self::Servers(name) => format!(
                "https://raw.githubusercontent.com/qdm12/gluetun-servers/main/pkg/servers/{}.json",
                name.replace(' ', "%20")
            ),
        }
    }

    fn parse(self, body: &str, hosting: &[IpNet]) -> Result<Vec<IpNet>, String> {
        match self {
            Self::ArinOrg(_) => parse_arin(body),
            Self::Announced(_) => parse_announced(body),
            Self::Servers(_) => parse_servers(body, hosting),
        }
        .map_err(|e| format!("unexpected answer: {e}"))
    }
}

/// gluetun's collection also has HideMyAss, whose list is from 2021, and
/// Giganews, which is VyprVPN under another name.
const PROVIDERS: &[(&str, &[Source])] = {
    use Source::*;
    &[
        ("airvpn", &[Servers("airvpn")]),
        ("cyberghost", &[Servers("cyberghost")]),
        ("expressvpn", &[Servers("expressvpn")]),
        ("fastestvpn", &[Servers("fastestvpn")]),
        ("ipvanish", &[Servers("ipvanish")]),
        ("ivpn", &[Servers("ivpn")]),
        // The VPN built into Firefox. The separate Mozilla VPN app uses
        // Mullvad's servers.
        ("mozilla", &[ArinOrg("MOZIL-1")]),
        ("mullvad", &[Servers("mullvad")]),
        ("nordvpn", &[Servers("nordvpn")]),
        ("ovpn", &[Servers("ovpn")]),
        ("privado", &[Servers("privado")]),
        (
            "private-internet-access",
            &[Servers("private internet access")],
        ),
        ("privatevpn", &[Servers("privatevpn")]),
        (
            "protonvpn",
            &[
                Servers("protonvpn"),
                Announced(199218),
                Announced(208172),
                Announced(209103),
            ],
        ),
        ("purevpn", &[Servers("purevpn")]),
        ("slickvpn", &[Servers("slickvpn")]),
        ("surfshark", &[Servers("surfshark")]),
        ("torguard", &[Servers("torguard")]),
        ("vpn-unlimited", &[Servers("vpn unlimited")]),
        ("vpnsecure", &[Servers("vpnsecure")]),
        ("vyprvpn", &[Servers("vyprvpn")]),
        ("windscribe", &[Servers("windscribe")]),
    ]
};

type Ranges = BTreeMap<String, Vec<IpNet>>;
/// What each URL answered.
type Bodies = HashMap<String, Result<String, String>>;

/// The ranges of each provider, kept in a file of `<provider> <range>` lines.
pub struct VpnRanges {
    path: PathBuf,
    ranges: RwLock<Ranges>,
}

impl VpnRanges {
    pub fn load(path: PathBuf) -> Self {
        let ranges = match fs::read_to_string(&path) {
            Ok(text) => parse_file(&text, &path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ranges::new(),
            Err(e) => {
                error!("Cannot read {}: {e}", path.display());
                Ranges::new()
            }
        };
        Self {
            path,
            ranges: RwLock::new(ranges),
        }
    }

    /// The providers that use all of `net`. Several can rent from one host.
    pub fn providers(&self, net: &IpNet) -> Vec<String> {
        let ranges = self.ranges.read().unwrap_or_else(PoisonError::into_inner);
        ranges
            .iter()
            .filter(|(_, nets)| nets.iter().any(|range| range.contains(net)))
            .map(|(provider, _)| provider.clone())
            .collect()
    }

    pub fn contains(&self, provider: &str, net: &IpNet) -> bool {
        let ranges = self.ranges.read().unwrap_or_else(PoisonError::into_inner);
        ranges
            .get(provider)
            .is_some_and(|nets| nets.iter().any(|range| range.contains(net)))
    }

    pub fn is_known(&self, provider: &str) -> bool {
        PROVIDERS.iter().any(|(name, _)| *name == provider)
            || self
                .ranges
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(provider)
    }

    /// Fetch every source. Returns whether all of them could be used.
    async fn refresh(&self) -> bool {
        let mut urls: Vec<String> = HOSTING_LISTS.map(String::from).to_vec();
        for (_, sources) in PROVIDERS {
            urls.extend(sources.iter().map(|source| source.url()));
        }
        let client = match reqwest::Client::builder().timeout(FETCH_TIMEOUT).build() {
            Ok(client) => client,
            Err(e) => {
                error!("Cannot fetch the VPN ranges: {e}");
                return false;
            }
        };
        let mut bodies = Bodies::new();
        for url in urls {
            let body = fetch(&client, &url).await;
            bodies.insert(url, body);
        }
        self.update(&bodies)
    }

    /// Take over the ranges of every provider whose sources all answered
    /// sensibly, and keep the earlier ones of the others.
    fn update(&self, bodies: &Bodies) -> bool {
        let body = |url: &str| match bodies.get(url) {
            Some(Ok(body)) => Ok(body.as_str()),
            Some(Err(e)) => Err(format!("{url}: {e}")),
            None => Err(format!("{url}: not fetched")),
        };
        let hosting = HOSTING_LISTS
            .iter()
            .map(|url| body(url))
            .collect::<Result<Vec<_>, _>>()
            .and_then(|lists| parse_hosting(&lists));

        let old = self
            .ranges
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut ranges = old.clone();
        let mut complete = true;
        for (provider, sources) in PROVIDERS {
            let fetched = sources.iter().try_fold(Vec::new(), |mut nets, source| {
                let hosting: &[IpNet] = match source {
                    Source::Servers(_) => hosting.as_ref().map_err(String::clone)?,
                    _ => &[],
                };
                let url = source.url();
                let parsed = source
                    .parse(body(&url)?, hosting)
                    .map_err(|e| format!("{url}: {e}"))?;
                if parsed.is_empty() {
                    return Err(format!("{url}: no ranges"));
                }
                nets.extend(parsed);
                Ok::<_, String>(nets)
            });
            let known = old.get(*provider).map_or(0, Vec::len);
            let checked = fetched.and_then(|nets| {
                let nets = IpNet::aggregate(&nets);
                // A source that lost most of its contents is broken, and would
                // silently let the provider through.
                if nets.len() * 2 < known {
                    return Err(format!("only {} ranges, {known} before", nets.len()));
                }
                Ok(nets)
            });
            match checked {
                Ok(nets) => {
                    ranges.insert(provider.to_string(), nets);
                }
                Err(e) => {
                    complete = false;
                    warn!("Keeping the {known} known ranges of VPN provider {provider}: {e}");
                }
            }
        }

        info!(
            "VPN ranges: {} of {} providers",
            ranges.values().map(Vec::len).sum::<usize>(),
            ranges.len()
        );
        if let Err(e) = write_file(&self.path, &ranges) {
            complete = false;
            error!("Cannot write {}: {e}", self.path.display());
        }
        *self.ranges.write().unwrap_or_else(PoisonError::into_inner) = ranges;
        complete
    }
}

/// Refresh the ranges now and then every day.
pub fn spawn_refresher(vpns: Arc<VpnRanges>) {
    tokio::spawn(async move {
        loop {
            // In a task of its own, so that a panic does not end the refreshes.
            let task = Arc::clone(&vpns);
            let complete = match tokio::spawn(async move { task.refresh().await }).await {
                Ok(complete) => complete,
                Err(e) => {
                    error!("Refreshing the VPN ranges panicked: {e}");
                    false
                }
            };
            tokio::time::sleep(if complete {
                REFRESH_INTERVAL
            } else {
                RETRY_INTERVAL
            })
            .await;
        }
    });
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let fetched = async {
        let mut response = client.get(url).send().await?.error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_RESPONSE_BYTES {
                break;
            }
        }
        Ok::<_, reqwest::Error>(body)
    };
    // The error names the URL, and so does everything that logs this one.
    let body = fetched.await.map_err(|e| e.without_url().to_string())?;
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(format!("more than {MAX_RESPONSE_BYTES} bytes"));
    }
    String::from_utf8(body).map_err(|e| e.to_string())
}

fn parse_file(text: &str, path: &Path) -> Ranges {
    let mut ranges = Ranges::new();
    for (index, line) in text.lines().enumerate() {
        let fields: Vec<&str> = without_comment(line).split_whitespace().collect();
        let range = match fields[..] {
            [] => continue,
            [provider, range] => parse_net(range).map(|range| (provider, range)),
            _ => None,
        };
        match range {
            // In lower case, as `vpn:` entries are read.
            Some((provider, range)) => ranges
                .entry(provider.to_ascii_lowercase())
                .or_default()
                .push(range),
            None => error!(
                "{} line {} is not `<provider> <address or CIDR range>` and is ignored",
                path.display(),
                index + 1
            ),
        }
    }
    ranges
}

/// Written beside the file and renamed, so that a crash cannot cut it short. Not
/// written if nothing changed.
fn write_file(path: &Path, ranges: &Ranges) -> io::Result<()> {
    let mut text = String::new();
    for (provider, nets) in ranges {
        for net in nets {
            text.push_str(&format!("{provider} {net}\n"));
        }
    }
    if fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    let new_path = path.with_extension("txt.new");
    let mut file = fs::File::create(&new_path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&new_path, path)
}

/// Parse the lists of hosting networks into sorted ranges that do not overlap.
fn parse_hosting(lists: &[&str]) -> Result<Vec<IpNet>, String> {
    let mut nets: Vec<IpNet> = Vec::new();
    for list in lists {
        let before = nets.len();
        nets.extend(
            list.lines()
                .filter_map(|line| line.trim().parse::<IpNet>().ok()),
        );
        let count = nets.len() - before;
        if count < MIN_HOSTING_RANGES {
            return Err(format!(
                "a list of hosting networks has only {count} ranges"
            ));
        }
    }
    let mut nets = IpNet::aggregate(&nets);
    nets.sort_unstable_by_key(IpNet::network);
    Ok(nets)
}

fn parse_servers(body: &str, hosting: &[IpNet]) -> Result<Vec<IpNet>, serde_json::Error> {
    #[derive(Deserialize)]
    struct List {
        servers: Vec<Server>,
    }
    #[derive(Deserialize)]
    struct Server {
        #[serde(default)]
        ips: Vec<IpAddr>,
    }
    let is_hosted = |ip: &IpAddr| {
        let after = hosting.partition_point(|net| net.network() <= *ip);
        after > 0 && hosting[after - 1].contains(ip)
    };
    let list: List = serde_json::from_str(body)?;
    Ok(list
        .servers
        .into_iter()
        .flat_map(|server| server.ips)
        .map(|ip| {
            let address = address_net(ip);
            if is_hosted(&ip) {
                subnet_of(&address)
            } else {
                address
            }
        })
        .collect())
}

fn parse_announced(body: &str) -> Result<Vec<IpNet>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Answer {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        prefixes: Vec<Announced>,
    }
    #[derive(Deserialize)]
    struct Announced {
        prefix: IpNet,
    }
    let answer: Answer = serde_json::from_str(body)?;
    Ok(answer
        .data
        .prefixes
        .into_iter()
        .map(|announced| announced.prefix)
        .filter(is_plausible)
        .collect())
}

fn parse_arin(body: &str) -> Result<Vec<IpNet>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Answer {
        nets: Nets,
    }
    #[derive(Deserialize)]
    struct Nets {
        #[serde(rename = "netRef", deserialize_with = "one_or_many")]
        nets: Vec<Net>,
    }
    #[derive(Deserialize)]
    struct Net {
        #[serde(rename = "@startAddress")]
        start: IpAddr,
        #[serde(rename = "@endAddress")]
        end: IpAddr,
    }
    /// ARIN turns XML into JSON, where a list of one is not a list.
    fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Net>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum OneOrMany {
            One(Net),
            Many(Vec<Net>),
        }
        Ok(match OneOrMany::deserialize(deserializer)? {
            OneOrMany::One(net) => vec![net],
            OneOrMany::Many(nets) => nets,
        })
    }
    let answer: Answer = serde_json::from_str(body)?;
    Ok(answer
        .nets
        .nets
        .into_iter()
        .filter_map(|net| match (net.start, net.end) {
            (IpAddr::V4(start), IpAddr::V4(end)) => {
                Some(IpSubnets::V4(Ipv4Subnets::new(start, end, 0)))
            }
            (IpAddr::V6(start), IpAddr::V6(end)) => {
                Some(IpSubnets::V6(Ipv6Subnets::new(start, end, 0)))
            }
            _ => None,
        })
        .flatten()
        .filter(is_plausible)
        .collect())
}

fn is_plausible(net: &IpNet) -> bool {
    let shortest = if net.addr().is_ipv4() {
        SHORTEST_IPV4_PREFIX
    } else {
        SHORTEST_IPV6_PREFIX
    };
    if net.prefix_len() < shortest {
        error!("Ignoring {net}: too large to be one VPN provider's");
    }
    net.prefix_len() >= shortest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(net: &str) -> IpNet {
        net.parse().unwrap()
    }

    fn nets(nets: &[&str]) -> Vec<IpNet> {
        nets.iter().map(|range| net(range)).collect()
    }

    const ARIN: &str = r#"{"nets":{"limitExceeded":{"$":"false"},"netRef":[
        {"@startAddress":"63.245.208.0","@endAddress":"63.245.223.255","@name":"MOZILLA"},
        {"@startAddress":"2620:101:8000::","@endAddress":"2620:101:80FF:FFFF:FFFF:FFFF:FFFF:FFFF"},
        {"@startAddress":"10.0.0.0","@endAddress":"10.255.255.255"}]}}"#;

    /// A hosting list that is long enough.
    fn hosting_list(ranges: &str) -> String {
        let padding = (0..MIN_HOSTING_RANGES).map(|i| format!("10.{}.{}.0/24\n", i / 256, i % 256));
        ranges.to_string() + &padding.collect::<String>()
    }

    /// Answers for every source: Mozilla as above, and for each of the others one
    /// server in 203.0.113.0/24, or for Proton's networks 198.51.100.0/24.
    fn bodies() -> Bodies {
        let mut bodies = Bodies::new();
        for url in HOSTING_LISTS {
            bodies.insert(url.to_string(), Ok(hosting_list("203.0.112.0/22\n")));
        }
        for source in PROVIDERS.iter().flat_map(|(_, sources)| *sources) {
            let body = match source {
                Source::ArinOrg(_) => ARIN,
                Source::Announced(_) => {
                    r#"{"data":{"prefixes":[{"prefix":"198.51.100.0/24","timelines":[]}]}}"#
                }
                Source::Servers(_) => r#"{"version":1,"servers":[{"ips":["203.0.113.7"]}]}"#,
            };
            bodies.insert(source.url(), Ok(body.to_string()));
        }
        bodies
    }

    #[test]
    fn registry_answers_are_read_and_huge_ranges_ignored() {
        assert_eq!(
            parse_arin(ARIN).unwrap(),
            nets(&["63.245.208.0/20", "2620:101:8000::/40"])
        );
        let one =
            r#"{"nets":{"netRef":{"@startAddress":"192.0.2.0","@endAddress":"192.0.2.255"}}}"#;
        assert_eq!(parse_arin(one).unwrap(), nets(&["192.0.2.0/24"]));
        let announced = r#"{"data":{"prefixes":[{"prefix":"192.0.2.0/24"},{"prefix":"0.0.0.0/0"},
            {"prefix":"2001:db8::/31"},{"prefix":"2001:db8::/32"},{"prefix":"172.16.0.0/15"},
            {"prefix":"172.16.0.0/16"}]}}"#;
        assert_eq!(
            parse_announced(announced).unwrap(),
            nets(&["192.0.2.0/24", "2001:db8::/32", "172.16.0.0/16"])
        );
    }

    #[test]
    fn server_stands_for_its_subnet_only_in_a_hosting_network() {
        // 100.64.2.0/24 lies inside a range of the other list.
        let hosting = parse_hosting(&[
            &hosting_list("198.51.100.0/24\n100.64.0.0/16\n"),
            &hosting_list("203.0.113.0/25\n192.0.2.0/24\n100.64.2.0/24\n"),
        ]);
        let body = r#"{"servers":[{"ips":["203.0.113.7","198.51.101.7"]},{"vpn":"x"},
            {"ips":["198.51.100.255","203.0.113.128","2001:db8:1:2:3::4","1.1.1.1","100.64.9.9"]}]}"#;
        assert_eq!(
            parse_servers(body, &hosting.unwrap()).unwrap(),
            nets(&[
                "203.0.113.0/24",
                "198.51.101.7/32",
                "198.51.100.0/24",
                "203.0.113.128/32",
                "2001:db8:1:2::/64",
                "1.1.1.1/32",
                "100.64.9.0/24"
            ])
        );
        assert!(parse_hosting(&[&hosting_list(""), "198.51.100.0/24\n"]).is_err());
    }

    #[test]
    fn refreshed_ranges_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vpn_ranges.txt");
        fs::write(&path, "byhand 192.0.2.0/24\nmozilla 8.8.8.0/24\n").unwrap();
        assert!(VpnRanges::load(path.clone()).update(&bodies()));

        let vpns = VpnRanges::load(path);
        assert_eq!(vpns.providers(&net("63.245.219.0/32")), ["mozilla"]);
        assert!(vpns.contains("mozilla", &net("2620:101:8000:1::/64")));
        assert_eq!(vpns.providers(&net("198.51.100.1/32")), ["protonvpn"]);
        assert_eq!(
            vpns.providers(&net("203.0.113.1/32")).len(),
            PROVIDERS.len() - 1
        );
        assert_eq!(vpns.providers(&net("192.0.2.1/32")), ["byhand"]);
        assert!(vpns.providers(&net("8.8.8.8/32")).is_empty());
    }

    #[test]
    fn bad_answer_keeps_the_ranges_of_its_provider() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vpn_ranges.txt");
        fs::write(&path, "protonvpn 192.0.2.0/24\nmozilla 192.0.2.0/24\n").unwrap();
        let vpns = VpnRanges::load(path);
        let arin = Source::ArinOrg("MOZIL-1").url();
        let old = net("192.0.2.1/32");
        for bad in [
            Err("timed out".to_string()),
            Ok("<html>".to_string()),
            Ok(r#"{"nets":{"netRef":[]}}"#.to_string()),
        ] {
            let mut bodies = bodies();
            bodies.insert(arin.clone(), bad);
            assert!(!vpns.update(&bodies));
            assert!(vpns.contains("mozilla", &old));
            // The others are not held up.
            assert!(!vpns.contains("protonvpn", &old));
            assert!(vpns.contains("mullvad", &net("203.0.113.1/32")));
        }

        // One of several sources is not enough, and no server counts for its
        // subnet, or at all, without the hosting lists.
        let mut without = bodies();
        without.insert(Source::Announced(208172).url(), Err("down".to_string()));
        without.insert(HOSTING_LISTS[0].to_string(), Err("down".to_string()));
        let empty = VpnRanges::load(dir.path().join("none.txt"));
        assert!(!empty.update(&without));
        assert_eq!(empty.providers(&net("63.245.219.0/32")), ["mozilla"]);
        assert!(empty.providers(&net("203.0.113.7/32")).is_empty());
        assert!(empty.providers(&net("198.51.100.1/32")).is_empty());
    }

    #[test]
    fn answer_that_lost_most_ranges_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vpn_ranges.txt");
        let text: String = (0..5)
            .map(|i| format!("mozilla 192.0.{}.0/24\n", 2 * i))
            .collect();
        fs::write(&path, text).unwrap();
        let vpns = VpnRanges::load(path);
        assert!(!vpns.update(&bodies()));
        assert!(vpns.contains("mozilla", &net("192.0.8.1/32")));
    }

    #[test]
    fn failed_write_is_made_up_for_by_the_next_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vpn_ranges.txt");
        fs::create_dir(&path).unwrap();
        let vpns = VpnRanges::load(path.clone());
        assert!(!vpns.update(&bodies()));
        assert!(vpns.contains("mozilla", &net("63.245.219.0/32")));
        fs::remove_dir(&path).unwrap();
        assert!(vpns.update(&bodies()));
        assert!(VpnRanges::load(path).contains("mozilla", &net("63.245.219.0/32")));
    }

    #[test]
    fn hand_written_lines_are_read_leniently() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vpn_ranges.txt");
        let text = "# note\n  Mine\t192.0.2.7 # one server\nmine 198.51.100.9/24\nmine x\n\n";
        fs::write(&path, text).unwrap();
        let vpns = VpnRanges::load(path);
        assert_eq!(vpns.providers(&net("192.0.2.7/32")), ["mine"]);
        assert_eq!(vpns.providers(&net("198.51.100.1/32")), ["mine"]);
        assert!(vpns.is_known("mine"));
        assert!(vpns.is_known("mozilla"));
        assert!(!vpns.is_known("note"));
    }

    /// Reads the real sources: `cargo test -p ghostkey-api -- --ignored live_`.
    /// Set `VPN_RANGES_OUT` to keep the file.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_sources_can_all_be_used() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::var_os("VPN_RANGES_OUT")
            .map_or_else(|| dir.path().join("vpn_ranges.txt"), PathBuf::from);
        let vpns = VpnRanges::load(path);
        assert!(vpns.refresh().await);
        for address in ["198.145.138.0/32", "63.245.219.0/32", "149.143.187.0/32"] {
            assert_eq!(vpns.providers(&net(address)), ["mozilla"]);
        }
        // Comcast, Deutsche Telekom, Jio, and iCloud Private Relay.
        for address in [
            "73.0.0.0/32",
            "80.187.0.0/32",
            "49.37.0.0/32",
            "146.75.155.0/32",
        ] {
            assert!(vpns.providers(&net(address)).is_empty());
        }
    }
}
