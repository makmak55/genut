//! Prüfer.
//!
//! `pruefe(doc, ids, fotos)` prüft die Elemente der obersten Ebene (Blöcke in Themen,
//! Aufgaben, Karten, Fragen) mit den angegebenen IDs, schreibt `pruefung`/`gesperrt`/
//! `ausdruck_js` direkt ins Dokument und gibt `{id: Pruefung}` zurück.

use crate::chemie::{check_reaktion, check_struktur};
use crate::config::{node_befehl, wurzel};
use crate::einheiten;
use crate::mathe;
use crate::patch::Position;
use crate::schema::{
    Aufgabe, Block, Check, Dokument, Frage, FrageArt, Karte, Pruefung, PruefungStatus, SqlErgebnis,
};
use crate::sql;
use crate::subnetz;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

pub const MD_FELDER: [&str; 11] = [
    "md",
    "erklaerung_md",
    "titel",
    "beschriftung",
    "aufgabe_md",
    "anweisung_md",
    "text",
    "zweck_md",
    "beispiel_md",
    "inhalt_md",
    "begriff",
];
pub const MD_LISTEN: [&str; 5] = [
    "beispiele",
    "aufbau",
    "merkmale",
    "formulierungen",
    "motive",
];

fn mermaid_arten() -> &'static HashSet<&'static str> {
    static ARTEN: OnceLock<HashSet<&'static str>> = OnceLock::new();
    ARTEN.get_or_init(|| {
        [
            "classDiagram",
            "erDiagram",
            "gantt",
            "flowchart",
            "graph",
            "sequenceDiagram",
            "mindmap",
            "stateDiagram",
            "stateDiagram-v2",
            "pie",
            "timeline",
            "journey",
            "xychart-beta",
            "quadrantChart",
            "block-beta",
            "gitGraph",
        ]
        .into_iter()
        .collect()
    })
}

fn luecke_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\[\[([^\[\]]*)\]\]").unwrap())
}

/// Ein Element der obersten Ebene, geklont zum Prüfen.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementKopie {
    Block(Block),
    Aufgabe(Aufgabe),
    Karte(Karte),
    Frage(Frage),
}

impl ElementKopie {
    fn pruefung_mut(&mut self) -> &mut Option<Pruefung> {
        match self {
            Self::Block(b) => b.pruefung_mut(),
            Self::Aufgabe(a) => &mut a.pruefung,
            Self::Karte(k) => &mut k.pruefung,
            Self::Frage(q) => &mut q.pruefung,
        }
    }

    fn gesperrt_mut(&mut self) -> &mut bool {
        match self {
            Self::Block(b) => b.gesperrt_mut(),
            Self::Aufgabe(a) => &mut a.gesperrt,
            Self::Karte(k) => &mut k.gesperrt,
            Self::Frage(q) => &mut q.gesperrt,
        }
    }

    fn set_pruefung(&mut self, p: Pruefung) {
        *self.pruefung_mut() = Some(p);
    }

    fn set_gesperrt(&mut self, gesperrt: bool) {
        *self.gesperrt_mut() = gesperrt;
    }

    /// JSON ohne Prüfstatus und Sperre (für den Vergleich „vom Nutzer geändert“).
    pub fn signatur(&self) -> String {
        let mut el = self.clone();
        *el.pruefung_mut() = None;
        *el.gesperrt_mut() = false;
        serde_json::to_string(&el).unwrap_or_default()
    }

    fn ohne_pruefung_json(&self) -> String {
        let mut el = self.clone();
        *el.pruefung_mut() = None;
        serde_json::to_string(&el).unwrap_or_default()
    }
}

impl Serialize for ElementKopie {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Block(b) => b.serialize(serializer),
            Self::Aufgabe(a) => a.serialize(serializer),
            Self::Karte(k) => k.serialize(serializer),
            Self::Frage(q) => q.serialize(serializer),
        }
    }
}

/// Alle Elemente der obersten Ebene nach ID, in Dokumentreihenfolge.
pub fn elemente(doc: &Dokument) -> Vec<(String, ElementKopie)> {
    let mut out = Vec::new();
    for t in &doc.themen {
        for b in &t.bloecke {
            out.push((b.id().to_string(), ElementKopie::Block(b.clone())));
        }
    }
    for a in &doc.aufgaben {
        out.push((a.id.clone(), ElementKopie::Aufgabe(a.clone())));
    }
    for k in &doc.karten {
        out.push((k.id.clone(), ElementKopie::Karte(k.clone())));
    }
    for q in &doc.quiz {
        out.push((q.id.clone(), ElementKopie::Frage(q.clone())));
    }
    out
}

pub fn alle_positionen(doc: &Dokument) -> Vec<(String, Position)> {
    let mut out = Vec::new();
    for (ti, t) in doc.themen.iter().enumerate() {
        for (bi, b) in t.bloecke.iter().enumerate() {
            out.push((b.id().to_string(), Position::Block(ti, bi)));
        }
    }
    for (i, a) in doc.aufgaben.iter().enumerate() {
        out.push((a.id.clone(), Position::Aufgabe(i)));
    }
    for (i, k) in doc.karten.iter().enumerate() {
        out.push((k.id.clone(), Position::Karte(i)));
    }
    for (i, q) in doc.quiz.iter().enumerate() {
        out.push((q.id.clone(), Position::Frage(i)));
    }
    out
}

fn kopie(doc: &Dokument, pos: Position) -> ElementKopie {
    match pos {
        Position::Block(t, b) => ElementKopie::Block(doc.themen[t].bloecke[b].clone()),
        Position::Aufgabe(i) => ElementKopie::Aufgabe(doc.aufgaben[i].clone()),
        Position::Karte(i) => ElementKopie::Karte(doc.karten[i].clone()),
        Position::Frage(i) => ElementKopie::Frage(doc.quiz[i].clone()),
        Position::Thema(_) => unreachable!("Themen sind keine prüfbaren Elemente"),
    }
}

fn zurueckschreiben(doc: &mut Dokument, pos: Position, el: ElementKopie) {
    match (pos, el) {
        (Position::Block(t, b), ElementKopie::Block(block)) => doc.themen[t].bloecke[b] = block,
        (Position::Aufgabe(i), ElementKopie::Aufgabe(a)) => doc.aufgaben[i] = a,
        (Position::Karte(i), ElementKopie::Karte(k)) => doc.karten[i] = k,
        (Position::Frage(i), ElementKopie::Frage(q)) => doc.quiz[i] = q,
        _ => {}
    }
}

// ---------------------------------------------------------------- TeX

fn tex_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"(?s)\\\((.+?)\\\)|\\\[(.+?)\\\]").unwrap())
}

/// TeX-Stellen aus Markdown: (Text, abgesetzt?).
pub fn tex_aus_md(md: Option<&str>) -> Vec<(String, bool)> {
    let Some(md) = md else {
        return Vec::new();
    };
    tex_re()
        .captures_iter(md)
        .map(|m| match (m.get(1), m.get(2)) {
            (Some(inline), _) => (inline.as_str().to_string(), false),
            (_, Some(display)) => (display.as_str().to_string(), true),
            _ => unreachable!(),
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct TexEintrag {
    pub id: String,
    pub tex: String,
    pub display: bool,
}

/// Prüft TeX mit `node/tex_check.js`. Liefert `{id: [meldung, …]}` für fehlerhafte.
pub fn tex_pruefen(eintraege: &[TexEintrag]) -> anyhow::Result<HashMap<String, Vec<String>>> {
    if eintraege.is_empty() {
        return Ok(HashMap::new());
    }
    let skript = wurzel().join("node").join("tex_check.js");
    let mut kind = std::process::Command::new(node_befehl())
        .arg(&skript)
        .current_dir(wurzel())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("node nicht startbar: {e}"))?;
    {
        use std::io::Write;
        let stdin = kind.stdin.as_mut().expect("stdin");
        stdin.write_all(serde_json::to_string(eintraege)?.as_bytes())?;
    }
    let ausgabe = kind.wait_with_output()?;
    if !ausgabe.status.success() {
        let stderr = String::from_utf8_lossy(&ausgabe.stderr);
        let stderr: String = stderr
            .chars()
            .rev()
            .take(500)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        anyhow::bail!("tex_check.js fehlgeschlagen: {stderr}");
    }
    let fehler: Vec<serde_json::Value> = serde_json::from_slice(&ausgabe.stdout)?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for f in fehler {
        let id = f.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let tex = f.get("tex").and_then(|v| v.as_str()).unwrap_or("");
        let kurz: String = tex.chars().take(80).collect();
        let fehler_text = f.get("fehler").and_then(|v| v.as_str()).unwrap_or("");
        out.entry(id.to_string())
            .or_default()
            .push(format!("TeX-Fehler in {kurz:?}: {fehler_text}"));
    }
    Ok(out)
}

fn md_texte<'a>(b: &'a Block, out: &mut Vec<Option<&'a str>>) {
    match b {
        Block::Text(x) => out.push(Some(&x.md)),
        Block::Definition(x) => {
            out.push(Some(&x.md));
            out.push(Some(&x.begriff));
        }
        Block::Regel(x) => {
            out.push(Some(&x.titel));
            out.push(Some(&x.md));
        }
        Block::Formel(x) => out.push(x.erklaerung_md.as_deref()),
        Block::Graph(x) => {
            out.push(x.titel.as_deref());
            out.push(x.erklaerung_md.as_deref());
        }
        Block::Tabelle(x) => out.push(x.titel.as_deref()),
        Block::Bild(x) => out.push(x.beschriftung.as_deref()),
        Block::Hinweis(x) => out.push(Some(&x.md)),
        Block::Code(x) => out.push(x.erklaerung_md.as_deref()),
        Block::Befehl(x) => out.push(Some(&x.erklaerung_md)),
        Block::Reaktion(x) => out.push(x.titel.as_deref()),
        Block::Sql(x) => {
            out.push(x.titel.as_deref());
            out.push(x.aufgabe_md.as_deref());
            out.push(x.erklaerung_md.as_deref());
        }
        Block::Subnetzrechner(x) => {
            out.push(x.titel.as_deref());
            out.push(x.erklaerung_md.as_deref());
        }
        Block::Lueckentext(x) => {
            out.push(x.titel.as_deref());
            out.push(x.anweisung_md.as_deref());
            out.push(Some(&x.text));
        }
        Block::Textsorte(x) => {
            out.push(x.zweck_md.as_deref());
            out.push(x.beispiel_md.as_deref());
        }
        Block::Werk(x) => {
            out.push(Some(&x.titel));
            out.push(Some(&x.inhalt_md));
        }
        Block::Zeitleiste(x) => out.push(x.titel.as_deref()),
        Block::Klimadiagramm(x) => out.push(x.erklaerung_md.as_deref()),
        Block::Diagramm(x) => {
            out.push(x.titel.as_deref());
            out.push(x.erklaerung_md.as_deref());
        }
        Block::Vokabel(_) | Block::Struktur(_) => {}
    }
}

fn md_listen<'a>(b: &'a Block, out: &mut Vec<&'a str>) {
    let mut liste = |items: &'a [String]| out.extend(items.iter().map(String::as_str));
    match b {
        Block::Regel(x) => liste(&x.beispiele),
        Block::Textsorte(x) => {
            liste(&x.aufbau);
            liste(&x.merkmale);
            liste(&x.formulierungen);
        }
        Block::Werk(x) => liste(&x.motive),
        _ => {}
    }
}

fn texte_push<'a>(texte: &mut Vec<Option<&'a str>>, wert: Option<&'a str>) {
    texte.push(wert);
}

fn fuer_jeden_block<'a>(el: &'a ElementKopie, mut f: impl FnMut(&'a Block)) {
    match el {
        ElementKopie::Block(b) => f(b),
        ElementKopie::Aufgabe(a) => {
            for s in &a.schritte {
                for b in &s.bloecke {
                    f(b);
                }
            }
        }
        ElementKopie::Karte(_) | ElementKopie::Frage(_) => {}
    }
}

fn fuer_jeden_block_mut(el: &mut ElementKopie, mut f: impl FnMut(&mut Block)) {
    match el {
        ElementKopie::Block(b) => f(b),
        ElementKopie::Aufgabe(a) => {
            for s in &mut a.schritte {
                for b in &mut s.bloecke {
                    f(b);
                }
            }
        }
        ElementKopie::Karte(_) | ElementKopie::Frage(_) => {}
    }
}

fn tex_stellen(el: &ElementKopie) -> Vec<(String, bool)> {
    let mut stellen = Vec::new();
    let mut texte: Vec<Option<&str>> = Vec::new();
    match el {
        ElementKopie::Aufgabe(a) => {
            texte_push(&mut texte, Some(&a.titel));
            texte_push(&mut texte, Some(&a.angabe_md));
            texte_push(&mut texte, Some(&a.ergebnis.md));
            for s in &a.schritte {
                texte_push(&mut texte, Some(&s.titel));
            }
        }
        ElementKopie::Karte(k) => {
            texte_push(&mut texte, Some(&k.vorne_md));
            texte_push(&mut texte, Some(&k.hinten_md));
        }
        ElementKopie::Frage(q) => {
            texte_push(&mut texte, Some(&q.frage_md));
            texte_push(&mut texte, Some(&q.erklaerung_md));
            for o in &q.optionen {
                texte_push(&mut texte, Some(o));
            }
        }
        ElementKopie::Block(_) => {}
    }
    fuer_jeden_block(el, |b| {
        md_texte(b, &mut texte);
        let mut listen = Vec::new();
        md_listen(b, &mut listen);
        texte.extend(listen.into_iter().map(Some));
        match b {
            Block::Zeitleiste(z) => {
                for e in &z.eintraege {
                    texte_push(&mut texte, Some(&e.titel));
                    texte_push(&mut texte, Some(&e.md.as_deref().unwrap_or("")));
                }
            }
            Block::Code(c) => {
                for e in &c.erklaerungen {
                    texte_push(&mut texte, Some(&e.md));
                }
            }
            Block::Reaktion(r) => {
                stellen.push((format!("\\ce{{{}}}", r.gleichung), true));
            }
            Block::Struktur(s) => {
                for f in [Some(&s.summenformel), s.halbstruktur.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    stellen.push((format!("\\ce{{{f}}}"), false));
                }
            }
            Block::Tabelle(t) => {
                for k in &t.kopf {
                    texte_push(&mut texte, Some(k));
                }
                for zeile in &t.zeilen {
                    for z in zeile {
                        texte_push(&mut texte, Some(z));
                    }
                }
            }
            Block::Formel(f) => {
                stellen.push((f.tex.clone(), true));
                for v in &f.variablen {
                    stellen.extend(tex_aus_md(Some(&format!(
                        "\\({}\\) {}",
                        v.name, v.bedeutung
                    ))));
                }
            }
            _ => {}
        }
    });
    for t in texte {
        stellen.extend(tex_aus_md(t));
    }
    stellen
}

fn dollar(el: &ElementKopie) -> Vec<String> {
    let mut in_code = false;
    fuer_jeden_block(el, |b| {
        if matches!(b, Block::Code(_) | Block::Befehl(_) | Block::Sql(_)) {
            in_code = true;
        }
    });
    if in_code {
        return Vec::new();
    }
    static FENCED: OnceLock<regex::Regex> = OnceLock::new();
    static INLINE: OnceLock<regex::Regex> = OnceLock::new();
    let fenced = FENCED.get_or_init(|| regex::Regex::new(r"(?s)```.*?```").unwrap());
    let inline = INLINE.get_or_init(|| regex::Regex::new(r"`[^`]*`").unwrap());
    let roh = el.ohne_pruefung_json();
    let roh = fenced.replace_all(&roh, "");
    let roh = inline.replace_all(&roh, "");
    if roh.contains('$') {
        vec!["TeX mit $ geschrieben – bitte \\( … \\) bzw. \\[ … \\] verwenden".to_string()]
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------- Blockprüfungen

fn block_pruefen(b: &mut Block) -> (Vec<String>, bool) {
    match b {
        Block::Reaktion(r) if r.ausgleichen => {
            let (ok, m) = check_reaktion(&r.gleichung);
            (if ok { Vec::new() } else { vec![m] }, ok)
        }
        Block::Struktur(s) => {
            let (ok, m) = check_struktur(&s.smiles, &s.summenformel, s.halbstruktur.as_deref());
            (if ok { Vec::new() } else { vec![m] }, ok)
        }
        Block::Sql(s) => {
            let r = sql::sql_ausfuehren(&s.schema_sql, &s.abfrage);
            let fehler = r.fehler.clone();
            s.ergebnis = Some(SqlErgebnis {
                spalten: r.spalten,
                zeilen: r.zeilen,
                fehler,
            });
            let meldungen = match &s.ergebnis {
                Some(e) if e.fehler.is_some() => {
                    vec![format!("SQL-Block: {}", e.fehler.as_deref().unwrap_or(""))]
                }
                _ => Vec::new(),
            };
            (meldungen, s.ergebnis.as_ref().is_some_and(|e| e.fehler.is_none()))
        }
        Block::Subnetzrechner(s) => match subnetz::parse_interface(&s.start) {
            Ok(_) => (Vec::new(), false),
            Err(_) => (
                vec![format!(
                    "subnetzrechner: start {:?} ist keine Adresse mit Präfix (z. B. 192.168.1.10/24)",
                    s.start
                )],
                false,
            ),
        },
        Block::Lueckentext(l) => {
            let luecken: Vec<&str> = luecke_re()
                .captures_iter(&l.text)
                .map(|m| m.get(1).unwrap().as_str())
                .collect();
            if luecken.is_empty() {
                return (
                    vec!["Lückentext ohne Lücken – jede Lücke als [[Lösung]] schreiben".to_string()],
                    false,
                );
            }
            if luecken
                .iter()
                .any(|x| x.trim().is_empty() || !x.split('|').all(|a| !a.trim().is_empty()))
            {
                return (
                    vec!["Lückentext: leere Lücke oder leere Alternative in [[…]]".to_string()],
                    false,
                );
            }
            (Vec::new(), false)
        }
        Block::Klimadiagramm(k) => {
            let mut f = Vec::new();
            if k.temperatur.len() != 12 || k.niederschlag.len() != 12 {
                f.push(format!(
                    "Klimadiagramm {}: je 12 Monatswerte nötig (Temperatur {}, Niederschlag {})",
                    k.ort,
                    k.temperatur.len(),
                    k.niederschlag.len()
                ));
            }
            if k.temperatur.iter().any(|x| !(-70.0..=50.0).contains(x)) {
                f.push(format!(
                    "Klimadiagramm {}: Temperatur außerhalb −70…50 °C",
                    k.ort
                ));
            }
            if k.niederschlag.iter().any(|x| !(0.0..=3000.0).contains(x)) {
                f.push(format!(
                    "Klimadiagramm {}: Niederschlag außerhalb 0…3000 mm",
                    k.ort
                ));
            }
            (f, false)
        }
        Block::Zeitleiste(z) if z.eintraege.len() < 2 => {
            (vec!["Zeitleiste braucht mindestens 2 Einträge".to_string()], false)
        }
        Block::Textsorte(t) if t.aufbau.is_empty() => {
            (vec![format!("Textsorte {}: aufbau fehlt", t.name)], false)
        }
        Block::Diagramm(d) => {
            let art = d.mermaid.trim().split_whitespace().next().unwrap_or("");
            if !mermaid_arten().contains(art) {
                let mut erlaubt: Vec<&str> = mermaid_arten().iter().copied().collect();
                erlaubt.sort();
                (
                    vec![format!(
                        "Diagramm: unbekannte Mermaid-Diagrammart {art:?} (erlaubt: {})",
                        erlaubt.join(", ")
                    )],
                    false,
                )
            } else {
                (Vec::new(), false)
            }
        }
        _ => (Vec::new(), false),
    }
}

fn frage_pruefen(q: &Frage) -> Vec<String> {
    match q.art {
        FrageArt::Mc => {
            let mut f = Vec::new();
            if q.optionen.len() != 4 {
                f.push(format!(
                    "Quizfrage (mc) braucht genau 4 optionen, hat {}",
                    q.optionen.len()
                ));
            }
            let max = q.optionen.len().max(1) as i64;
            if q.richtig.is_none_or(|r| !(0..max).contains(&r)) {
                f.push(
                    "Quizfrage (mc): richtig muss der Index (0–3) der richtigen Option sein"
                        .to_string(),
                );
            }
            let verschieden: HashSet<&str> = q.optionen.iter().map(|o| o.trim()).collect();
            if verschieden.len() != q.optionen.len() {
                f.push("Quizfrage (mc): optionen sind nicht verschieden".to_string());
            }
            f
        }
        FrageArt::Wahrfalsch => {
            let mut f = Vec::new();
            if q.wahr.is_none() {
                f.push("Quizfrage (wahrfalsch): wahr muss true oder false sein".to_string());
            }
            if !q.optionen.is_empty() {
                f.push("Quizfrage (wahrfalsch): optionen muss leer sein".to_string());
            }
            f
        }
    }
}

fn check_auswerten(c: &Check) -> (Option<bool>, String) {
    match c {
        Check::Gleich(x) => {
            let (ok, m) = mathe::check_gleich(&x.ausdruck, &x.erwartet);
            (Some(ok), m)
        }
        Check::Numerisch(x) => {
            let (ok, m) = mathe::check_numerisch(&x.ausdruck, x.erwartet, x.toleranz);
            (Some(ok), m)
        }
        Check::Loesungen(x) => {
            let (ok, m) = mathe::check_loesungen(&x.gleichungen, &x.variablen, &x.erwartet);
            (Some(ok), m)
        }
        Check::Einheit(x) => einheiten::check_einheit(&x.ausdruck, &x.erwartet, x.toleranz),
        Check::Reaktion(x) => {
            let (ok, m) = check_reaktion(&x.gleichung);
            (Some(ok), m)
        }
        Check::Sql(x) => {
            let (ok, m) = sql::check_sql(&x.schema_sql, &x.abfrage, &x.erwartet, x.reihenfolge);
            (Some(ok), m)
        }
        Check::Subnetz(x) => {
            let (ok, m) = subnetz::check_subnetz(&x.netz, &x.erwartet);
            (Some(ok), m)
        }
    }
}

fn jetzt_iso() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

// ---------------------------------------------------------------- Hauptfunktion

pub fn pruefe(
    doc: &mut Dokument,
    ids: &HashSet<String>,
    fotos: Option<&Path>,
    runde: i64,
) -> anyhow::Result<HashMap<String, Pruefung>> {
    let positionen: Vec<(String, Position)> = alle_positionen(doc)
        .into_iter()
        .filter(|(id, _)| ids.contains(id))
        .collect();

    // TeX gesammelt in einem Node-Aufruf.
    let mut eintraege = Vec::new();
    for (id, pos) in &positionen {
        for (tex, display) in tex_stellen(&kopie(doc, *pos)) {
            eintraege.push(TexEintrag {
                id: id.clone(),
                tex,
                display,
            });
        }
    }
    let tex_fehler = tex_pruefen(&eintraege)?;
    let zeit = jetzt_iso();
    let pruefbar = !crate::faecher::profil(doc.projekt.fach.as_str())
        .checks
        .is_empty();

    let mut ergebnis = HashMap::new();
    for (id, pos) in positionen {
        let mut el = kopie(doc, pos);
        let mut fehler: Vec<String> = tex_fehler.get(&id).cloned().unwrap_or_default();
        fehler.extend(dollar(&el));
        let mut geprueft = false;
        let mut offen: Vec<String> = Vec::new();

        // Graphen: ausdruck_js erzeugen
        {
            let mut graph_fehler = Vec::new();
            fuer_jeden_block_mut(&mut el, |b| match b {
                Block::Formel(f) => {
                    if let Some(g) = &f.graph {
                        let (gf, js) = mathe::graph_pruefen(g);
                        for (funktion, j) in f
                            .graph
                            .as_mut()
                            .unwrap()
                            .funktionen
                            .iter_mut()
                            .zip(js.iter())
                        {
                            funktion.ausdruck_js = j.clone();
                        }
                        graph_fehler.extend(gf);
                        geprueft = true;
                    }
                }
                Block::Graph(g) => {
                    let (gf, js) = mathe::graph_pruefen(&g.graph);
                    for (funktion, j) in g.graph.funktionen.iter_mut().zip(js.iter()) {
                        funktion.ausdruck_js = j.clone();
                    }
                    graph_fehler.extend(gf);
                    geprueft = true;
                }
                _ => {}
            });
            fehler.extend(graph_fehler);
        }

        // Typspezifische Blockprüfungen
        {
            let mut block_fehler = Vec::new();
            let mut block_geprueft = false;
            fuer_jeden_block_mut(&mut el, |b| {
                let (bf, bg) = block_pruefen(b);
                block_fehler.extend(bf);
                block_geprueft |= bg;
                if let Block::Bild(bild) = b {
                    let mut bbox = bild.bbox.clone();
                    bbox.resize(4, 0.0);
                    let (x, y, w, h) = (bbox[0], bbox[1], bbox[2], bbox[3]);
                    if bild.bbox.len() != 4
                        || x < 0.0
                        || y < 0.0
                        || x + w > 1.0001
                        || y + h > 1.0001
                        || w < 0.03
                        || h < 0.03
                    {
                        block_fehler.push(format!(
                            "bbox {:?} ungültig (4 Werte, 0–1, Breite/Höhe ≥ 0.03)",
                            bild.bbox
                        ));
                    }
                    if let Some(fotos) = fotos {
                        if !fotos.join(&bild.foto).exists() {
                            block_fehler.push(format!("Foto {} existiert nicht", bild.foto));
                        }
                    }
                }
            });
            fehler.extend(block_fehler);
            geprueft |= block_geprueft;
        }

        if let ElementKopie::Frage(q) = &el {
            fehler.extend(frage_pruefen(q));
            if let Some(check) = &q.check {
                let (ok, meldung) = check_auswerten(check);
                match ok {
                    None => offen.push(meldung),
                    Some(true) => geprueft = true,
                    Some(false) => fehler.push(format!("Rechenfrage: {meldung}")),
                }
            }
        }

        if let ElementKopie::Aufgabe(a) = &el {
            match &a.ergebnis.check {
                None => {
                    // Nur Rechenaufgaben in Fächern mit Prüfarten brauchen einen Check.
                    if pruefbar && a.rechenaufgabe {
                        offen.push(
                            "kein check angegeben – Ergebnis nicht maschinell geprüft".to_string(),
                        );
                    }
                }
                Some(check) => {
                    let (ok, meldung) = check_auswerten(check);
                    match ok {
                        None => offen.push(meldung),
                        Some(true) => geprueft = true,
                        Some(false) => fehler.push(format!("Ergebnis falsch: {meldung}")),
                    }
                }
            }
        }

        let status = if !fehler.is_empty() {
            PruefungStatus::Fehler
        } else if !offen.is_empty() {
            PruefungStatus::NichtPruefbar
        } else if geprueft {
            PruefungStatus::Ok
        } else {
            PruefungStatus::Ungeprueft
        };
        let mut meldungen = fehler;
        meldungen.extend(offen);
        let p = Pruefung {
            status: status.clone(),
            meldungen,
            runden: runde,
            zeit: zeit.clone(),
        };
        el.set_pruefung(p.clone());
        if status == PruefungStatus::Ok {
            el.set_gesperrt(true);
        }
        zurueckschreiben(doc, pos, el);
        ergebnis.insert(id, p);
    }
    Ok(ergebnis)
}

/// Nur die Elemente prüfen, die es im Dokument gibt (Reihenfolge des Dokuments).
pub fn pruefbare_ids(doc: &Dokument, ids: &HashSet<String>) -> HashSet<String> {
    let vorhanden: HashSet<String> = elemente(doc).into_iter().map(|(id, _)| id).collect();
    ids.intersection(&vorhanden).cloned().collect()
}
