//! Subnetz-Prüfungen (IPv4 und IPv6), Ersatz für Pythons `ipaddress`.

use crate::schema::SubnetzWerte;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, PartialEq)]
pub struct NetzWerte {
    pub netzadresse: String,
    pub praefix: u8,
    pub version: u8,
    pub maske: Option<String>,
    pub broadcast: Option<String>,
    /// Nutzbare Hosts; bei extrem großen IPv6-Netzen gesättigt (u128).
    pub hosts: Option<u128>,
    pub erster_host: Option<String>,
    pub letzter_host: Option<String>,
}

/// Adresse mit oder ohne Präfix (`192.168.1.10/24`, `2001:db8::1/64`).
pub fn parse_interface(text: &str) -> Result<(IpAddr, u8), String> {
    let text = text.trim();
    let (addr, praefix) = match text.split_once('/') {
        Some((addr, praefix)) => (addr.trim(), Some(praefix.trim())),
        None => (text, None),
    };
    let addr: IpAddr = addr
        .parse()
        .map_err(|_| format!("{text:?} ist keine IP-Adresse"))?;
    let max = if addr.is_ipv4() { 32 } else { 128 };
    let praefix: u8 = match praefix {
        Some(p) => p
            .parse()
            .map_err(|_| format!("ungültiges Präfix {p:?}"))?,
        None => max,
    };
    if praefix > max {
        return Err(format!("Präfix {praefix} ist größer als {max}"));
    }
    Ok((addr, praefix))
}

pub fn subnetz_werte(netz: &str) -> Result<NetzWerte, String> {
    let (addr, p) = parse_interface(netz)?;
    match addr {
        IpAddr::V4(addr) => {
            let p32 = p as u32;
            let maske = if p == 0 { 0 } else { u32::MAX << (32 - p32) };
            let netz_u = u32::from(addr) & maske;
            let broadcast_u = netz_u | !maske;
            let anz = 1u128 << (32 - p32);
            let (hosts, erster, letzter) = if p <= 30 {
                (
                    anz - 2,
                    Ipv4Addr::from(netz_u + 1),
                    Ipv4Addr::from(broadcast_u - 1),
                )
            } else {
                (
                    anz,
                    Ipv4Addr::from(netz_u),
                    Ipv4Addr::from(broadcast_u),
                )
            };
            Ok(NetzWerte {
                netzadresse: Ipv4Addr::from(netz_u).to_string(),
                praefix: p,
                version: 4,
                maske: Some(Ipv4Addr::from(maske).to_string()),
                broadcast: Some(Ipv4Addr::from(broadcast_u).to_string()),
                hosts: Some(hosts),
                erster_host: Some(erster.to_string()),
                letzter_host: Some(letzter.to_string()),
            })
        }
        IpAddr::V6(addr) => {
            let addr_u = u128::from(addr);
            let maske: u128 = if p == 0 {
                0
            } else {
                u128::MAX << (128 - p as u32)
            };
            let netz_u = addr_u & maske;
            let broadcast_u = netz_u | !maske;
            let anz: u128 = if p == 0 {
                // 2^128 passt nicht in u128; gesättigt.
                u128::MAX
            } else {
                1u128 << (128 - p as u32)
            };
            let erster = netz_u + u128::from(p < 128);
            Ok(NetzWerte {
                netzadresse: Ipv6Addr::from(netz_u).to_string(),
                praefix: p,
                version: 6,
                maske: None,
                broadcast: Some(Ipv6Addr::from(broadcast_u).to_string()),
                hosts: Some(anz),
                erster_host: Some(Ipv6Addr::from(erster).to_string()),
                letzter_host: Some(Ipv6Addr::from(broadcast_u).to_string()),
            })
        }
    }
}

fn ip_gleich(a: &str, b: &str) -> bool {
    let links = a.trim().split('/').next().unwrap_or("").trim();
    let rechts = b.trim().split('/').next().unwrap_or("").trim();
    match (links.parse::<IpAddr>(), rechts.parse::<IpAddr>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.trim() == b.trim(),
    }
}

/// Prüft die angegebenen Erwartungswerte. Liefert (ok, Meldung).
pub fn check_subnetz(netz: &str, erwartet: &SubnetzWerte) -> (bool, String) {
    let w = match subnetz_werte(netz) {
        Ok(w) => w,
        Err(e) => return (false, format!("{netz:?} ist keine gültige Adresse mit Präfix ({e})")),
    };
    let mut probleme = Vec::new();
    macro_rules! text {
        ($feld:expr, $name:expr, $key:literal) => {
            if let Some(soll) = &$feld {
                match &$name {
                    Some(ist) => {
                        if !ip_gleich(soll, ist) {
                            probleme.push(format!("{}: angegeben {}, richtig {}", $key, soll, ist));
                        }
                    }
                    None => probleme.push(format!(
                        "{} gibt es bei IPv{} nicht",
                        $key,
                        w.version
                    )),
                }
            }
        };
    }
    text!(erwartet.netzadresse, Some(w.netzadresse.clone()), "netzadresse");
    text!(erwartet.broadcast, w.broadcast, "broadcast");
    text!(erwartet.erster_host, w.erster_host, "erster_host");
    text!(erwartet.letzter_host, w.letzter_host, "letzter_host");
    text!(erwartet.maske, w.maske, "maske");
    if let Some(soll) = erwartet.hosts {
        match w.hosts {
            Some(ist) if ist == soll as u128 => {}
            Some(ist) => probleme.push(format!("hosts: angegeben {soll}, richtig {ist}")),
            None => probleme.push(format!("hosts gibt es bei IPv{} nicht", w.version)),
        }
    }
    if let Some(soll) = erwartet.praefix {
        if i64::from(w.praefix) != soll {
            probleme.push(format!("praefix: angegeben {soll}, richtig {}", w.praefix));
        }
    }
    if probleme.is_empty() {
        (true, String::new())
    } else {
        (false, format!("Subnetz {netz}: {}", probleme.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::SubnetzWerte;

    #[test]
    fn ipv4_24() {
        let w = subnetz_werte("192.168.1.10/24").unwrap();
        assert_eq!(w.netzadresse, "192.168.1.0");
        assert_eq!(w.maske.as_deref(), Some("255.255.255.0"));
        assert_eq!(w.broadcast.as_deref(), Some("192.168.1.255"));
        assert_eq!(w.hosts, Some(254));
        assert_eq!(w.erster_host.as_deref(), Some("192.168.1.1"));
        assert_eq!(w.letzter_host.as_deref(), Some("192.168.1.254"));
        assert_eq!(w.praefix, 24);
    }

    #[test]
    fn ipv4_grenzfaelle() {
        let p32 = subnetz_werte("10.0.0.5/32").unwrap();
        assert_eq!(p32.hosts, Some(1));
        assert_eq!(p32.erster_host.as_deref(), Some("10.0.0.5"));
        let p31 = subnetz_werte("10.0.0.4/31").unwrap();
        assert_eq!(p31.hosts, Some(2));
        assert_eq!(p31.erster_host.as_deref(), Some("10.0.0.4"));
        assert_eq!(p31.letzter_host.as_deref(), Some("10.0.0.5"));
        let p0 = subnetz_werte("1.2.3.4/0").unwrap();
        assert_eq!(p0.netzadresse, "0.0.0.0");
        assert_eq!(p0.broadcast.as_deref(), Some("255.255.255.255"));
    }

    #[test]
    fn ipv6_64() {
        let w = subnetz_werte("2001:db8::1/64").unwrap();
        assert_eq!(w.netzadresse, "2001:db8::");
        assert_eq!(w.maske, None);
        assert_eq!(w.hosts, Some(1 << 64));
        assert_eq!(w.erster_host.as_deref(), Some("2001:db8::1"));
        assert_eq!(w.praefix, 64);
    }

    #[test]
    fn check_meldungen() {
        let nur_netz: SubnetzWerte = serde_json::from_str(r#"{"netzadresse":"192.168.1.0"}"#).unwrap();
        assert_eq!(check_subnetz("192.168.1.10/24", &nur_netz), (true, String::new()));
        let falsch: SubnetzWerte = serde_json::from_str(r#"{"netzadresse":"192.168.1.5","hosts":200}"#).unwrap();
        let (ok, meldung) = check_subnetz("192.168.1.10/24", &falsch);
        assert!(!ok);
        assert!(meldung.contains("netzadresse"));
        assert!(meldung.contains("hosts"));
        let maske_v6: SubnetzWerte = serde_json::from_str(r#"{"maske":"ffff::"}"#).unwrap();
        let (ok, meldung) = check_subnetz("2001:db8::1/64", &maske_v6);
        assert!(!ok);
        assert!(meldung.contains("IPv6"));
    }
}
