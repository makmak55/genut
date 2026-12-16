//! Dokumente ohne KI in Markdown-Transkripte umwandeln: md, txt, docx, pptx, pdf, html.
//!
//! Bilder aus den Dokumenten werden herausgelöst und im Markdown durch Platzhalter `[[BILD n]]`
//! ersetzt; der Aufrufer speichert sie als Bilddatei und macht daraus eine SKIZZE-Zeile.
//! PDF-Seiten ohne Textebene (Scans) kommen als Bilder zurück und laufen den normalen Foto-Weg.

use crate::config::wurzel;
use image::DynamicImage;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::Path;

pub const DOK_ENDUNGEN: [&str; 8] = [
    ".md",
    ".markdown",
    ".txt",
    ".docx",
    ".pptx",
    ".pdf",
    ".html",
    ".htm",
];
pub const MAX_BILDER: usize = 40;
pub const MIN_BILD_PIXEL: u64 = 140 * 140;
pub const SCAN_MIN_ZEICHEN: usize = 40;

#[derive(Debug)]
pub struct Bild {
    pub bild: DynamicImage,
    pub alt: String,
}

#[derive(Debug, Default)]
pub struct Eingelesen {
    pub md: String,
    pub bilder: Vec<Bild>,
    pub scanseiten: Vec<DynamicImage>,
    pub hinweise: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct EinleseFehler(pub String);

pub const GOOGLE_HINWEIS: &str = "Diese Datei ist eine gespeicherte Google-Docs-Bearbeitungsansicht. Der Text steckt darin nur als Bild, und es sind nur die Seiten dabei, die beim Speichern sichtbar waren – längere Dokumente sind unvollständig. Die enthaltenen Seiten werden wie Fotos abgeschrieben. Besser: in Google Docs „Datei → Herunterladen → Microsoft Word (.docx)“ wählen und die .docx hochladen.";

fn dok_endung(name: &str) -> bool {
    let endung = Path::new(name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    DOK_ENDUNGEN.contains(&endung.as_str())
}

pub fn ist_dokument(name: &str) -> bool {
    dok_endung(name)
}

// ---------------------------------------------------------------- Text

/// UTF-8 (mit/ohne BOM), sonst Windows-1252.
pub fn text_lesen(daten: &[u8]) -> String {
    let ohne_bom = daten.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(daten);
    match std::str::from_utf8(ohne_bom) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(daten).0.into_owned(),
    }
}

fn aufraeumen(md: &str) -> String {
    let mut md = md
        .replace("\r\n", "\n")
        .replace('\u{00a0}', " ")
        .replace('\u{200b}', "");
    let ersetzen =
        |text: &str, re: &regex::Regex, mit: &str| re.replace_all(text, mit).into_owned();
    let re = regex::Regex::new(r"[ \t]+\n").unwrap();
    md = ersetzen(&md, &re, "\n");
    let re = regex::Regex::new(r"\n{3,}").unwrap();
    md = ersetzen(&md, &re, "\n\n");
    // **fett** in Überschriften
    let re = regex::Regex::new(r"(?m)^(#{1,6})\s*\*\*(.+?)\*\*\s*$").unwrap();
    md = ersetzen(&md, &re, "$1 $2");
    // leere Überschriften
    let re = regex::Regex::new(r"(?m)^#{1,6}\s*$\n?").unwrap();
    md = ersetzen(&md, &re, "");
    // Absatz nur aus kurzem Fettdruck (ohne Satzende) = Überschrift ohne Formatvorlage
    let re = regex::Regex::new(r"\n\n\*\*([^*\n]{3,80}?)\*\*:?[ \t]*(\n\n|\n?$)").unwrap();
    let mit_rand = format!("\n\n{md}");
    md = ersetzen(&mit_rand, &re, "\n\n### $1$2");
    md = md[2..].to_string();
    format!("{}\n", md.trim())
}

fn markdown_aufraeumen(daten: &[u8]) -> String {
    let md = text_lesen(daten);
    let mut md = md;
    let re = regex::Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap();
    md = re
        .replace_all(&md, |m: &regex::Captures| {
            if m[1].is_empty() {
                String::new()
            } else {
                format!("*[Bild: {}]*", &m[1])
            }
        })
        .into_owned();
    let re = regex::Regex::new(r"(?s)(^|[^\\])\$\$(.+?)\$\$").unwrap();
    md = re
        .replace_all(&md, |m: &regex::Captures| {
            format!("{}\\[{}\\]", &m[1], m[2].trim())
        })
        .into_owned();
    let re = regex::Regex::new(r"\$([^$\n]+?)\$").unwrap();
    let mut out = String::new();
    let mut last = 0;
    for m in re.captures_iter(&md) {
        let ganz = m.get(0).unwrap();
        let davor = md[..ganz.start()].chars().next_back();
        let danach = md[ganz.end()..].chars().next();
        let frei = |c: Option<char>| !matches!(c, Some(x) if x == '\\' || x == '$' || x == '_' || x.is_alphanumeric());
        if frei(davor) && frei(danach) {
            out.push_str(&md[last..ganz.start()]);
            out.push_str(&format!("\\({}\\)", m[1].trim()));
            last = ganz.end();
        }
    }
    out.push_str(&md[last..]);
    md = out;
    aufraeumen(&md)
}

// ---------------------------------------------------------------- Bilder sammeln

pub struct Sammler {
    pub bilder: Vec<Bild>,
    gesehen: HashSet<u64>,
}

impl Default for Sammler {
    fn default() -> Self {
        Self {
            bilder: Vec::new(),
            gesehen: HashSet::new(),
        }
    }
}

impl Sammler {
    pub fn neu() -> Self {
        Self::default()
    }

    pub fn add(&mut self, daten: &[u8], alt: &str) -> String {
        if self.bilder.len() >= MAX_BILDER {
            return String::new();
        }
        let Ok(im) = image::load_from_memory(daten) else {
            return String::new();
        };
        if u64::from(im.width()) * u64::from(im.height()) < MIN_BILD_PIXEL {
            return String::new();
        }
        let roh = im.to_rgba8().into_raw();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        roh[..roh.len().min(200_000)].hash(&mut hasher);
        let h = hasher.finish();
        if !self.gesehen.insert(h) {
            return String::new();
        }
        let alt: String = alt.split_whitespace().collect::<Vec<_>>().join(" ");
        let alt: String = alt.chars().take(200).collect();
        self.bilder.push(Bild { bild: im, alt });
        format!("\n\n[[BILD {}]]\n\n", self.bilder.len())
    }
}

// ---------------------------------------------------------------- HTML

fn html_entity_decode(text: &str) -> String {
    let re = regex::Regex::new(r"&(#x?[0-9a-fA-F]+|[a-zA-Z]+);").unwrap();
    re.replace_all(text, |m: &regex::Captures| {
        let name = &m[1];
        if let Some(rest) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            return u32::from_str_radix(rest, 16)
                .ok()
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_else(|| m[0].to_string());
        }
        if let Some(rest) = name.strip_prefix('#') {
            return rest
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_else(|| m[0].to_string());
        }
        match name {
            "amp" => "&".into(),
            "lt" => "<".into(),
            "gt" => ">".into(),
            "quot" => "\"".into(),
            "apos" => "'".into(),
            "nbsp" => " ".into(),
            "ndash" => "–".into(),
            "mdash" => "—".into(),
            "hellip" => "…".into(),
            "auml" => "ä".into(),
            "ouml" => "ö".into(),
            "uuml" => "ü".into(),
            "szlig" => "ß".into(),
            "Auml" => "Ä".into(),
            "Ouml" => "Ö".into(),
            "Uuml" => "Ü".into(),
            _ => m[0].to_string(),
        }
    })
    .into_owned()
}

/// Sehr einfacher HTML→Markdown-Umweg: entfernt Gerüst-Tags, behält Überschriften,
/// Absätze, Listen und Tabellen.
pub fn html_zu_md(
    html: &str,
    sammler: &mut Sammler,
    extra_bilder: &[(String, Vec<u8>, String)],
) -> String {
    let mut titel = String::new();
    if let Some(m) = regex::Regex::new(r"(?is)<title[^>]*>(.*?)</title>")
        .unwrap()
        .captures(html)
    {
        titel = html_entity_decode(&m[1].split_whitespace().collect::<Vec<_>>().join(" "));
    }
    let mut html = html.to_string();
    // MathML/MathJax-Reste als TeX-Ersatz: Annotation mit TeX
    let re = regex::Regex::new(
        r#"(?is)<annotation[^>]*encoding="[^"]*tex[^"]*"[^>]*>(.*?)</annotation>"#,
    )
    .unwrap();
    html = re.replace_all(&html, "\\[$1\\]").into_owned();
    for tag in [
        "script", "style", "noscript", "nav", "footer", "aside", "form", "button", "iframe",
        "template", "select", "input", "svg", "canvas", "video", "audio", "object", "embed",
        "link", "meta", "head",
    ] {
        let re = regex::Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap();
        html = re.replace_all(&html, "").into_owned();
        let re = regex::Regex::new(&format!(r"(?is)<{tag}\b[^>]*/?>")).unwrap();
        html = re.replace_all(&html, "").into_owned();
    }
    let re = regex::Regex::new(r#"(?is)aria-hidden="true"[^>]*>.*?</\w+>"#).unwrap();
    html = re.replace_all(&html, "").into_owned();

    // Bilder einsammeln
    let img_re = regex::Regex::new(r#"(?is)<img\b([^>]*)>"#).unwrap();
    let attr = |attrs: &str, name: &str| -> Option<String> {
        regex::Regex::new(&format!(r#"{name}\s*=\s*("([^"]*)"|'([^']*)'|([^\s>]+))"#))
            .unwrap()
            .captures(attrs)
            .map(|m| {
                m.get(2)
                    .or_else(|| m.get(3))
                    .or_else(|| m.get(4))
                    .map(|x| x.as_str().to_string())
                    .unwrap_or_default()
            })
    };
    let mut html = img_re
        .replace_all(&html, |m: &regex::Captures| {
            let attrs = &m[1];
            let src = attr(attrs, "src").unwrap_or_default();
            let alt = attr(attrs, "alt")
                .or_else(|| attr(attrs, "title"))
                .unwrap_or_default();
            if src.starts_with("data:image") {
                if let Some((_, b64)) = src.split_once(',') {
                    if let Ok(daten) = base64_lesen(b64) {
                        return sammler.add(&daten, &alt);
                    }
                }
                String::new()
            } else if let Some((_, daten, alt2)) = extra_bilder.iter().find(|(s, _, _)| s == &src) {
                sammler.add(daten, if alt.is_empty() { alt2 } else { &alt })
            } else if !alt.trim().is_empty() {
                format!(" *[Bild: {}]* ", alt.trim())
            } else {
                String::new()
            }
        })
        .into_owned();

    // Tabellen grob als Markdown
    html = tabelle_zu_md(&html);

    // Überschriften
    for stufe in 1..=6 {
        let re = regex::Regex::new(&format!(r"(?is)<h{stufe}\b[^>]*>(.*?)</h{stufe}\s*>")).unwrap();
        let marke = "#".repeat(stufe);
        html = re
            .replace_all(&html, format!("\n\n{marke} $1\n\n").as_str())
            .into_owned();
    }
    // Absätze, Zeilenumbrüche, Listen
    let re = regex::Regex::new(r"(?is)<li\b[^>]*>(.*?)</li\s*>").unwrap();
    html = re.replace_all(&html, "\n- $1").into_owned();
    let re = regex::Regex::new(
        r"(?is)<(p|div|section|article|main|header|blockquote|pre|tr|ul|ol|dl|dt|dd)\b[^>]*>",
    )
    .unwrap();
    html = re.replace_all(&html, "\n\n").into_owned();
    let re = regex::Regex::new(
        r"(?is)</(p|div|section|article|main|header|blockquote|pre|tr|ul|ol|dl|dt|dd)\s*>",
    )
    .unwrap();
    html = re.replace_all(&html, "\n\n").into_owned();
    let re = regex::Regex::new(r"(?is)<br\s*/?>").unwrap();
    html = re.replace_all(&html, "\n").into_owned();
    let re = regex::Regex::new(r"(?is)<(strong|b)\b[^>]*>(.*?)</(strong|b)\s*>").unwrap();
    html = re.replace_all(&html, "**$2**").into_owned();
    let re = regex::Regex::new(r"(?is)<(em|i)\b[^>]*>(.*?)</(em|i)\s*>").unwrap();
    html = re.replace_all(&html, "*$2*").into_owned();
    let re = regex::Regex::new(r"(?is)<code\b[^>]*>(.*?)</code\s*>").unwrap();
    html = re.replace_all(&html, "`$1`").into_owned();
    // Restliche Tags weg
    let re = regex::Regex::new(r"(?is)<[^>]+>").unwrap();
    html = re.replace_all(&html, "").into_owned();
    let md = aufraeumen(&html_entity_decode(&html));
    if !titel.is_empty() && !regex::Regex::new(r"(?m)^# ").unwrap().is_match(&md) {
        let re = regex::Regex::new(r"\s*[-–|]\s*Google (Docs|Präsentationen|Slides)$").unwrap();
        let titel = re.replace(&titel, "");
        return format!("# {titel}\n\n{md}");
    }
    md
}

fn tabelle_zu_md(html: &str) -> String {
    let tabelle = regex::Regex::new(r"(?is)<table\b[^>]*>(.*?)</table\s*>").unwrap();
    let zeile = regex::Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr\s*>").unwrap();
    let zelle = regex::Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]\s*>").unwrap();
    let tags = regex::Regex::new(r"(?is)<[^>]+>").unwrap();
    tabelle
        .replace_all(html, |m: &regex::Captures| {
            let mut zeilen: Vec<Vec<String>> = Vec::new();
            for z in zeile.captures_iter(&m[1]) {
                let zellen: Vec<String> = zelle
                    .captures_iter(&z[1])
                    .map(|c| {
                        html_entity_decode(tags.replace_all(&c[1], "").trim())
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect();
                if !zellen.is_empty() {
                    zeilen.push(zellen);
                }
            }
            if zeilen.is_empty() {
                return String::new();
            }
            let spalten = zeilen.iter().map(Vec::len).max().unwrap_or(0);
            if spalten <= 1 || zeilen.len() <= 1 {
                // Layout-Tabelle: als Absätze
                let text: Vec<String> = zeilen
                    .iter()
                    .flatten()
                    .filter(|z| !z.is_empty())
                    .map(|z| format!("{z}\n\n"))
                    .collect();
                return text.concat();
            }
            let mut out = String::from("\n\n");
            out.push_str(&format!("| {} |\n", zeilen[0].join(" | ")));
            out.push_str(&format!("|{}|\n", "---|".repeat(zeilen[0].len())));
            for z in &zeilen[1..] {
                out.push_str(&format!("| {} |\n", z.join(" | ")));
            }
            out.push('\n');
            out
        })
        .into_owned()
}

fn base64_lesen(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|e| e.to_string())
}

fn google_editor_seiten(html: &str) -> Option<Vec<DynamicImage>> {
    if !html.contains("kix-")
        || (!html.contains("docs.google.com") && !html.contains("Google Docs"))
    {
        return None;
    }
    let re = regex::Regex::new(r"data:image/(?:png|jpeg|webp);base64,([A-Za-z0-9+/=]+)").unwrap();
    let mut seiten = Vec::new();
    for m in re.captures_iter(html) {
        let Ok(daten) = base64_lesen(&m[1]) else {
            continue;
        };
        let Ok(im) = image::load_from_memory(&daten) else {
            continue;
        };
        let (b, h) = (im.width(), im.height());
        if b >= 700 && (1.25..=1.6).contains(&(h as f64 / b as f64)) {
            seiten.push(im);
        }
    }
    Some(seiten)
}

// ---------------------------------------------------------------- DOCX / PPTX

fn zip_text(daten: &[u8], name: &str) -> Result<String, String> {
    let leser = std::io::Cursor::new(daten);
    let mut archiv = zip::ZipArchive::new(leser).map_err(|e| format!("ZIP nicht lesbar ({e})"))?;
    let mut datei = archiv
        .by_name(name)
        .map_err(|e| format!("{name} fehlt ({e})"))?;
    let mut text = String::new();
    datei
        .read_to_string(&mut text)
        .map_err(|e| format!("{name} nicht lesbar ({e})"))?;
    Ok(text)
}

fn zip_bilder(daten: &[u8], praefix: &str, sammler: &mut Sammler) {
    let leser = std::io::Cursor::new(daten);
    let Ok(mut archiv) = zip::ZipArchive::new(leser) else {
        return;
    };
    let namen: Vec<String> = (0..archiv.len())
        .filter_map(|i| {
            archiv
                .by_index(i)
                .ok()
                .and_then(|f| f.name().ok().map(|n| n.to_string()))
        })
        .filter(|n| n.starts_with(praefix))
        .collect();
    for name in namen {
        let Ok(mut datei) = archiv.by_name(&name) else {
            continue;
        };
        let mut roh = Vec::new();
        if datei.read_to_end(&mut roh).is_ok() {
            let alt = Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            sammler.add(&roh, "");
            let _ = alt;
        }
    }
}

/// XML-Text eines Word-Dokuments: Überschriften, Absätze, Tabellen.
fn docx_text(xml: &str) -> String {
    use quick_xml::events::Event;
    use quick_xml::Reader;
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut absatz = String::new();
    let mut stil = String::new();
    let mut in_t = false;
    let mut tabelle_tiefe = 0usize;
    let mut zelle_offen = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name();
                match name.as_ref() {
                    "w:t" => in_t = true,
                    "w:pStyle" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "w:val" {
                                stil = attr.value.to_string();
                            }
                        }
                    }
                    "w:tbl" => {
                        tabelle_tiefe += 1;
                        out.push('\n');
                    }
                    "w:tr" if tabelle_tiefe > 0 => out.push('\n'),
                    "w:tc" if tabelle_tiefe > 0 => {
                        zelle_offen = true;
                        if !out.ends_with('\n') {
                            out.push(' ');
                        }
                        out.push('|');
                        out.push(' ');
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) if e.name().as_ref() == "w:pStyle" => {
                for attr in e.attributes().flatten() {
                    if attr.key.as_ref() == "w:val" {
                        stil = attr.value.to_string();
                    }
                }
            }
            Ok(Event::Text(t)) if in_t => {
                absatz.push_str(&t.into_inner());
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                "w:t" => in_t = false,
                "w:p" => {
                    let text = absatz.split_whitespace().collect::<Vec<_>>().join(" ");
                    absatz.clear();
                    if tabelle_tiefe > 0 {
                        if zelle_offen {
                            out.push_str(&text);
                            out.push(' ');
                        }
                    } else if !text.is_empty() {
                        let stufe = stil
                            .chars()
                            .filter(|c| c.is_ascii_digit())
                            .next()
                            .and_then(|c| c.to_digit(10))
                            .unwrap_or(0);
                        if stil.to_lowercase().contains("heading") || stil.starts_with("Title") {
                            out.push_str(&format!(
                                "\n\n{} {text}\n\n",
                                "#".repeat((stufe.max(1) as usize).min(6))
                            ));
                        } else {
                            out.push_str(&text);
                            out.push_str("\n\n");
                        }
                    }
                    stil.clear();
                }
                "w:tc" if tabelle_tiefe > 0 => {
                    zelle_offen = false;
                }
                "w:tr" if tabelle_tiefe > 0 => out.push_str("|\n"),
                "w:tbl" => {
                    tabelle_tiefe = tabelle_tiefe.saturating_sub(1);
                    out.push('\n');
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// XML-Text einer PowerPoint-Folie (Titel + Aufzählung).
fn pptx_folie(xml: &str) -> String {
    use quick_xml::events::Event;
    use quick_xml::Reader;
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut absatz = String::new();
    let mut in_t = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.name().as_ref() == "a:t" {
                    in_t = true;
                }
            }
            Ok(Event::Text(t)) if in_t => absatz.push_str(&t.into_inner()),
            Ok(Event::End(e)) => match e.name().as_ref() {
                "a:t" => in_t = false,
                "a:p" => {
                    let text = absatz.split_whitespace().collect::<Vec<_>>().join(" ");
                    absatz.clear();
                    if !text.is_empty() {
                        out.push_str(&format!("- {text}\n"));
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- PDF

fn pdf_text_und_scans(
    daten: &[u8],
    sammler: &mut Sammler,
) -> Result<(String, Vec<DynamicImage>), EinleseFehler> {
    let temp = tempfile::Builder::new()
        .suffix(".pdf")
        .tempfile()
        .map_err(|e| EinleseFehler(format!("PDF nicht lesbar ({e})")))?;
    std::fs::write(temp.path(), daten)
        .map_err(|e| EinleseFehler(format!("PDF nicht lesbar ({e})")))?;
    let ausgabe = std::process::Command::new("pdftotext")
        .arg("-enc")
        .arg("UTF-8")
        .arg("-")
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut kind| {
            use std::io::Write;
            kind.stdin.as_mut().unwrap().write_all(daten)?;
            kind.wait_with_output()
        })
        .map_err(|e| EinleseFehler(format!("PDF nicht lesbar ({e})")))?;
    if !ausgabe.status.success() {
        return Err(EinleseFehler(format!(
            "PDF nicht lesbar ({})",
            String::from_utf8_lossy(&ausgabe.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&ausgabe.stdout).into_owned();
    let mut teile = Vec::new();
    let mut scans = Vec::new();
    for (i, seite) in text.split('\u{000c}').enumerate() {
        if i > 0 && seite.trim().is_empty() {
            continue;
        }
        if seite.trim().chars().count() < SCAN_MIN_ZEICHEN {
            if let Some(bild) = pdf_seite_rendern(&temp, i + 1) {
                scans.push(bild);
            }
            continue;
        }
        let re = regex::Regex::new(r"(\w)-\r?\n(\w)").unwrap();
        let seite = re
            .replace_all(seite, "$1$2")
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        teile.push(format!("## Seite {}\n\n{}", i + 1, seite.trim()));
    }
    let _ = sammler;
    Ok((aufraeumen(&teile.join("\n\n")), scans))
}

fn pdf_seite_rendern(pdf: &tempfile::NamedTempFile, seite: usize) -> Option<DynamicImage> {
    let praefix = tempfile::Builder::new()
        .prefix("genut-seite-")
        .tempfile()
        .ok()?
        .path()
        .to_path_buf();
    let status = std::process::Command::new("pdftoppm")
        .arg("-f")
        .arg(seite.to_string())
        .arg("-l")
        .arg(seite.to_string())
        .arg("-jpeg")
        .arg("-r")
        .arg("150")
        .arg("-singlefile")
        .arg(pdf.path())
        .arg(&praefix)
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let pfad = praefix.with_extension("jpg");
    let bild = image::open(&pfad).ok();
    let _ = std::fs::remove_file(&pfad);
    bild
}

// ---------------------------------------------------------------- Einlesen

pub fn einlesen(name: &str, daten: &[u8]) -> Result<Eingelesen, EinleseFehler> {
    let endung = Path::new(name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    if !DOK_ENDUNGEN.contains(&endung.as_str()) {
        return Err(EinleseFehler(format!(
            "Dateityp {} wird nicht unterstützt",
            if endung.is_empty() { "?" } else { &endung }
        )));
    }
    let mut sammler = Sammler::neu();
    let mut scans: Vec<DynamicImage> = Vec::new();
    let md = match endung.as_str() {
        ".md" | ".markdown" => markdown_aufraeumen(daten),
        ".txt" => aufraeumen(&text_lesen(daten)),
        ".docx" => {
            let xml = zip_text(daten, "word/document.xml")
                .map_err(|e| EinleseFehler(format!("Word-Datei nicht lesbar ({e})")))?;
            let mut md = aufraeumen(&docx_text(&xml));
            let vorher = sammler.bilder.len();
            zip_bilder(daten, "word/media/", &mut sammler);
            for i in vorher + 1..=sammler.bilder.len() {
                md.push_str(&format!("\n\n[[BILD {i}]]\n\n"));
            }
            if xml.contains("m:oMath") {
                md.push_str("\n\n> [?] Diese Datei enthält Word-Formeln (Formel-Editor). Sie konnten nicht übernommen werden – bitte im Transkript als \\( … \\) ergänzen.\n");
            }
            md
        }
        ".pptx" => {
            let leser = std::io::Cursor::new(daten);
            let mut archiv = zip::ZipArchive::new(leser)
                .map_err(|e| EinleseFehler(format!("PowerPoint-Datei nicht lesbar ({e})")))?;
            let mut folien: Vec<String> = (0..archiv.len())
                .filter_map(|i| {
                    archiv
                        .by_index(i)
                        .ok()
                        .and_then(|f| f.name().ok().map(|n| n.to_string()))
                })
                .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
                .collect();
            folien.sort_by_key(|n| {
                n.chars()
                    .filter(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u32>()
                    .unwrap_or(0)
            });
            let mut teile = Vec::new();
            for (i, folie) in folien.iter().enumerate() {
                let xml = zip_text(daten, folie)
                    .map_err(|e| EinleseFehler(format!("PowerPoint-Datei nicht lesbar ({e})")))?;
                let inhalt = pptx_folie(&xml);
                let titel = inhalt
                    .lines()
                    .next()
                    .map(|z| z.trim_start_matches("- ").to_string())
                    .unwrap_or_default();
                teile.push(format!(
                    "## Folie {}{}",
                    i + 1,
                    if titel.is_empty() {
                        String::new()
                    } else {
                        format!(": {titel}")
                    }
                ));
                teile.push(inhalt);
            }
            let vorher = sammler.bilder.len();
            zip_bilder(daten, "ppt/media/", &mut sammler);
            for i in vorher + 1..=sammler.bilder.len() {
                teile.push(format!("[[BILD {i}]]"));
            }
            aufraeumen(&teile.join("\n\n"))
        }
        ".pdf" => {
            let (md, seiten) = pdf_text_und_scans(daten, &mut sammler)?;
            scans = seiten;
            md
        }
        _ => {
            let html = text_lesen(daten);
            if let Some(seiten) = google_editor_seiten(&html) {
                if seiten.is_empty() {
                    let kurz = GOOGLE_HINWEIS
                        .split(" Die enthaltenen")
                        .next()
                        .unwrap_or("");
                    return Err(EinleseFehler(format!("{kurz} Es wurden keine Seiten gefunden. Bitte in Google Docs „Datei → Herunterladen → Microsoft Word (.docx)“ wählen.")));
                }
                return Ok(Eingelesen {
                    md: String::new(),
                    bilder: Vec::new(),
                    scanseiten: seiten,
                    hinweise: vec![GOOGLE_HINWEIS.to_string()],
                });
            }
            html_zu_md(&html, &mut sammler, &[])
        }
    };
    if md.trim().is_empty() && scans.is_empty() {
        return Err(EinleseFehler(format!("In {name} wurde kein Text gefunden")));
    }
    let hinweise = if scans.is_empty() {
        Vec::new()
    } else {
        vec![
            "Gescannte PDF-Seiten ohne Text werden wie Fotos von der KI abgeschrieben.".to_string(),
        ]
    };
    let _ = wurzel();
    Ok(Eingelesen {
        md: if md.trim().is_empty() {
            String::new()
        } else {
            md
        },
        bilder: sammler.bilder,
        scanseiten: scans,
        hinweise,
    })
}

// ---------------------------------------------------------------- Themenauswahl

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ueberschrift {
    pub zeile: usize,
    pub ebene: usize,
    pub text: String,
    pub zeichen: usize,
}

use serde::Serialize;

/// Alle Überschriften (außerhalb von Codeblöcken) mit Ebene und Textlänge des Abschnitts.
pub fn ueberschriften(md: &str) -> Vec<Ueberschrift> {
    let re = regex::Regex::new(r"^(#{1,6})\s+(.+?)\s*#*\s*$").unwrap();
    let zeilen: Vec<&str> = md.split('\n').collect();
    let mut out = Vec::new();
    let mut im_code = false;
    for (i, z) in zeilen.iter().enumerate() {
        if z.trim().starts_with("```") {
            im_code = !im_code;
            continue;
        }
        if im_code {
            continue;
        }
        if let Some(m) = re.captures(z) {
            out.push(Ueberschrift {
                zeile: i,
                ebene: m[1].len(),
                text: m[2].trim().to_string(),
                zeichen: 0,
            });
        }
    }
    for k in 0..out.len() {
        let ende = out[k + 1..]
            .iter()
            .find(|x| x.ebene <= out[k].ebene)
            .map(|x| x.zeile)
            .unwrap_or(zeilen.len());
        out[k].zeichen = zeilen[out[k].zeile + 1..ende]
            .iter()
            .map(|z| z.chars().count())
            .sum();
    }
    out
}

/// Entfernt Abschnitte, deren Überschrift abgewählt wurde – samt Unterabschnitten.
pub fn abschnitte_filtern(md: &str, ausgeschlossen: &[String]) -> String {
    if ausgeschlossen.is_empty() {
        return md.to_string();
    }
    let weg: HashSet<&str> = ausgeschlossen.iter().map(String::as_str).collect();
    let zeilen: Vec<&str> = md.split('\n').collect();
    let us = ueberschriften(md);
    let mut behalten = vec![true; zeilen.len()];
    for (k, u) in us.iter().enumerate() {
        if weg.contains(u.text.as_str()) {
            let ende = us[k + 1..]
                .iter()
                .find(|x| x.ebene <= u.ebene)
                .map(|x| x.zeile)
                .unwrap_or(zeilen.len());
            for b in behalten.iter_mut().take(ende).skip(u.zeile) {
                *b = false;
            }
        }
    }
    zeilen
        .iter()
        .zip(behalten.iter())
        .filter(|(_, b)| **b)
        .map(|(z, _)| *z)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_formate() {
        let md = einlesen("notiz.md", b"# Titel\n\nText $$x^2$$ und $y$").unwrap();
        assert!(md.md.contains("# Titel"));
        assert!(md.md.contains("\\[x^2\\]"));
        assert!(md.md.contains("\\(y\\)"));
        let txt = einlesen("notiz.txt", "Grüße\r\n\r\n\r\nWelt".as_bytes()).unwrap();
        assert_eq!(txt.md, "Grüße\n\nWelt\n");
        assert!(einlesen("notiz.xyz", b"x").is_err());
        assert!(einlesen("leer.txt", b"   ").is_err());
    }

    #[test]
    fn html_zu_markdown() {
        let html = r#"<html><head><title>Meine Seite – Google Docs</title></head><body>
            <nav>Weg</nav><h1>Kapitel</h1><p>Hallo <b>Welt</b> &amp; mehr</p>
            <ul><li>eins</li><li>zwei</li></ul>
            <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>
            <script>alert(1)</script></body></html>"#;
        let mut sammler = Sammler::neu();
        let md = html_zu_md(html, &mut sammler, &[]);
        assert!(md.contains("# Kapitel"));
        assert!(md.contains("**Welt** & mehr"));
        assert!(md.contains("- eins"));
        assert!(md.contains("| A | B |"));
        assert!(!md.contains("alert"));
        assert!(!md.contains("Weg"));
    }

    #[test]
    fn docx_und_pptx() {
        // minimale docx/pptx-ZIPs im Test erzeugen
        let mut docx = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut docx));
            let opts = zip::write::SimpleFileOptions::default();
            use std::io::Write;
            zip.start_file("word/document.xml", opts).unwrap();
            zip.write_all(br#"<w:document><w:body>
                <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Kapitel</w:t></w:r></w:p>
                <w:p><w:r><w:t>Hallo Welt</w:t></w:r></w:p>
                <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#).unwrap();
            zip.finish().unwrap();
        }
        let e = einlesen("test.docx", &docx).unwrap();
        assert!(e.md.contains("# Kapitel"));
        assert!(e.md.contains("Hallo Welt"));
        assert!(e.md.contains("| A"));
    }

    #[test]
    fn ueberschriften_und_filter() {
        let md = "# A\ntext a\n## A1\ntext a1\n# B\ntext b\n";
        let us = ueberschriften(md);
        assert_eq!(us.len(), 3);
        assert_eq!(us[0].ebene, 1);
        assert_eq!(us[1].zeichen, "text a1".chars().count());
        let gefiltert = abschnitte_filtern(md, &["A".to_string()]);
        assert!(!gefiltert.contains("text a"));
        assert!(!gefiltert.contains("text a1"));
        assert!(gefiltert.contains("text b"));
        assert_eq!(abschnitte_filtern(md, &[]), md);
    }

    #[test]
    fn codebloecke_zaehlen_nicht_als_ueberschrift() {
        let md = "# Echt\n```\n# kein Titel\n```\n";
        let us = ueberschriften(md);
        assert_eq!(us.len(), 1);
        assert_eq!(us[0].text, "Echt");
    }
}
