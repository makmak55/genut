//! `inhalt.json` → eine eigenständige Offline-HTML-Datei. Keine KI.

pub mod bloecke;
pub mod klima;
pub mod seite;

use crate::schema::{Block, Dokument, Flaeche, Parameter, SqlErgebnis, SqlWert};
use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

pub const GROESSE_WARNUNG: u64 = 3 * 1024 * 1024;

// ---------------------------------------------------------------- HTML-Hilfen

pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn esc_attr(text: &str) -> String {
    esc(text).replace('"', "&quot;").replace('\'', "&#x27;")
}

fn tex_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"(?s)\\\(.+?\\\)|\\\[.+?\\\]").unwrap())
}

fn platzhalter_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"GENUTTEX(\d+)XETTUNEG").unwrap())
}

fn md_roh(text: &str, inline: bool) -> String {
    use pulldown_cmark::{html, Options, Parser};
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    let parser = Parser::new_ext(text, opts);
    let mut out = String::new();
    html::push_html(&mut out, parser);
    if inline {
        let getrimmt = out.trim_end_matches('\n');
        if getrimmt.starts_with("<p>")
            && getrimmt.ends_with("</p>")
            && getrimmt.matches("<p>").count() == 1
        {
            return getrimmt[3..getrimmt.len() - 4].to_string();
        }
        return getrimmt.to_string();
    }
    out
}

/// Markdown → HTML; TeX-Stellen werden vorher geschützt, damit Markdown sie nicht zerlegt.
pub fn md(text: Option<&str>) -> String {
    let Some(text) = text else {
        return String::new();
    };
    if text.is_empty() {
        return String::new();
    }
    let mut stellen: Vec<String> = Vec::new();
    let roh = tex_re().replace_all(text, |caps: &regex::Captures| {
        stellen.push(caps[0].to_string());
        format!("GENUTTEX{}XETTUNEG", stellen.len() - 1)
    });
    let out = md_roh(&roh, false);
    platzhalter_re()
        .replace_all(&out, |caps: &regex::Captures| {
            let i: usize = caps[1].parse().unwrap_or(0);
            esc(stellen.get(i).map(String::as_str).unwrap_or(""))
        })
        .into_owned()
}

/// Markdown ohne Absatz, für Titel und kurze Texte.
pub fn mdi(text: Option<&str>) -> String {
    let Some(text) = text else {
        return String::new();
    };
    let mut stellen: Vec<String> = Vec::new();
    let roh = tex_re().replace_all(text, |caps: &regex::Captures| {
        stellen.push(caps[0].to_string());
        format!("GENUTTEX{}XETTUNEG", stellen.len() - 1)
    });
    let out = md_roh(&roh, true);
    platzhalter_re()
        .replace_all(&out, |caps: &regex::Captures| {
            let i: usize = caps[1].parse().unwrap_or(0);
            esc(stellen.get(i).map(String::as_str).unwrap_or(""))
        })
        .into_owned()
}

/// TeX unverändert, nur HTML-escaped (ohne Anführungszeichen).
pub fn tex(text: Option<&str>) -> String {
    esc(text.unwrap_or(""))
}

fn luecke_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\[\[([^\[\]]*)\]\]").unwrap())
}

fn luecke_platzhalter_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"GENUTLUECKE(\d+)X").unwrap())
}

/// Lückentext: `[[Lösung|Alternative]]` → Eingabefeld; die Lösungen stehen im data-Attribut.
pub fn luecken(text: Option<&str>) -> String {
    let Some(text) = text else {
        return String::new();
    };
    if text.is_empty() {
        return String::new();
    }
    let mut loes: Vec<Vec<String>> = Vec::new();
    let roh = luecke_re().replace_all(text, |caps: &regex::Captures| {
        loes.push(caps[1].split('|').map(|x| x.trim().to_string()).collect());
        format!("GENUTLUECKE{}X", loes.len() - 1)
    });
    let out = md(Some(&roh));
    luecke_platzhalter_re()
        .replace_all(&out, |caps: &regex::Captures| {
            let i: usize = caps[1].parse().unwrap_or(0);
            let breite = 4.max(
                loes[i]
                    .iter()
                    .map(|x| x.chars().count())
                    .max()
                    .unwrap_or(0)
                    + 1,
            );
            let json = serde_json::to_string(&loes[i]).unwrap_or_default();
            format!(
                "{}",
                format!(
                    r#"<input class="lk" type="text" size="{breite}" autocomplete="off" autocapitalize="off" spellcheck="false" aria-label="Lücke {}" data-loesung="{}">"#,
                    i + 1,
                    esc_attr(&json)
                )
            )
        })
        .into_owned()
}

/// HTML-Tags entfernen und Leerraum vereinfachen (Jinja `striptags`).
pub fn striptags(text: &str) -> String {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"<[^>]*>").unwrap());
    re.replace_all(text, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------- Graphen

#[derive(Debug, Clone, Serialize)]
pub struct GraphFunktion {
    pub js: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphDaten {
    pub x: [f64; 2],
    pub y: [Option<f64>; 2],
    pub f: Vec<GraphFunktion>,
    pub p: Vec<Parameter>,
    pub fl: Option<Flaeche>,
}

/// Alle Graphen nach Block-ID; nur mit erzeugtem JS (`ausdruck_js`).
pub fn graphen(doc: &Dokument) -> HashMap<String, GraphDaten> {
    let mut out = HashMap::new();
    for b in doc.alle_bloecke() {
        let (id, graph) = match b {
            Block::Formel(f) => (&f.id, f.graph.as_ref()),
            Block::Graph(g) => (&g.id, Some(&g.graph)),
            _ => continue,
        };
        let Some(g) = graph else {
            continue;
        };
        if g.funktionen.is_empty() || g.funktionen.iter().any(|f| f.ausdruck_js.is_none()) {
            continue;
        }
        out.insert(
            id.clone(),
            GraphDaten {
                x: [g.x_min, g.x_max],
                y: [g.y_min, g.y_max],
                f: g.funktionen
                    .iter()
                    .map(|f| GraphFunktion {
                        js: f.ausdruck_js.clone().unwrap_or_default(),
                        label: f.label.clone(),
                    })
                    .collect(),
                p: g.parameter.clone(),
                fl: g.flaeche.clone(),
            },
        );
    }
    out
}

// ---------------------------------------------------------------- Bilder

/// Ausschnitt eines Fotos als WebP-Daten-URI (für bild-Blöcke).
pub fn ausschnitt_base64(foto: &Path, bbox: &[f64], max_breite: u32) -> String {
    use image::GenericImageView;
    let Ok(img) = image::open(foto) else {
        return String::new();
    };
    let (w, h) = img.dimensions();
    let mut box_ = [0.0f64; 4];
    for (ziel, wert) in box_.iter_mut().zip(bbox.iter()) {
        *ziel = *wert;
    }
    let x = (box_[0] * w as f64).max(0.0) as u32;
    let y = (box_[1] * h as f64).max(0.0) as u32;
    let breite = ((box_[2] * w as f64) as u32)
        .min(w.saturating_sub(x))
        .max(1);
    let hoehe = ((box_[3] * h as f64) as u32)
        .min(h.saturating_sub(y))
        .max(1);
    let teil = img.crop_imm(x, y, breite, hoehe);
    let teil = if teil.width() > max_breite {
        let neue_hoehe =
            ((teil.height() as f64) * max_breite as f64 / teil.width() as f64).round() as u32;
        teil.resize(
            max_breite,
            neue_hoehe.max(1),
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        teil
    };
    let rgba = teil.to_rgba8();
    let (breite, hoehe) = rgba.dimensions();
    let mut puffer = Vec::new();
    {
        let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut puffer);
        if encoder
            .encode(
                rgba.as_raw(),
                breite,
                hoehe,
                image::ExtendedColorType::Rgba8,
            )
            .is_err()
        {
            return String::new();
        }
    }
    format!(
        "data:image/webp;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(puffer)
    )
}

// ---------------------------------------------------------------- Diagramme

pub fn diagramm_hash(mermaid: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(mermaid.trim().as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..16]
        .to_string()
}

#[derive(Debug, Clone, Default)]
pub struct Diagramm {
    pub hash: String,
    pub hell: Option<String>,
    pub dunkel: Option<String>,
    pub fehler: Option<String>,
}

pub fn diagramm(diagramme: Option<&Path>, mermaid: &str) -> Diagramm {
    let hash = diagramm_hash(mermaid);
    let mut out = Diagramm {
        hash: hash.clone(),
        ..Default::default()
    };
    if let Some(ordner) = diagramme {
        for art in ["hell", "dunkel"] {
            let pfad = ordner.join(format!("{hash}-{art}.svg"));
            if let Ok(svg) = std::fs::read_to_string(&pfad) {
                let svg = svg_mindestbreite(&svg);
                if art == "hell" {
                    out.hell = Some(svg);
                } else {
                    out.dunkel = Some(svg);
                }
            }
        }
        if let Ok(fehler) = std::fs::read_to_string(ordner.join(format!("{hash}.fehler"))) {
            out.fehler = Some(fehler);
        }
    }
    out
}

/// Breite Diagramme nicht unter 65 % ihrer natürlichen Breite stauchen – lieber im Container scrollen.
fn svg_mindestbreite(svg: &str) -> String {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| regex::Regex::new(r#"viewBox="[-\d.]+ [-\d.]+ ([\d.]+) [\d.]+""#).unwrap());
    let kopf: String = svg.chars().take(2000).collect();
    let Some(m) = re.captures(&kopf) else {
        return svg.to_string();
    };
    let breite: f64 = m[1].parse().unwrap_or(0.0);
    let minw = (breite * 0.65).round() as i64;
    let ende = svg.find('>').unwrap_or(0);
    if svg[..ende].contains("style=\"") {
        svg.replacen("style=\"", &format!("style=\"min-width:{minw}px;"), 1)
    } else {
        svg.replacen("<svg", &format!("<svg style=\"min-width:{minw}px\""), 1)
    }
}

// ---------------------------------------------------------------- SQL-Tabelle

fn sql_wert_text(v: &SqlWert) -> String {
    match v {
        SqlWert::Nichts => "NULL".to_string(),
        SqlWert::Ganz(n) => n.to_string(),
        SqlWert::Komma(f) => {
            if f.fract() == 0.0 {
                format!("{f:.1}")
            } else {
                f.to_string()
            }
        }
        SqlWert::Text(t) => t.clone(),
    }
}

pub fn sql_tabelle(e: Option<&SqlErgebnis>) -> String {
    let Some(e) = e else {
        return String::new();
    };
    if let Some(fehler) = &e.fehler {
        return format!(r#"<div class="sql-err">{}</div>"#, esc(fehler));
    }
    if e.spalten.is_empty() {
        return r#"<p class="sql-status">Anweisung ausgeführt (kein Ergebnis).</p>"#.to_string();
    }
    let kopf: String = e
        .spalten
        .iter()
        .map(|s| format!("<th>{}</th>", esc(s)))
        .collect();
    let zeilen: String = e
        .zeilen
        .iter()
        .map(|z| {
            let zellen: String = z
                .iter()
                .map(|v| format!("<td>{}</td>", esc(&sql_wert_text(v))))
                .collect();
            format!("<tr>{zellen}</tr>")
        })
        .collect();
    format!(
        r#"<div class="tbl-wrap" tabindex="0"><table><thead><tr>{kopf}</tr></thead><tbody>{zeilen}</tbody></table></div>"#
    )
}

// ---------------------------------------------------------------- Eingebettete Dateien

pub const SEITE_CSS: &str = include_str!("../../assets/seite.css");
pub const SEITE_JS: &str = include_str!("../../assets/seite.js");
const FONT_WOFF2: &[u8] =
    include_bytes!("../../assets/fonts/source-serif-4-latin-600-normal.woff2");

pub fn font_css() -> String {
    format!(
        "@font-face{{font-family:'Source Serif 4';font-style:normal;font-weight:600;font-display:swap;\
         src:url(data:font/woff2;base64,{}) format('woff2')}}",
        base64::engine::general_purpose::STANDARD.encode(FONT_WOFF2)
    )
}

/// sql.js (SQLite als WebAssembly) für das SQL-Übungsfeld; nur wenn die Seite SQL-Blöcke hat.
pub fn sqljs() -> String {
    let d = crate::config::wurzel()
        .join("node_modules")
        .join("sql.js")
        .join("dist");
    let (js, wasm) = (d.join("sql-wasm.js"), d.join("sql-wasm.wasm"));
    let (Ok(js_text), Ok(wasm_bytes)) = (std::fs::read_to_string(&js), std::fs::read(&wasm)) else {
        return String::new();
    };
    format!(
        "{}\nwindow.GENUT_SQL_WASM='{}';",
        js_text.replace("</script", "<\\/script"),
        base64::engine::general_purpose::STANDARD.encode(wasm_bytes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_mit_tex() {
        assert_eq!(md(Some("**fett**")), "<p><strong>fett</strong></p>\n");
        assert_eq!(md(Some(r"\(\frac{a}{b}\)")), "<p>\\(\\frac{a}{b}\\)</p>\n");
        assert_eq!(md(None), "");
        assert_eq!(md(Some("")), "");
    }

    #[test]
    fn inline_markdown() {
        assert_eq!(
            mdi(Some("**fett** und `code`")),
            "<strong>fett</strong> und <code>code</code>"
        );
        assert_eq!(mdi(Some("ä & ö")), "ä &amp; ö");
        assert_eq!(mdi(None), "");
    }

    #[test]
    fn escapen() {
        assert_eq!(esc("<script>&"), "&lt;script&gt;&amp;");
        assert_eq!(
            esc_attr(r#"<a href="x">'#"#),
            "&lt;a href=&quot;x&quot;&gt;&#x27;#"
        );
        assert_eq!(tex(Some(r"\frac <a>")), "\\frac &lt;a&gt;");
    }

    #[test]
    fn lueckentext() {
        let html = luecken(Some("Die [[Hauptstadt|Metropole]] von [[Österreich]]."));
        assert!(html.contains("data-loesung"));
        assert!(html.contains("&quot;Hauptstadt&quot;"));
        assert!(html.contains("Lücke 1"));
        assert!(html.contains("Lücke 2"));
        assert_eq!(luecken(None), "");
    }

    #[test]
    fn striptags_wie_jinja() {
        assert_eq!(striptags("<b>Hallo</b>  <i>Welt</i>"), "Hallo Welt");
        assert_eq!(striptags("ohne"), "ohne");
    }

    #[test]
    fn hash_ist_stabil_und_16_zeichen() {
        let a = diagramm_hash(" flow chart TD\n A-->B ");
        assert_eq!(a, diagramm_hash("flow chart TD\n A-->B"));
        assert_eq!(a.len(), 16);
        assert_ne!(a, diagramm_hash("anderes"));
    }

    #[test]
    fn sql_tabelle_html() {
        let e: SqlErgebnis =
            serde_json::from_str(r#"{"spalten":["a","b"],"zeilen":[[1,"x"],[null,2.5]]}"#).unwrap();
        let html = sql_tabelle(Some(&e));
        assert!(html.contains("<th>a</th>"));
        assert!(html.contains("<td>NULL</td>"));
        assert!(html.contains("<td>2.5</td>"));
        let fehler: SqlErgebnis = serde_json::from_str(r#"{"fehler":"kaputt <x>"}"#).unwrap();
        assert!(sql_tabelle(Some(&fehler)).contains("kaputt &lt;x&gt;"));
        assert_eq!(sql_tabelle(None), "");
    }
}
