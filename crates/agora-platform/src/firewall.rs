//! What Windows Firewall's stored rules say about inbound connections to one program (`agora doctor`, ADR-0086 step 3: a hub keeps
//! its discovery port bound while it serves). Pure: the rules come in as the strings Windows stores them as
//! (`v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=17|Profile=Private|App=C:\…\agora.exe|…`), the profiles' switches as plain values,
//! and the answer is per network profile. Only the Windows backend reads them (from the registry, which needs no administrator); on
//! other systems nothing calls this.
//!
//! It reads what is stored, not what the system decides at a given moment: it does not know which profile the machine's network is on,
//! and rules from other stores (service hardening, the dynamic store) or another firewall are not seen. A rule narrowed beyond program,
//! direction, protocol and local port (to some addresses, interfaces, remote ports, users or authenticated peers) does not count either
//! way: it lets in, or keeps out, only part of what reaches the hub (a VPN's rule for any program on its own address is one), so the
//! answer stays with the rules that hold for every peer. A field this does not know counts as such a condition, so an unknown form
//! never reads as "allowed".

/// A network profile of Windows Firewall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Domain,
    Private,
    Public,
}

impl Profile {
    pub const ALL: [Profile; 3] = [Profile::Domain, Profile::Private, Profile::Public];

    fn index(self) -> usize {
        match self {
            Profile::Domain => 0,
            Profile::Private => 1,
            Profile::Public => 2,
        }
    }

    /// The word used in a stored rule's `Profile=` and in sentences.
    pub fn word(self) -> &'static str {
        match self {
            Profile::Domain => "domain",
            Profile::Private => "private",
            Profile::Public => "public",
        }
    }
}

/// A profile's own switches, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileState {
    /// `EnableFirewall`: with the firewall off, everything comes in.
    pub on: bool,
    /// `DoNotAllowExceptions`: on, no allow rule counts ("block all incoming connections").
    pub no_exceptions: bool,
    /// `DefaultInboundAction` = 0: what no rule names is allowed in.
    pub default_allow: bool,
    /// Rules from the local store count (a group policy's `AllowLocalPolicyMerge` = 0 leaves only the policy's own rules).
    pub local_rules: bool,
}

impl Default for ProfileState {
    fn default() -> Self {
        // Windows' own defaults: on, exceptions allowed, inbound blocked unless a rule allows it.
        ProfileState {
            on: true,
            no_exceptions: false,
            default_allow: false,
            local_rules: true,
        }
    }
}

/// One stored rule, what of it matters here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    allow: bool,
    inbound: bool,
    active: bool,
    /// The program's path as stored (lower-cased and normalized by [`normalize_path`] when matched), or `None` for any program.
    app: Option<String>,
    /// Bound to a service or a packaged app: never this program.
    elsewhere: bool,
    /// `None`: any protocol.
    protocol: Option<u8>,
    /// Local ports, as inclusive ranges; `None`: any port.
    ports: Option<Vec<(u16, u16)>>,
    /// Per [`Profile`]: whether the rule applies there (no `Profile=` means every profile).
    profiles: [bool; 3],
    /// Holds only for some peers (addresses, interfaces, remote ports, users, authentication): not counted.
    narrowed: bool,
}

/// Parses one stored rule string. `None` for a string that is not a rule (no `v2.` version, or no `Action`/`Dir`).
pub fn parse_rule(s: &str) -> Option<Rule> {
    let mut fields = s.split('|');
    if !fields.next()?.starts_with("v2.") {
        return None;
    }
    let (mut action, mut dir) = (None, None);
    let mut rule = Rule {
        allow: false,
        inbound: false,
        active: true,
        app: None,
        elsewhere: false,
        protocol: None,
        ports: None,
        profiles: [false; 3],
        narrowed: false,
    };
    let mut any_profile = false;
    let mut ports: Vec<(u16, u16)> = Vec::new();
    let mut ports_seen = false;
    let mut ports_bad = false;
    for f in fields {
        let Some((k, v)) = f.split_once('=') else {
            continue;
        };
        match k {
            "Action" => action = Some(v),
            "Dir" => dir = Some(v),
            "Active" => rule.active = v.eq_ignore_ascii_case("TRUE"),
            "App" => rule.app = Some(v.to_string()),
            "Svc" | "PFN" => rule.elsewhere = true,
            "Protocol" => match v.parse::<u8>() {
                Ok(p) => rule.protocol = Some(p),
                // A protocol this cannot read: never one of ours.
                Err(_) => rule.protocol = Some(0),
            },
            "LPort" => {
                ports_seen = true;
                match port_range(v) {
                    Some(r) => ports.push(r),
                    // A keyword (RPC, IPHTTPS, …): not a hub port.
                    None => ports_bad = true,
                }
            }
            // A later form of the local port (`LPort2_10=IPHTTPSIn`, …): a keyword, never a hub port.
            k if k.starts_with("LPort") => {
                ports_seen = true;
                ports_bad = true;
            }
            "Profile" => {
                any_profile = true;
                match v {
                    "Domain" => rule.profiles[0] = true,
                    "Private" => rule.profiles[1] = true,
                    "Public" => rule.profiles[2] = true,
                    _ => {}
                }
            }
            // Names, descriptions and fields that do not narrow who gets in (`Edge` widens; `ICMP4`/`ICMP6` go with an ICMP
            // protocol, never TCP or UDP).
            "Name" | "Desc" | "EmbedCtxt" | "Defer" | "Edge" | "Platform" | "Platform2"
            | "ICMP4" | "ICMP6" => {}
            // Anything else is a condition (addresses and their keywords, interfaces, remote ports, users, authentication, trust
            // tuples, or one this does not know): the rule holds only for some peers.
            _ => rule.narrowed = true,
        }
    }
    rule.allow = match action? {
        "Allow" => true,
        "Block" => false,
        _ => return None,
    };
    rule.inbound = match dir? {
        "In" => true,
        "Out" => false,
        _ => return None,
    };
    if !any_profile {
        rule.profiles = [true; 3];
    }
    if ports_seen {
        // Keywords only: no numeric port matches; numbers with a keyword: the numbers.
        rule.ports = Some(if ports.is_empty() && ports_bad {
            Vec::new()
        } else {
            ports
        });
    }
    Some(rule)
}

/// `7443` or `7440-7450`.
fn port_range(v: &str) -> Option<(u16, u16)> {
    match v.split_once('-') {
        Some((a, b)) => Some((a.trim().parse().ok()?, b.trim().parse().ok()?)),
        None => {
            let p = v.trim().parse().ok()?;
            Some((p, p))
        }
    }
}

/// A path as it is compared: `%NAME%` expanded with `env`, a `\\?\` prefix dropped, `/` as `\`, lower case (Windows paths compare
/// without case, and the store keeps them as typed or lower-cased).
pub fn normalize_path(path: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match env(name) {
                    Some(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let out = out.strip_prefix(r"\\?\").unwrap_or(&out).replace('/', "\\");
    out.to_lowercase()
}

/// What the stored rules say for one profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every port asked for comes in (a rule allows it, or the firewall is off there).
    Allowed,
    /// No rule allows at least one of the ports, and none blocks it.
    NotAllowed,
    /// A rule blocks at least one of the ports for this program.
    Blocked,
}

/// [`Verdict`] per [`Profile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach([Verdict; 3]);

impl Reach {
    pub fn on(&self, p: Profile) -> Verdict {
        self.0[p.index()]
    }

    /// The profiles with verdict `v`, in [`Profile::ALL`] order.
    pub fn profiles(&self, v: Verdict) -> Vec<Profile> {
        Profile::ALL
            .into_iter()
            .filter(|p| self.on(*p) == v)
            .collect()
    }
}

/// Whether inbound traffic to `program` (normalized as by [`normalize_path`]) on each of `ports` (protocol number, local port: 6 TCP,
/// 17 UDP) comes in, per profile. A block rule beats an allow rule; an allow rule counts only where the profile allows exceptions.
/// `local` are the local store's rules, `policy` a group policy's.
pub fn reach(
    local: &[Rule],
    policy: &[Rule],
    profiles: [ProfileState; 3],
    program: &str,
    ports: &[(u8, u16)],
    env: &dyn Fn(&str) -> Option<String>,
) -> Reach {
    let mut out = [Verdict::Allowed; 3];
    for p in Profile::ALL {
        let state = profiles[p.index()];
        if !state.on {
            continue;
        }
        let local = if state.local_rules { local } else { &[] };
        let rules = || local.iter().chain(policy);
        let mut verdict = Verdict::Allowed;
        for &(proto, port) in ports {
            let applies = |r: &&Rule| {
                r.inbound
                    && r.active
                    && !r.elsewhere
                    && !r.narrowed
                    && r.profiles[p.index()]
                    && r.protocol.is_none_or(|x| x == proto)
                    && r.ports
                        .as_ref()
                        .is_none_or(|ranges| ranges.iter().any(|&(a, b)| a <= port && port <= b))
                    && r.app
                        .as_deref()
                        .is_none_or(|a| normalize_path(a, env) == program)
            };
            let blocked = rules().filter(applies).any(|r| !r.allow);
            let allowed = !state.no_exceptions && rules().filter(applies).any(|r| r.allow);
            let this = if blocked {
                Verdict::Blocked
            } else if allowed || state.default_allow {
                Verdict::Allowed
            } else {
                Verdict::NotAllowed
            };
            verdict = match (verdict, this) {
                (Verdict::Blocked, _) | (_, Verdict::Blocked) => Verdict::Blocked,
                (Verdict::NotAllowed, _) | (_, Verdict::NotAllowed) => Verdict::NotAllowed,
                _ => Verdict::Allowed,
            };
        }
        out[p.index()] = verdict;
    }
    Reach(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\me\AppData\Local\Programs\Agora\agora.exe";
    // As the store holds them after a person clicked "Allow" on the prompt (read on WHITE, the user part changed).
    const TCP: &str = r"v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Private|Profile=Public|App=C:\users\me\appdata\local\programs\agora\agora.exe|Name=agora.exe|Desc=agora.exe|Defer=User|";
    const UDP: &str = r"v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=17|Profile=Private|Profile=Public|App=C:\users\me\appdata\local\programs\agora\agora.exe|Name=agora.exe|Desc=agora.exe|Defer=User|";
    const PORTS: [(u8, u16); 2] = [(6, 7443), (17, 7446)];

    fn none(_: &str) -> Option<String> {
        None
    }

    fn of(rules: &[&str], profiles: [ProfileState; 3]) -> Reach {
        let rules: Vec<Rule> = rules.iter().filter_map(|s| parse_rule(s)).collect();
        reach(
            &rules,
            &[],
            profiles,
            &normalize_path(EXE, &none),
            &PORTS,
            &none,
        )
    }

    fn on() -> [ProfileState; 3] {
        [ProfileState::default(); 3]
    }

    #[test]
    fn the_prompts_two_rules_allow_the_program_on_private_and_public_only() {
        let r = of(&[TCP, UDP], on());
        assert_eq!(r.on(Profile::Private), Verdict::Allowed);
        assert_eq!(r.on(Profile::Public), Verdict::Allowed);
        assert_eq!(r.on(Profile::Domain), Verdict::NotAllowed);
    }

    #[test]
    fn one_protocol_alone_is_not_enough() {
        // TCP for the hub but not UDP for discovery: the discovery port does not come in.
        assert_eq!(of(&[TCP], on()).on(Profile::Private), Verdict::NotAllowed);
    }

    #[test]
    fn no_rule_another_program_an_outbound_or_inactive_rule_allow_nothing() {
        let other = UDP.replace(r"agora\agora.exe", r"other\other.exe");
        let out = TCP.replace("Dir=In", "Dir=Out");
        let off = UDP.replace("Active=TRUE", "Active=FALSE");
        let r = of(&[&other, &out, &off, TCP], on());
        assert_eq!(r.profiles(Verdict::NotAllowed), Profile::ALL.to_vec());
        assert_eq!(of(&[], on()).profiles(Verdict::Allowed), vec![]);
    }

    #[test]
    fn a_block_rule_for_the_program_beats_its_allow_rules() {
        let block = UDP
            .replace("Action=Allow", "Action=Block")
            .replace("|Profile=Public", "");
        let r = of(&[TCP, UDP, &block], on());
        assert_eq!(r.on(Profile::Private), Verdict::Blocked);
        assert_eq!(r.on(Profile::Public), Verdict::Allowed);
    }

    #[test]
    fn a_port_rule_for_any_program_counts_when_it_covers_the_port_and_protocol() {
        let tcp = "v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=7443|Name=hub|";
        let udp = "v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=7440-7450|Name=disco|";
        assert_eq!(
            of(&[tcp, udp], on()).profiles(Verdict::Allowed),
            Profile::ALL.to_vec()
        );
        let elsewhere = "v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=5353|Name=mdns|";
        assert_eq!(
            of(&[tcp, elsewhere], on()).on(Profile::Private),
            Verdict::NotAllowed
        );
        let keyword = "v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=RPC|Name=rpc|";
        assert_eq!(
            of(&[keyword, udp], on()).on(Profile::Private),
            Verdict::NotAllowed
        );
    }

    #[test]
    fn a_rule_narrowed_to_some_peers_counts_neither_way() {
        // A VPN's rule (read on WHITE, the address changed): any program, but only on the VPN's own address.
        let vpn = r"v2.33|Action=Allow|Active=TRUE|Dir=In|Profile=Domain|Profile=Private|LA4=100.64.0.1|Name=Tailscale-In|";
        assert_eq!(
            of(&[vpn], on()).profiles(Verdict::NotAllowed),
            Profile::ALL.to_vec()
        );
        let some = TCP.replace("Action=Allow", "Action=Block") + "RA4=LocalSubnet|";
        assert_eq!(
            of(&[TCP, UDP, &some], on()).on(Profile::Private),
            Verdict::Allowed
        );
    }

    #[test]
    fn an_unknown_condition_narrows_and_a_later_port_form_is_a_keyword() {
        // A field this does not know may be a condition: the rule does not count.
        let odd = TCP.replace("Defer=User|", "Zzz=1|");
        assert_eq!(
            of(&[&odd, UDP], on()).on(Profile::Private),
            Verdict::NotAllowed
        );
        // `LPort2_10` holds a keyword: no hub port, so the rule allows nothing here.
        let any = r"v2.10|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort2_10=IPHTTPSIn|Name=x|";
        assert_eq!(
            of(&[any, UDP], on()).on(Profile::Private),
            Verdict::NotAllowed
        );
        // Harmless fields keep the rule.
        let named = TCP.replace("Defer=User|", "Edge=TRUE|EmbedCtxt=x|Platform=2:6:2|");
        assert_eq!(
            of(&[&named, UDP], on()).on(Profile::Private),
            Verdict::Allowed
        );
    }

    #[test]
    fn a_policy_without_local_merge_leaves_only_its_own_rules() {
        let rules: Vec<Rule> = [TCP, UDP].iter().filter_map(|s| parse_rule(s)).collect();
        let mut profiles = on();
        profiles[1].local_rules = false;
        let program = normalize_path(EXE, &none);
        let r = reach(&rules, &[], profiles, &program, &PORTS, &none);
        assert_eq!(r.on(Profile::Private), Verdict::NotAllowed);
        assert_eq!(r.on(Profile::Public), Verdict::Allowed);
        let r = reach(&[], &rules, profiles, &program, &PORTS, &none);
        assert_eq!(r.on(Profile::Private), Verdict::Allowed);
    }

    #[test]
    fn a_service_or_packaged_app_rule_is_never_this_program() {
        let svc = "v2.10|Action=Allow|Active=TRUE|Dir=In|Svc=SomeService|Name=svc|";
        let pkg = "v2.10|Action=Allow|Active=TRUE|Dir=In|PFN=Some.App_123|Name=app|";
        assert_eq!(
            of(&[svc, pkg], on()).on(Profile::Private),
            Verdict::NotAllowed
        );
    }

    #[test]
    fn the_profiles_switches_decide_before_the_rules() {
        let mut p = on();
        p[1].on = false; // private: firewall off
        p[2].no_exceptions = true; // public: block all incoming
        p[0].default_allow = true; // domain: inbound allowed by default
        let r = of(&[TCP, UDP], p);
        assert_eq!(r.on(Profile::Private), Verdict::Allowed);
        assert_eq!(r.on(Profile::Public), Verdict::NotAllowed);
        assert_eq!(r.on(Profile::Domain), Verdict::Allowed);
    }

    #[test]
    fn paths_compare_without_case_prefix_or_slash_and_with_environment_names() {
        let env = |n: &str| (n == "LOCALAPPDATA").then(|| r"C:\Users\me\AppData\Local".to_string());
        assert_eq!(
            normalize_path(r"%LOCALAPPDATA%\Programs\Agora\agora.exe", &env),
            normalize_path(
                r"\\?\C:/Users/ME/appdata/local/programs/agora/AGORA.EXE",
                &env
            )
        );
        assert_eq!(normalize_path("%UNKNOWN%\\x", &env), "%unknown%\\x");
        assert_eq!(normalize_path("100%", &env), "100%");
    }

    #[test]
    fn strings_that_are_not_rules_are_skipped() {
        assert!(parse_rule("v1.0|Action=Allow|Dir=In|").is_none());
        assert!(parse_rule("v2.10|Active=TRUE|Dir=In|").is_none());
        assert!(parse_rule("v2.10|Action=Allow|Dir=Sideways|").is_none());
        assert!(parse_rule("").is_none());
    }
}
