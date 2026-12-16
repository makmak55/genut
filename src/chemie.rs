//! Chemie-Prüfungen: Summenformeln, Reaktionsgleichungen, SMILES-Atome.
//!
//! Die SMILES-Auswertung ist bewusst einfach gehalten (organische Teilmenge, Ringe, Zweige,
//! Ladungen); sie zählt Atome für die Summenformel-Prüfung, zeichnet aber keine Strukturen.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub const ELEMENTE: &str = "H He Li Be B C N O F Ne Na Mg Al Si P S Cl Ar K Ca Sc Ti V Cr Mn Fe Co Ni Cu Zn Ga Ge As Se Br Kr \
Rb Sr Y Zr Nb Mo Tc Ru Rh Pd Ag Cd In Sn Sb Te I Xe Cs Ba La Ce Pr Nd Pm Sm Eu Gd Tb Dy Ho Er Tm Yb Lu Hf Ta W Re \
Os Ir Pt Au Hg Tl Pb Bi Po At Rn Fr Ra Ac Th Pa U Np Pu Am Cm Bk Cf Es Fm Md No Lr Rf Db Sg Bh Hs Mt Ds Rg Cn Nh \
Fl Mc Lv Ts Og D";

static ELEMENT_SET: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| ELEMENTE.split_whitespace().collect());

/// Bruchzahl für Atomzahlen und Ladungen (Koeffizienten dürfen 1/2 sein).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bruch {
    pub z: i128,
    pub n: i128,
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Bruch {
    pub fn neu(z: i128, n: i128) -> Self {
        assert!(n != 0);
        let (mut z, mut n) = (z, n);
        if n < 0 {
            z = -z;
            n = -n;
        }
        let g = gcd(z, n);
        Self { z: z / g, n: n / g }
    }

    pub fn ganz(i: i128) -> Self {
        Self { z: i, n: 1 }
    }

    fn add(self, other: Self) -> Self {
        Self::neu(self.z * other.n + other.z * self.n, self.n * other.n)
    }

    fn mul_i(self, i: i128) -> Self {
        Self::neu(self.z * i, self.n)
    }

    /// Dezimalzahl (`1,5`, `0.25`) oder Bruch (`2/3`).
    pub fn aus_text(text: &str) -> Option<Self> {
        let text = text.trim().replace(',', ".");
        if let Some((z, n)) = text.split_once('/') {
            let z = z.parse::<i128>().ok()?;
            let n = n.parse::<i128>().ok()?;
            return Some(Self::neu(z, n));
        }
        if let Some((ganz, nach)) = text.split_once('.') {
            let ganz: i128 = if ganz.is_empty() {
                0
            } else {
                ganz.parse().ok()?
            };
            let nach: i128 = nach.parse().ok()?;
            let n = 10i128.checked_pow(nach.to_string().len() as u32)?;
            return Some(Self::neu(ganz * n + nach, n));
        }
        text.parse::<i128>().ok().map(Self::ganz)
    }
}

impl std::fmt::Display for Bruch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.n == 1 {
            write!(f, "{}", self.z)
        } else {
            write!(f, "{}/{}", self.z, self.n)
        }
    }
}

// ---------------------------------------------------------------- Summenformeln

type Atome = HashMap<String, i128>;

fn atome_add(ziel: &mut Atome, quelle: &Atome, faktor: i128) {
    for (el, n) in quelle {
        *ziel.entry(el.clone()).or_insert(0) += n * faktor;
    }
}

/// Atome einer Summenformel ohne Ladung, z. B. `Ca(OH)2`, `[Cu(NH3)4]SO4`, `CuSO4*5H2O`.
pub fn formel_atome(f: &str) -> Result<Atome, String> {
    let mut gesamt = Atome::new();
    for teil in f.split(['*', '·', '.']) {
        let teil = teil.trim();
        if teil.is_empty() {
            continue;
        }
        let zeichen: Vec<char> = teil.chars().collect();
        let mut i = 0;
        while i < zeichen.len() && zeichen[i].is_ascii_digit() {
            i += 1;
        }
        let faktor: i128 = if i > 0 {
            teil[..i]
                .parse()
                .map_err(|_| format!("Formel nicht lesbar: {f:?}"))?
        } else {
            1
        };
        let rest: String = zeichen[i..].iter().collect();
        let rest_zeichen: Vec<char> = rest.chars().collect();
        let (atome, pos) = gruppe(&rest_zeichen, 0)?;
        if pos != rest_zeichen.len() {
            let bei: String = rest_zeichen[pos..].iter().collect();
            return Err(format!("Formel nicht lesbar: {f:?} (bei {bei:?})"));
        }
        atome_add(&mut gesamt, &atome, faktor);
    }
    Ok(gesamt)
}

fn gruppe(s: &[char], mut i: usize) -> Result<(Atome, usize), String> {
    let mut c = Atome::new();
    while i < s.len() {
        let ch = s[i];
        if ch == '(' || ch == '[' {
            let (inner, weiter) = gruppe(s, i + 1)?;
            i = weiter;
            if i >= s.len() || (s[i] != ')' && s[i] != ']') {
                let text: String = s.iter().collect();
                return Err(format!("Klammer nicht geschlossen in {text:?}"));
            }
            i += 1;
            let mut n = 0i128;
            while i < s.len() && s[i].is_ascii_digit() {
                n = n * 10 + s[i].to_digit(10).unwrap() as i128;
                i += 1;
            }
            atome_add(&mut c, &inner, if n == 0 { 1 } else { n });
        } else if ch == ')' || ch == ']' {
            return Ok((c, i));
        } else {
            if !ch.is_ascii_uppercase() {
                return Err(format!(
                    "unerwartetes Zeichen {ch:?} in {}",
                    s.iter().collect::<String>()
                ));
            }
            let mut el = ch.to_string();
            i += 1;
            if i < s.len() && s[i].is_ascii_lowercase() {
                el.push(s[i]);
                i += 1;
            }
            if !ELEMENT_SET.contains(el.as_str()) {
                return Err(format!("unbekanntes Element {el:?}"));
            }
            let mut n = 0i128;
            while i < s.len() && s[i].is_ascii_digit() {
                n = n * 10 + s[i].to_digit(10).unwrap() as i128;
                i += 1;
            }
            *c.entry(el).or_insert(0) += if n == 0 { 1 } else { n };
        }
    }
    Ok((c, i))
}

// ---------------------------------------------------------------- Reaktionsgleichungen

fn pfeil_re() -> &'static regex::Regex {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\s*(?:<=>>|<<=>|<=>|<->|->|<-|=)(?:\[[^\]]*\]){0,2}\s*").unwrap()
    });
    &RE
}

fn zustand_re() -> &'static regex::Regex {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\s*\((?:s|l|g|aq|fl)\)$").unwrap());
    &RE
}

fn koeff_re() -> &'static regex::Regex {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^(\d+(?:[.,]\d+)?(?:/\d+)?)\s*").unwrap());
    &RE
}

/// Lädt die Ladung am Ende ab: `^3+`, `^+`, `OH-`. Liefert (Ladung, Startindex).
fn ladung_am_ende(t: &str) -> Option<(i128, usize)> {
    static CARET: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\^\{?([0-9]*)([+-])\}?$").unwrap());
    if let Some(m) = CARET.captures(t) {
        let zahl: i128 = m
            .get(1)
            .map(|z| z.as_str())
            .filter(|z| !z.is_empty())
            .map(|z| z.parse().unwrap())
            .unwrap_or(1);
        let vorz = if &m[2] == "+" { 1 } else { -1 };
        return Some((zahl * vorz, m.get(0).unwrap().start()));
    }
    let bytes = t.as_bytes();
    let letzt = *bytes.last()?;
    if letzt == b'+' || letzt == b'-' {
        let davor = if bytes.len() >= 2 {
            Some(bytes[bytes.len() - 2] as char)
        } else {
            None
        };
        if !matches!(davor, Some(c) if c.is_ascii_digit() || c == '^') {
            return Some((if letzt == b'+' { 1 } else { -1 }, t.len() - 1));
        }
    }
    None
}

fn plus_re() -> &'static regex::Regex {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\s\+\s").unwrap());
    &RE
}

/// Ein Teilchen: Koeffizient, Atome, Ladung.
fn teilchen(t: &str) -> Result<(Bruch, Atome, i128), String> {
    let mut t = t.trim().to_string();
    if let Some(m) = regex::Regex::new(r"\s+[v^]$").unwrap().find(&t) {
        t.truncate(m.start());
    }
    t = zustand_re().replace(&t, "").to_string();
    let mut koeff = Bruch::ganz(1);
    if let Some(m) = koeff_re().captures(&t) {
        let rest = &t[m.get(0).unwrap().end()..];
        if rest.starts_with(|c: char| c.is_ascii_uppercase() || c == '(' || c == '[' || c == 'e') {
            koeff = Bruch::aus_text(&m[1]).unwrap_or(Bruch::ganz(1));
            t = rest.trim().to_string();
        }
    }
    if matches!(t.as_str(), "e-" | "e^-" | "e^{-}") {
        return Ok((koeff, Atome::new(), -1));
    }
    let mut ladung = 0i128;
    if let Some((q, start)) = ladung_am_ende(&t) {
        ladung = q;
        t.truncate(start);
    }
    t = t.replace(['{', '}'], "").replace('_', "");
    Ok((koeff, formel_atome(&t)?, ladung))
}

fn seite(text: &str) -> Result<(HashMap<String, Bruch>, Bruch), String> {
    let mut atome: HashMap<String, Bruch> = HashMap::new();
    let mut ladung = Bruch::ganz(0);
    for t in plus_re().split(text.trim()) {
        if t.trim().is_empty() {
            continue;
        }
        let (k, a, q) = teilchen(t)?;
        for (el, n) in a {
            let eintrag = atome.entry(el).or_insert(Bruch::ganz(0));
            *eintrag = eintrag.add(k.mul_i(n));
        }
        ladung = ladung.add(k.mul_i(q));
    }
    Ok((atome, ladung))
}

/// Prüft, ob eine Reaktionsgleichung (mhchem-Syntax ohne `\ce{}`) ausgeglichen ist.
pub fn check_reaktion(gleichung: &str) -> (bool, String) {
    let mut g = gleichung.trim().to_string();
    if g.starts_with("\\ce{") && g.ends_with('}') {
        g = g[4..g.len() - 1].to_string();
    }
    let teile: Vec<&str> = pfeil_re().splitn(&g, 2).collect();
    if teile.len() != 2 {
        return (
            false,
            format!("kein Reaktionspfeil (->, <=>) in {gleichung:?}"),
        );
    }
    let (la, lq) = match seite(teile[0]) {
        Ok(x) => x,
        Err(e) => return (false, format!("Reaktionsgleichung {gleichung:?}: {e}")),
    };
    let (ra, rq) = match seite(teile[1]) {
        Ok(x) => x,
        Err(e) => return (false, format!("Reaktionsgleichung {gleichung:?}: {e}")),
    };
    let mut elemente: Vec<&String> = la.keys().chain(ra.keys()).collect();
    elemente.sort();
    elemente.dedup();
    let mut probleme = Vec::new();
    for el in elemente {
        let links = la.get(el).copied().unwrap_or(Bruch::ganz(0));
        let rechts = ra.get(el).copied().unwrap_or(Bruch::ganz(0));
        if links != rechts {
            probleme.push(format!("{el}: links {links}, rechts {rechts}"));
        }
    }
    if lq != rq {
        probleme.push(format!("Ladung: links {lq}, rechts {rq}"));
    }
    if probleme.is_empty() {
        (true, String::new())
    } else {
        (
            false,
            format!(
                "Gleichung {gleichung:?} nicht ausgeglichen – {}",
                probleme.join("; ")
            ),
        )
    }
}

// ---------------------------------------------------------------- SMILES

#[derive(Debug, Clone)]
struct SmilesAtom {
    symbol: String,
    aromatisch: bool,
    h_explizit: Option<i128>,
    bindungssumme: f64,
}

fn valenz(symbol: &str) -> i128 {
    match symbol {
        "C" | "Si" => 4,
        "N" | "P" => 3,
        "O" | "S" => 2,
        "B" => 3,
        "F" | "Cl" | "Br" | "I" => 1,
        _ => 0,
    }
}

/// Atome inkl. impliziter H, z. B. `CCO` → C2 H6 O1.
pub fn smiles_atome(smiles: &str) -> Result<HashMap<String, i128>, String> {
    let s: Vec<char> = smiles.trim().chars().collect();
    if s.is_empty() {
        return Err(format!("SMILES {smiles:?} ist nicht lesbar"));
    }
    let mut atome: Vec<SmilesAtom> = Vec::new();
    let mut prev: Option<usize> = None;
    let mut zweige: Vec<Option<usize>> = Vec::new();
    let mut ringe: HashMap<u32, (usize, Option<f64>)> = HashMap::new();
    let mut bindung: Option<f64> = None;
    let mut i = 0;

    fn verbinden(atome: &mut [SmilesAtom], a: usize, b: usize, ordnung: f64) {
        atome[a].bindungssumme += ordnung;
        atome[b].bindungssumme += ordnung;
    }

    fn ordnung(atome: &[SmilesAtom], a: usize, b: usize, gewaehlt: Option<f64>) -> f64 {
        gewaehlt.unwrap_or_else(|| {
            if atome[a].aromatisch && atome[b].aromatisch {
                1.5
            } else {
                1.0
            }
        })
    }

    while i < s.len() {
        let ch = s[i];
        match ch {
            '(' => {
                zweige.push(prev);
                i += 1;
            }
            ')' => {
                prev = zweige
                    .pop()
                    .ok_or_else(|| format!("Klammer zu viel in {smiles:?}"))?;
                i += 1;
            }
            '.' => {
                prev = None;
                i += 1;
            }
            '-' | '=' | '#' | ':' | '/' | '\\' => {
                bindung = Some(match ch {
                    '-' | '/' | '\\' => 1.0,
                    '=' => 2.0,
                    '#' => 3.0,
                    _ => 1.5,
                });
                i += 1;
            }
            '%' => {
                if i + 2 >= s.len() {
                    return Err(format!("Ringkennung unvollständig in {smiles:?}"));
                }
                let nr: u32 = s[i + 1..i + 3].iter().collect::<String>().parse().unwrap();
                i += 3;
                i = ring_schliessen(&mut atome, &mut ringe, prev, nr, bindung, i)?;
                bindung = None;
            }
            '0'..='9' => {
                let nr = ch.to_digit(10).unwrap();
                i += 1;
                i = ring_schliessen(&mut atome, &mut ringe, prev, nr, bindung, i)?;
                bindung = None;
            }
            '[' => {
                let ende = s[i..]
                    .iter()
                    .position(|c| *c == ']')
                    .ok_or_else(|| format!("[ ohne ] in {smiles:?}"))?
                    + i;
                let inhalt: String = s[i + 1..ende].iter().collect();
                let atom = bracket_atom(&inhalt)?;
                atome.push(atom);
                let neu = atome.len() - 1;
                if let Some(p) = prev {
                    let o = ordnung(&atome, p, neu, bindung);
                    verbinden(&mut atome, p, neu, o);
                }
                prev = Some(neu);
                bindung = None;
                i = ende + 1;
            }
            _ => {
                let (atom, verbraucht) = organisches_atom(&s[i..])?;
                atome.push(atom);
                let neu = atome.len() - 1;
                if let Some(p) = prev {
                    let o = ordnung(&atome, p, neu, bindung);
                    verbinden(&mut atome, p, neu, o);
                }
                prev = Some(neu);
                bindung = None;
                i += verbraucht;
            }
        }
    }

    if !ringe.is_empty() {
        return Err(format!("Ring nicht geschlossen in {smiles:?}"));
    }
    if !zweige.is_empty() {
        return Err(format!("Klammer nicht geschlossen in {smiles:?}"));
    }

    let mut zaehler: HashMap<String, i128> = HashMap::new();
    for atom in &atome {
        *zaehler.entry(atom.symbol.clone()).or_insert(0) += 1;
        let h = match atom.h_explizit {
            Some(h) => h,
            None => {
                let v = valenz(&atom.symbol);
                if v == 0 {
                    0
                } else {
                    (v as f64 - atom.bindungssumme).round().max(0.0) as i128
                }
            }
        };
        *zaehler.entry("H".to_string()).or_insert(0) += h;
    }
    zaehler.retain(|_, n| *n != 0);
    Ok(zaehler)
}

fn ring_schliessen(
    atome: &mut Vec<SmilesAtom>,
    ringe: &mut HashMap<u32, (usize, Option<f64>)>,
    prev: Option<usize>,
    nr: u32,
    bindung: Option<f64>,
    i: usize,
) -> Result<usize, String> {
    let Some(neu) = prev else {
        return Err("Ringkennung ohne Atom".to_string());
    };
    if let Some((alt, ordnung_alt)) = ringe.remove(&nr) {
        let o = bindung.or(ordnung_alt).unwrap_or_else(|| {
            if atome[alt].aromatisch && atome[neu].aromatisch {
                1.5
            } else {
                1.0
            }
        });
        atome[alt].bindungssumme += o;
        atome[neu].bindungssumme += o;
    } else {
        ringe.insert(nr, (neu, bindung));
    }
    Ok(i)
}

fn organisches_atom(s: &[char]) -> Result<(SmilesAtom, usize), String> {
    let zwei: String = s.iter().take(2).collect();
    if matches!(zwei.as_str(), "Cl" | "Br") {
        return Ok((
            SmilesAtom {
                symbol: zwei,
                aromatisch: false,
                h_explizit: None,
                bindungssumme: 0.0,
            },
            2,
        ));
    }
    let ch = s[0];
    let (symbol, aromatisch) = match ch {
        'B' => ("B".to_string(), false),
        'C' => ("C".to_string(), false),
        'N' => ("N".to_string(), false),
        'O' => ("O".to_string(), false),
        'P' => ("P".to_string(), false),
        'S' => ("S".to_string(), false),
        'F' => ("F".to_string(), false),
        'I' => ("I".to_string(), false),
        'b' => ("B".to_string(), true),
        'c' => ("C".to_string(), true),
        'n' => ("N".to_string(), true),
        'o' => ("O".to_string(), true),
        'p' => ("P".to_string(), true),
        's' => ("S".to_string(), true),
        _ => return Err(format!("unerwartetes Zeichen {ch:?}")),
    };
    Ok((
        SmilesAtom {
            symbol,
            aromatisch,
            h_explizit: None,
            bindungssumme: 0.0,
        },
        1,
    ))
}

fn bracket_atom(inhalt: &str) -> Result<SmilesAtom, String> {
    let zeichen: Vec<char> = inhalt.chars().collect();
    let mut i = 0;
    let mut symbol = zeichen
        .first()
        .map(|c| c.to_string())
        .ok_or_else(|| "leeres Atom []".to_string())?;
    let mut aromatisch = false;
    if symbol.chars().next().unwrap().is_ascii_lowercase() {
        aromatisch = true;
        symbol = symbol.to_uppercase();
    }
    i += 1;
    if i < zeichen.len() && zeichen[i].is_ascii_lowercase() {
        let zwei: String = zeichen[..2].iter().collect();
        if matches!(zwei.as_str(), "se" | "as") {
            symbol = if zwei == "se" {
                "Se".into()
            } else {
                "As".into()
            };
            i += 1;
        } else if !aromatisch && matches!(zwei.as_str(), "Cl" | "Br") {
            symbol = zwei;
            i += 1;
        }
    }
    if !ELEMENT_SET.contains(symbol.as_str()) {
        return Err(format!("unbekanntes Element {symbol:?} in [{inhalt}]"));
    }
    let mut h: Option<i128> = None;
    let mut rest = &zeichen[i..];
    if let Some(pos) = rest.iter().position(|c| *c == 'H') {
        let mut n = 0i128;
        let mut j = pos + 1;
        while j < rest.len() && rest[j].is_ascii_digit() {
            n = n * 10 + rest[j].to_digit(10).unwrap() as i128;
            j += 1;
        }
        h = Some(if n == 0 { 1 } else { n });
        rest = &rest[j..];
    }
    // Ladung zählt hier nicht für H; @, @@, : werden übergangen.
    let _ = rest;
    Ok(SmilesAtom {
        symbol,
        aromatisch,
        h_explizit: h.or(Some(0)),
        bindungssumme: 0.0,
    })
}

/// Prüft, ob Summenformel und Halbstrukturformel zum SMILES passen.
pub fn check_struktur(
    smiles: &str,
    summenformel: &str,
    halbstruktur: Option<&str>,
) -> (bool, String) {
    let ist = match smiles_atome(smiles) {
        Ok(a) => a,
        Err(e) => return (false, e),
    };
    let mut probleme = Vec::new();
    for (art, formel) in [
        ("Summenformel", Some(summenformel)),
        ("Halbstrukturformel", halbstruktur),
    ] {
        let Some(formel) = formel.filter(|f| !f.is_empty()) else {
            continue;
        };
        let roh = ohne_ladung(formel);
        let roh = roh.replace(['-', '=', '#', '≡', '–', '—'], "");
        match formel_atome(&roh) {
            Err(e) => probleme.push(format!("{art} {formel:?}: {e}")),
            Ok(soll) => {
                let mut alle: Vec<&String> = soll.keys().chain(ist.keys()).collect();
                alle.sort();
                alle.dedup();
                let diff: Vec<String> = alle
                    .iter()
                    .filter(|el| {
                        soll.get(el.as_str()).copied().unwrap_or(0)
                            != ist.get(el.as_str()).copied().unwrap_or(0)
                    })
                    .map(|el| {
                        format!(
                            "{el}: {} statt {}",
                            soll.get(el.as_str()).copied().unwrap_or(0),
                            ist.get(el.as_str()).copied().unwrap_or(0)
                        )
                    })
                    .collect();
                if !diff.is_empty() {
                    probleme.push(format!(
                        "{art} {formel:?} passt nicht zum SMILES {smiles:?} – {}",
                        diff.join("; ")
                    ));
                }
            }
        }
    }
    if probleme.is_empty() {
        (true, String::new())
    } else {
        (false, probleme.join(" · "))
    }
}

fn ohne_ladung(f: &str) -> String {
    let mut f = f.trim().to_string();
    if f.starts_with("\\ce{") && f.ends_with('}') {
        f = f[4..f.len() - 1].to_string();
    }
    if let Some((_, start)) = ladung_am_ende(f.trim()) {
        f.truncate(start);
    }
    f.replace(['{', '}'], "").replace('_', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formeln() {
        assert_eq!(formel_atome("H2O").unwrap()["H"], 2);
        assert_eq!(formel_atome("Ca(OH)2").unwrap()["O"], 2);
        assert_eq!(formel_atome("Ca(OH)2").unwrap()["Ca"], 1);
        assert_eq!(formel_atome("[Cu(NH3)4]SO4").unwrap()["N"], 4);
        assert_eq!(formel_atome("CuSO4*5H2O").unwrap()["O"], 9);
        assert_eq!(formel_atome("CuSO4*5H2O").unwrap()["H"], 10);
        assert!(formel_atome("H2Xx").is_err());
        assert!(formel_atome("Ca(OH2").is_err());
    }

    #[test]
    fn reaktionen() {
        assert_eq!(check_reaktion("2H2 + O2 -> 2H2O").0, true);
        assert_eq!(check_reaktion("H2 + O2 -> H2O").0, false);
        let (ok, m) = check_reaktion("Fe^3+ + 3OH- -> Fe(OH)3");
        assert!(ok, "{m}");
        let (ok, _) = check_reaktion("\\ce{2H2 + O2 -> 2H2O}");
        assert!(ok);
        assert!(!check_reaktion("H2O").0);
        let (_, m) = check_reaktion("2H2 + O2 -> 2H2O + Na");
        assert!(m.contains("nicht ausgeglichen"));
    }

    #[test]
    fn ladung_zaehlt() {
        let (ok, m) = check_reaktion("Na -> Na+ + e-");
        assert!(ok, "{m}");
        assert!(!check_reaktion("Na -> Na+").0);
    }

    #[test]
    fn bruch() {
        assert_eq!(Bruch::aus_text("1,5").unwrap(), Bruch::neu(3, 2));
        assert_eq!(Bruch::aus_text("2/3").unwrap(), Bruch::neu(2, 3));
        assert_eq!(Bruch::aus_text("0.25").unwrap(), Bruch::neu(1, 4));
        assert_eq!(Bruch::neu(4, 6).to_string(), "2/3");
    }

    #[test]
    fn smiles_atome_zaehlt() {
        let ethanol = smiles_atome("CCO").unwrap();
        assert_eq!(ethanol["C"], 2);
        assert_eq!(ethanol["H"], 6);
        assert_eq!(ethanol["O"], 1);
        let benzol = smiles_atome("c1ccccc1").unwrap();
        assert_eq!(benzol["C"], 6);
        assert_eq!(benzol["H"], 6);
        let essig = smiles_atome("CC(=O)O").unwrap();
        assert_eq!(essig["C"], 2);
        assert_eq!(essig["H"], 4);
        assert_eq!(essig["O"], 2);
        assert!(smiles_atome("").is_err());
        assert!(smiles_atome("C1CC").is_err());
    }

    #[test]
    fn struktur_check() {
        assert_eq!(
            check_struktur("CCO", "C2H6O", Some("CH3-CH2-OH")),
            (true, String::new())
        );
        let (ok, m) = check_struktur("CCO", "CH4", None);
        assert!(!ok);
        assert!(m.contains("Summenformel"));
    }
}
