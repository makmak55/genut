//! Formelauswahl eines Projekts (`formelsammlung.json`) und Formelliste aus `inhalt.json`.

use crate::config::node_befehl;
use crate::faecher;
use crate::projekt::{atomar_schreiben, Projekt};
use crate::prozess::ausfuehren;
use crate::schema::{Block, Dokument, Variable};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuswahlEintrag {
    pub block_id: String,
    #[serde(default = "wahr")]
    pub variablen: bool,
    #[serde(default)]
    pub erklaerung: bool,
}

fn wahr() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LetzteErzeugung {
    pub zeit: String,
    pub formeln: i64,
    pub seiten: i64,
    #[serde(default)]
    pub warnungen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormelAuswahl {
    #[serde(default = "eins")]
    pub schema_version: i64,
    #[serde(default)]
    pub eintraege: Vec<AuswahlEintrag>,
    #[serde(default)]
    pub letzte_erzeugung: Option<LetzteErzeugung>,
}

fn eins() -> i64 {
    1
}

impl Default for FormelAuswahl {
    fn default() -> Self {
        Self {
            schema_version: 1,
            eintraege: Vec::new(),
            letzte_erzeugung: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FormelFehler {
    /// Kennung gehört zu keinem Formel-Block des Projekts.
    #[error("{0}")]
    UnbekannteFormel(String),
    /// Die Auswahl ist leer.
    #[error("Keine Formel gewählt")]
    KeineFormelGewaehlt,
    /// Für dieses Projekt läuft schon eine Erstellung.
    #[error("Die Formelsammlung wird für dieses Projekt gerade erstellt")]
    ErstellungLaeuft,
    /// Node oder der PDF-Bau ist gescheitert.
    #[error("{0}")]
    PdfFehler(String),
    #[error(transparent)]
    Projekt(#[from] crate::projekt::ProjektFehler),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Ergebnis<T> = Result<T, FormelFehler>;

fn pfad(projekt: &Projekt) -> PathBuf {
    projekt.ordner().join("formelsammlung.json")
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormelInfo {
    pub id: String,
    pub thema_id: String,
    pub thema: String,
    pub titel: String,
    pub tex: String,
    pub variablen: Vec<Variable>,
    pub erklaerung_md: Option<String>,
    pub spick: bool,
    pub pruefung: &'static str,
}

/// Alle Formel-Blöcke in Projektreihenfolge (Themen, dann Blöcke).
pub fn formeln(doc: &Dokument) -> Vec<FormelInfo> {
    let mut out = Vec::new();
    for t in &doc.themen {
        for b in &t.bloecke {
            let Block::Formel(f) = b else { continue };
            out.push(FormelInfo {
                id: f.id.clone(),
                thema_id: t.id.clone(),
                thema: t.titel.clone(),
                titel: f.titel.clone().unwrap_or_default(),
                tex: f.tex.clone(),
                variablen: f.variablen.clone(),
                erklaerung_md: f.erklaerung_md.clone(),
                spick: f.spick,
                pruefung: f
                    .pruefung
                    .as_ref()
                    .map(|p| p.status.as_str())
                    .unwrap_or("ungeprueft"),
            });
        }
    }
    out
}

fn standard(doc: &Dokument) -> Vec<AuswahlEintrag> {
    formeln(doc)
        .into_iter()
        .filter(|f| f.spick)
        .map(|f| AuswahlEintrag {
            block_id: f.id,
            variablen: true,
            erklaerung: false,
        })
        .collect()
}

fn auswahl_lesen(projekt: &Projekt) -> Option<FormelAuswahl> {
    let text = std::fs::read_to_string(pfad(projekt)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Gespeicherte Auswahl; fehlende oder kaputte Datei → Standardauswahl (Spickzettel-Formeln).
pub fn auswahl_laden(projekt: &Projekt) -> Ergebnis<FormelAuswahl> {
    match auswahl_lesen(projekt) {
        Some(a) => Ok(a),
        None => Ok(FormelAuswahl {
            eintraege: standard(&projekt.inhalt()?),
            ..Default::default()
        }),
    }
}

/// Prüft die Kennungen, fasst doppelte zusammen (der letzte gewinnt) und schreibt atomar.
pub fn auswahl_speichern(
    projekt: &Projekt,
    eintraege: &[AuswahlEintrag],
) -> Ergebnis<FormelAuswahl> {
    let gueltig: std::collections::HashSet<String> = formeln(&projekt.inhalt()?)
        .into_iter()
        .map(|f| f.id)
        .collect();
    let mut neu: Vec<AuswahlEintrag> = Vec::new();
    for e in eintraege {
        if !gueltig.contains(&e.block_id) {
            return Err(FormelFehler::UnbekannteFormel(e.block_id.clone()));
        }
        if let Some(alt) = neu.iter_mut().find(|x| x.block_id == e.block_id) {
            *alt = e.clone();
        } else {
            neu.push(e.clone());
        }
    }
    let alt = auswahl_lesen(projekt);
    let a = FormelAuswahl {
        eintraege: neu,
        letzte_erzeugung: alt.and_then(|a| a.letzte_erzeugung),
        ..Default::default()
    };
    atomar_schreiben(&pfad(projekt), &serde_json::to_string_pretty(&a)?)?;
    Ok(a)
}

/// Gewählte Formeln samt Eintrag in Projektreihenfolge; gelöschte Blöcke entfallen, neue sind ungewählt.
pub fn aufloesen(projekt: &Projekt) -> Ergebnis<Vec<(FormelInfo, AuswahlEintrag)>> {
    let auswahl: HashMap<String, AuswahlEintrag> = auswahl_laden(projekt)?
        .eintraege
        .into_iter()
        .map(|e| (e.block_id.clone(), e))
        .collect();
    Ok(formeln(&projekt.inhalt()?)
        .into_iter()
        .filter_map(|f| {
            let e = auswahl.get(&f.id)?.clone();
            Some((f, e))
        })
        .collect())
}

pub fn pdf_pfad(projekt: &Projekt) -> PathBuf {
    projekt.ordner().join("out").join("formelsammlung.pdf")
}

/// Für die API: Info über die letzte Erzeugung oder None, wenn nie erzeugt oder PDF fehlt.
pub fn pdf_info(projekt: &Projekt) -> Ergebnis<Option<Value>> {
    let le = auswahl_laden(projekt)?.letzte_erzeugung;
    let Some(le) = le else {
        return Ok(None);
    };
    if !pdf_pfad(projekt).exists() {
        return Ok(None);
    }
    Ok(Some(json!({
        "vorhanden": true, "zeit": le.zeit, "formeln": le.formeln, "seiten": le.seiten,
        "warnungen": le.warnungen,
    })))
}

// ---------------------------------------------------------------- Erklärtext zerlegen

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stueck {
    pub t: String,
    pub s: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub punkt: Option<bool>,
}

fn stueck(t: &str, s: impl Into<String>) -> Stueck {
    Stueck {
        t: t.to_string(),
        s: s.into(),
        punkt: None,
    }
}

fn zusammenfassen(stuecke: Vec<Stueck>) -> Vec<Stueck> {
    let mut out: Vec<Stueck> = Vec::new();
    for st in stuecke {
        if st.s.is_empty() && st.t != "formel" {
            continue;
        }
        if let Some(letzt) = out.last_mut() {
            if letzt.t == st.t && ["text", "fett", "kursiv", "code"].contains(&st.t.as_str()) {
                letzt.s.push_str(&st.s);
                continue;
            }
        }
        out.push(st);
    }
    out
}

fn stelle_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\u{e000}(\d+)\u{e001}").unwrap())
}

fn tex_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    // abgesetzt: \[…\] und $$…$$; im Text: \(…\) und $…$ (nicht an Leerraum grenzend)
    RE.get_or_init(|| {
        regex::Regex::new(r"(?s)\\\[(.+?)\\\]|\$\$(.+?)\$\$|\\\((.+?)\\\)|\$([^$\n]*?\S)\$")
            .unwrap()
    })
}

/// Markdown des Erklärtexts → Absätze aus Textstücken.
pub fn erklaerung_stuecke(md_text: Option<&str>) -> Vec<Vec<Stueck>> {
    let Some(md_text) = md_text else {
        return Vec::new();
    };
    if md_text.trim().is_empty() {
        return Vec::new();
    }
    let mut stellen: Vec<(&str, String)> = Vec::new();
    let mut geschuetzt = String::new();
    let mut last = 0;
    for m in tex_re().captures_iter(md_text) {
        let ganz = m.get(0).unwrap();
        // Die letzte Alternative darf nicht mit Leerraum beginnen (Python: \$(?=\S)).
        if m.get(4).is_some() && m[4].starts_with(char::is_whitespace) {
            continue;
        }
        geschuetzt.push_str(&md_text[last..ganz.start()]);
        let (t, s) = if let Some(x) = m.get(1) {
            ("formel_block", x.as_str().trim())
        } else if let Some(x) = m.get(2) {
            ("formel_block", x.as_str().trim())
        } else if let Some(x) = m.get(3) {
            ("formel", x.as_str().trim())
        } else {
            ("formel", m.get(4).unwrap().as_str().trim())
        };
        stellen.push((t, s.to_string()));
        geschuetzt.push_str(&format!("\u{e000}{}\u{e001}", stellen.len() - 1));
        last = ganz.end();
    }
    geschuetzt.push_str(&md_text[last..]);

    let zurueck = |text: &str| -> String {
        stelle_re()
            .replace_all(text, |m: &regex::Captures| {
                let (t, s) = &stellen[m[1].parse::<usize>().unwrap()];
                match *t {
                    "formel" => format!("\\({s}\\)"),
                    _ => format!("\\[{s}\\]"),
                }
            })
            .into_owned()
    };

    let teile = |text: &str, art: &str| -> Vec<Stueck> {
        let mut out = Vec::new();
        let mut pos = 0;
        for m in stelle_re().captures_iter(text) {
            let ganz = m.get(0).unwrap();
            out.push(stueck(art, &text[pos..ganz.start()]));
            let (t, s) = &stellen[m[1].parse::<usize>().unwrap()];
            out.push(stueck(t, s.clone()));
            pos = ganz.end();
        }
        out.push(stueck(art, &text[pos..]));
        out
    };

    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    let mut absaetze: Vec<Vec<Stueck>> = Vec::new();
    let mut punkt_offen = false;
    let mut zeile: Option<Vec<Vec<Stueck>>> = None;
    let mut aktuell: Vec<Stueck> = Vec::new();
    let mut fett = 0i32;
    let mut kursiv = 0i32;
    let mut code_puffer: Option<String> = None;

    let neu = |stuecke: Vec<Stueck>, punkt_offen: &mut bool, absaetze: &mut Vec<Vec<Stueck>>| {
        if stuecke.is_empty() {
            return;
        }
        let mut stuecke = stuecke;
        if *punkt_offen {
            stuecke[0].punkt = Some(true);
            *punkt_offen = false;
        }
        absaetze.push(stuecke);
    };

    for event in Parser::new_ext(&geschuetzt, opts) {
        match event {
            Event::Start(Tag::Item) => punkt_offen = true,
            Event::Start(Tag::TableRow) => zeile = Some(Vec::new()),
            Event::End(TagEnd::TableRow) => {
                let mut stuecke: Vec<Stueck> = Vec::new();
                if let Some(zellen) = zeile.take() {
                    for (i, zelle) in zellen.into_iter().enumerate() {
                        if i > 0 {
                            stuecke.push(stueck("text", " | "));
                        }
                        stuecke.extend(zelle);
                    }
                }
                neu(zusammenfassen(stuecke), &mut punkt_offen, &mut absaetze);
            }
            Event::Start(Tag::TableCell) => aktuell.clear(),
            Event::End(TagEnd::TableCell) => {
                if let Some(z) = &mut zeile {
                    z.push(zusammenfassen(std::mem::take(&mut aktuell)));
                }
            }
            Event::Start(Tag::Strong) => fett += 1,
            Event::End(TagEnd::Strong) => fett -= 1,
            Event::Start(Tag::Emphasis) => kursiv += 1,
            Event::End(TagEnd::Emphasis) => kursiv -= 1,
            Event::Start(Tag::CodeBlock(_)) => code_puffer = Some(String::new()),
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code_puffer.take() {
                    let code = code.trim_matches('\n');
                    neu(
                        zusammenfassen(teile(code, "text")),
                        &mut punkt_offen,
                        &mut absaetze,
                    );
                }
            }
            Event::Text(text) => {
                if let Some(code) = &mut code_puffer {
                    code.push_str(&text);
                } else {
                    let art = if fett > 0 {
                        "fett"
                    } else if kursiv > 0 {
                        "kursiv"
                    } else {
                        "text"
                    };
                    aktuell.extend(teile(&text, art));
                }
            }
            Event::Code(code) => aktuell.push(stueck("code", zurueck(&code))),
            Event::Html(html) => {
                let art = if fett > 0 {
                    "fett"
                } else if kursiv > 0 {
                    "kursiv"
                } else {
                    "text"
                };
                aktuell.extend(teile(&html, art));
            }
            Event::SoftBreak | Event::HardBreak => aktuell.push(stueck("text", " ")),
            Event::End(TagEnd::Paragraph) | Event::End(TagEnd::Item) => {
                if zeile.is_none() {
                    neu(
                        zusammenfassen(std::mem::take(&mut aktuell)),
                        &mut punkt_offen,
                        &mut absaetze,
                    );
                }
            }
            _ => {}
        }
    }
    absaetze
}

fn warnung(x: &Value) -> String {
    if !x.is_object() {
        return x.to_string();
    }
    let meldung = x.get("meldung").and_then(Value::as_str).unwrap_or("");
    let titel = x.get("titel").and_then(Value::as_str).unwrap_or("").trim();
    if titel.is_empty() || meldung.contains(titel) {
        meldung.to_string()
    } else {
        format!("„{titel}“: {meldung}")
    }
}

fn kennzeichen(pruefung: &str) -> &'static str {
    match pruefung {
        "fehler" => "nicht bestätigt",
        "nicht_pruefbar" => "ungeprüft",
        _ => "",
    }
}

fn eingabe(projekt: &Projekt, gewaehlt: &[(FormelInfo, AuswahlEintrag)]) -> Ergebnis<Value> {
    let mut themen: Vec<Value> = Vec::new();
    for (f, e) in gewaehlt {
        let index = themen
            .iter()
            .position(|t| t.get("titel").and_then(Value::as_str) == Some(f.thema.as_str()));
        let index = match index {
            Some(i) => i,
            None => {
                themen.push(json!({"titel": f.thema, "formeln": []}));
                themen.len() - 1
            }
        };
        let formel = json!({
            "id": f.id,
            "titel": f.titel,
            "tex": f.tex,
            "kennzeichen": kennzeichen(f.pruefung),
            "variablen": if e.variablen {
                f.variablen.iter().map(|v| json!({"tex": v.name, "text": v.bedeutung})).collect::<Vec<_>>()
            } else {
                Vec::new()
            },
            "erklaerung": if e.erklaerung { erklaerung_stuecke(f.erklaerung_md.as_deref()) } else { Vec::new() },
        });
        if let Some(liste) = themen[index]
            .get_mut("formeln")
            .and_then(Value::as_array_mut)
        {
            liste.push(formel);
        }
    }
    let meta = projekt.meta()?;
    Ok(json!({
        "projekt": meta.name,
        "fach": faecher::fach(meta.fach.as_str()).name,
        "datum": chrono::Local::now().format("%d.%m.%Y").to_string(),
        "themen": themen,
    }))
}

fn sperren() -> &'static Mutex<HashMap<String, Arc<Mutex<()>>>> {
    static SPERREN: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    SPERREN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sperre(projekt: &Projekt) -> Arc<Mutex<()>> {
    let mut s = sperren().lock().unwrap_or_else(|e| e.into_inner());
    s.entry(projekt.ordner().to_string_lossy().into_owned())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

pub const ZEITLIMIT: u64 = 120;

/// Baut `out/formelsammlung.pdf`; liefert `{ok, formeln, seiten, warnungen, zeit}`.
pub fn erzeugen(projekt: &Projekt, eintraege: Option<&[AuswahlEintrag]>) -> Ergebnis<Value> {
    let sperre = sperre(projekt);
    let Ok(_wache) = sperre.try_lock() else {
        return Err(FormelFehler::ErstellungLaeuft);
    };
    if let Some(eintraege) = eintraege {
        auswahl_speichern(projekt, eintraege)?;
    }
    let gewaehlt = aufloesen(projekt)?;
    if gewaehlt.is_empty() {
        return Err(FormelFehler::KeineFormelGewaehlt);
    }
    let ziel = pdf_pfad(projekt);
    if let Some(eltern) = ziel.parent() {
        std::fs::create_dir_all(eltern)?;
    }
    let tmp = tempfile::Builder::new()
        .prefix("formelsammlung-")
        .tempdir()?;
    let ein = tmp.path().join("eingabe.json");
    let aus = tmp.path().join("formelsammlung.pdf");
    std::fs::write(&ein, serde_json::to_string(&eingabe(projekt, &gewaehlt)?)?)?;
    let mut cmd = std::process::Command::new(node_befehl());
    cmd.arg(
        crate::config::wurzel()
            .join("node")
            .join("formelsammlung.js"),
    )
    .arg(&ein)
    .arg(&aus)
    .current_dir(crate::config::wurzel());
    let ausgabe =
        ausfuehren(&mut cmd, None, Duration::from_secs(ZEITLIMIT)).map_err(|e| match e.kind() {
            std::io::ErrorKind::TimedOut => {
                FormelFehler::PdfFehler(format!("Zeitüberschreitung nach {ZEITLIMIT} s"))
            }
            _ => FormelFehler::PdfFehler(format!("Node nicht startbar: {e}")),
        })?;
    if !ausgabe.status.success() {
        let text = if ausgabe.stderr.is_empty() {
            ausgabe.stdout_text()
        } else {
            ausgabe.stderr_text()
        };
        let text: String = text
            .trim()
            .chars()
            .rev()
            .take(1500)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(FormelFehler::PdfFehler(text));
    }
    let erg: Value = serde_json::from_str(&ausgabe.stdout_text()).map_err(|_| {
        FormelFehler::PdfFehler("Ungültige Antwort von node/formelsammlung.js".into())
    })?;
    if !erg.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let meldung = erg
            .get("meldung")
            .and_then(Value::as_str)
            .unwrap_or("PDF-Bau fehlgeschlagen");
        return Err(FormelFehler::PdfFehler(meldung.to_string()));
    }
    if !aus.exists() {
        return Err(FormelFehler::PdfFehler(
            "Node hat keine PDF-Datei geschrieben".into(),
        ));
    }
    if erg.get("formeln").and_then(Value::as_i64).unwrap_or(0) == 0 {
        let gruende: Vec<&str> = erg
            .get("fehler")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|f| f.get("meldung").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        return Err(FormelFehler::PdfFehler(format!(
            "Keine der gewählten Formeln ließ sich setzen{}",
            if gruende.is_empty() {
                ".".to_string()
            } else {
                format!(": {}", gruende.join("; "))
            }
        )));
    }
    // gleiches Dateisystem wie das Ziel, damit das Umbenennen atomar ist
    let zwischen = ziel.with_file_name(format!(
        "{}.tmp",
        ziel.file_name().unwrap_or_default().to_string_lossy()
    ));
    let kopie = std::fs::copy(&aus, &zwischen);
    if let Err(e) = kopie {
        let _ = std::fs::remove_file(&zwischen);
        return Err(FormelFehler::Io(e));
    }
    if let Err(e) = std::fs::rename(&zwischen, &ziel) {
        let _ = std::fs::remove_file(&zwischen);
        return Err(FormelFehler::Io(e));
    }
    let warnungen: Vec<String> = erg
        .get("fehler")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(warnung).collect())
        .unwrap_or_default();
    let zeit = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let le = LetzteErzeugung {
        zeit: zeit.clone(),
        formeln: erg
            .get("formeln")
            .and_then(Value::as_i64)
            .unwrap_or(gewaehlt.len() as i64),
        seiten: erg.get("seiten").and_then(Value::as_i64).unwrap_or(0),
        warnungen: warnungen.clone(),
    };
    let mut a = auswahl_laden(projekt)?;
    a.letzte_erzeugung = Some(le.clone());
    atomar_schreiben(&pfad(projekt), &serde_json::to_string_pretty(&a)?)?;
    Ok(
        json!({"ok": true, "formeln": le.formeln, "seiten": le.seiten,
              "warnungen": warnungen, "zeit": zeit}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Dokument {
        serde_json::from_str(include_str!("../tests/fixtures/integral/inhalt.json")).unwrap()
    }

    #[test]
    fn formeln_in_projektreihenfolge() {
        let f = formeln(&doc());
        assert!(!f.is_empty());
        assert!(f.iter().all(|x| !x.id.is_empty()));
        assert!(f.iter().any(|x| x.spick));
    }

    #[test]
    fn erklaerung_wird_zerlegt() {
        let absaetze = erklaerung_stuecke(Some(
            "Das ist **fett** und *kursiv* mit \\(x^2\\).\n\n- Punkt eins\n- Punkt zwei\n\n```\ncode\n```",
        ));
        assert_eq!(absaetze.len(), 4);
        assert!(absaetze[0].iter().any(|s| s.t == "fett" && s.s == "fett"));
        assert!(absaetze[0].iter().any(|s| s.t == "formel" && s.s == "x^2"));
        assert_eq!(absaetze[1][0].punkt, Some(true));
        assert_eq!(absaetze[2][0].punkt, Some(true));
        assert_eq!(absaetze[3][0].s, "code");
        assert!(erklaerung_stuecke(None).is_empty());
        assert!(erklaerung_stuecke(Some("  ")).is_empty());
    }

    #[test]
    fn auswahl_regeln() {
        let _sperre = crate::test_env::PROJEKTE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ordner = tempfile::tempdir().unwrap();
        let alt = std::env::var_os("GENUT_PROJEKTE");
        std::env::set_var("GENUT_PROJEKTE", ordner.path().join("projekte"));
        let p = Projekt::anlegen("Formeln").unwrap();
        p.inhalt_speichern(&doc()).unwrap();
        let a = auswahl_laden(&p).unwrap();
        assert!(a.eintraege.iter().all(|e| e.variablen));
        let alle = formeln(&doc());
        let erster = alle[0].id.clone();
        let gespeichert = auswahl_speichern(
            &p,
            &[
                AuswahlEintrag {
                    block_id: erster.clone(),
                    variablen: false,
                    erklaerung: true,
                },
                AuswahlEintrag {
                    block_id: erster.clone(),
                    variablen: true,
                    erklaerung: false,
                },
            ],
        )
        .unwrap();
        assert_eq!(gespeichert.eintraege.len(), 1);
        assert!(gespeichert.eintraege[0].variablen);
        assert!(matches!(
            auswahl_speichern(
                &p,
                &[AuswahlEintrag {
                    block_id: "gibt-es-nicht".into(),
                    variablen: true,
                    erklaerung: false
                }]
            ),
            Err(FormelFehler::UnbekannteFormel(_))
        ));
        assert!(pdf_info(&p).unwrap().is_none());
        match alt {
            Some(wert) => std::env::set_var("GENUT_PROJEKTE", wert),
            None => std::env::remove_var("GENUT_PROJEKTE"),
        }
    }
}
