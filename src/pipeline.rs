//! Pipeline: Fotos → Transkript → Patch → Prüfen/Korrigieren → Rendern.

use crate::config::wurzel;
use crate::einlesen::{abschnitte_filtern, einlesen, ist_dokument, Eingelesen, EinleseFehler};
use crate::faecher;
use crate::ki_schema::{ki_schema, KiTyp};
use crate::modelle::{waehlen, Modell, ModellFehler};
use crate::patch::{patch_anwenden, patch_fehler, position, Ersetzung, Position};
use crate::projekt::{Projekt, ProjektFehler};
use crate::pruefer::pruefe;
use crate::render::seite::rendern;
use crate::schema::{
    Aufgabe, Dokument, Einstellungen, FotoArt, FotoEintrag, FotoStatus, Frage, Karte,
    KartenEinstellung, Korrektur, NeuAufgabe, NeuBlock, NeuFrage, NeuKarte, Patch, Pruefung,
    PruefungStatus,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

pub const MAX_SEITE: u32 = 2000;
pub const BILD_ENDUNGEN: [&str; 6] = [".jpg", ".jpeg", ".png", ".webp", ".heic", ".heif"];

#[derive(Debug, thiserror::Error)]
pub enum PipelineFehler {
    /// Ein laufender Auftrag wurde abgebrochen (kein Fehler im eigentlichen Sinn).
    #[error("Auftrag abgebrochen")]
    Abbruch,
    #[error("{0}")]
    Wert(String),
    #[error(transparent)]
    Modell(#[from] ModellFehler),
    #[error(transparent)]
    Projekt(#[from] ProjektFehler),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Intern(#[from] anyhow::Error),
}

pub type Ergebnis<T> = Result<T, PipelineFehler>;

pub type LogFn = Arc<dyn Fn(Value) + Send + Sync>;
pub type AbbruchFn = Arc<dyn Fn() -> bool + Send + Sync>;

// ---------------------------------------------------------------- Prompts

fn eingebauter_prompt(name: &str) -> Option<&'static str> {
    Some(match name {
        "anreichern" => include_str!("../prompts/anreichern.md"),
        "block_neu" => include_str!("../prompts/block_neu.md"),
        "korrigieren" => include_str!("../prompts/korrigieren.md"),
        "transkribieren" => include_str!("../prompts/transkribieren.md"),
        _ => return None,
    })
}

fn eingebaute_profilregeln(profil: &str) -> Option<&'static str> {
    Some(match profil {
        "datenbanken" => include_str!("../prompts/profile/datenbanken.md"),
        "mathe_nw" => include_str!("../prompts/profile/mathe_nw.md"),
        "netzwerk" => include_str!("../prompts/profile/netzwerk.md"),
        "programmieren" => include_str!("../prompts/profile/programmieren.md"),
        "sprachen" => include_str!("../prompts/profile/sprachen.md"),
        "wissen" => include_str!("../prompts/profile/wissen.md"),
        _ => return None,
    })
}

fn eingebautes_beispiel(profil: &str) -> Option<&'static str> {
    Some(match profil {
        "datenbanken" => include_str!("../prompts/beispiele/datenbanken.json"),
        "mathe_nw" => include_str!("../prompts/beispiele/mathe_nw.json"),
        "netzwerk" => include_str!("../prompts/beispiele/netzwerk.json"),
        "programmieren" => include_str!("../prompts/beispiele/programmieren.json"),
        "sprachen" => include_str!("../prompts/beispiele/sprachen.json"),
        "wissen" => include_str!("../prompts/beispiele/wissen.json"),
        _ => return None,
    })
}

fn datei_oder_eingebaut(
    pfad: PathBuf,
    eingebaut: Option<&'static str>,
    was: &str,
) -> Ergebnis<String> {
    match std::fs::read_to_string(&pfad) {
        Ok(text) => Ok(text),
        Err(_) => eingebaut
            .map(str::to_string)
            .ok_or_else(|| PipelineFehler::Wert(format!("{was} fehlt: {}", pfad.display()))),
    }
}

pub fn prompt_laden(name: &str, werte: &[(&str, String)]) -> Ergebnis<String> {
    let pfad = wurzel().join("prompts").join(format!("{name}.md"));
    let mut text = datei_oder_eingebaut(pfad, eingebauter_prompt(name), "Prompt")?;
    for (k, v) in werte {
        text = text.replace(&format!("{{{{{k}}}}}"), v);
    }
    Ok(text)
}

/// Platzhalter, die jeder Prompt bekommt: Fachname, Fach-Hinweis, Profil-Regeln.
pub fn fach_werte(fach: &str) -> Ergebnis<Vec<(&'static str, String)>> {
    let f = faecher::fach(fach);
    let profil = faecher::profil(fach);
    let pfad = wurzel()
        .join("prompts")
        .join("profile")
        .join(format!("{}.md", f.profil));
    let regeln = datei_oder_eingebaut(pfad, eingebaute_profilregeln(f.profil), "Profil-Regeln")?;
    Ok(vec![
        ("fach", f.name.to_string()),
        ("fach_hinweis", f.hinweis.to_string()),
        ("profil_regeln", regeln),
        ("profil_transkript", profil.transkript.to_string()),
    ])
}

// ---------------------------------------------------------------- Bilder

pub fn auf_weiss(im: image::DynamicImage) -> image::DynamicImage {
    if im.color().has_alpha() {
        let rgba = im.to_rgba8();
        let mut weiss =
            image::RgbImage::from_pixel(rgba.width(), rgba.height(), image::Rgb([255, 255, 255]));
        for (x, y, p) in rgba.enumerate_pixels() {
            let a = f64::from(p[3]) / 255.0;
            let misch = |v: u8| (f64::from(v) * a + 255.0 * (1.0 - a)).round() as u8;
            weiss.put_pixel(x, y, image::Rgb([misch(p[0]), misch(p[1]), misch(p[2])]));
        }
        image::DynamicImage::ImageRgb8(weiss)
    } else {
        image::DynamicImage::ImageRgb8(im.to_rgb8())
    }
}

fn bild_oeffnen(pfad: &Path) -> Result<image::DynamicImage, String> {
    let endung = pfad
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut quelle = pfad.to_path_buf();
    let mut temp: Option<tempfile::TempPath> = None;
    if matches!(endung.as_str(), "heic" | "heif") {
        let ziel = tempfile::Builder::new()
            .suffix(".jpg")
            .tempfile()
            .map_err(|e| format!("HEIC nicht lesbar ({e})"))?
            .into_temp_path();
        let status = std::process::Command::new("heif-convert")
            .arg(pfad)
            .arg(ziel.as_os_str())
            .output();
        match status {
            Ok(a) if a.status.success() => {
                quelle = ziel.to_path_buf();
                temp = Some(ziel);
            }
            _ => return Err("HEIC wird nur mit installiertem heif-convert unterstützt".into()),
        }
    }
    use image::ImageDecoder as _;
    let leser =
        image::ImageReader::open(&quelle).map_err(|e| format!("Bild nicht lesbar ({e})"))?;
    let mut decoder = leser
        .into_decoder()
        .map_err(|e| format!("Bild nicht lesbar ({e})"))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Bild nicht lesbar ({e})"))?;
    im.apply_orientation(orientation);
    drop(temp);
    Ok(im)
}

/// Fotos vorbereiten: EXIF-Drehung, verkleinern, als JPEG speichern.
pub fn vorbereiten(quelle: &Path, ziel: &Path) -> Result<(), String> {
    let im = auf_weiss(bild_oeffnen(quelle)?);
    bild_speichern(&im, ziel)
}

fn bild_speichern(im: &image::DynamicImage, ziel: &Path) -> Result<(), String> {
    let mut im = auf_weiss(im.clone());
    if im.width() > MAX_SEITE || im.height() > MAX_SEITE {
        im = im.resize(MAX_SEITE, MAX_SEITE, image::imageops::FilterType::Lanczos3);
    }
    if let Some(eltern) = ziel.parent() {
        std::fs::create_dir_all(eltern).map_err(|e| e.to_string())?;
    }
    let datei = std::fs::File::create(ziel).map_err(|e| e.to_string())?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(datei, 88);
    encoder
        .encode_image(&im)
        .map_err(|e| format!("Bild nicht speicherbar ({e})"))
}

// ---------------------------------------------------------------- Fotos hinzufügen

fn naechste_nr(p: &Projekt, meta: &crate::schema::ProjektMeta) -> u32 {
    let mut nummern: Vec<u32> = meta
        .fotos
        .iter()
        .filter_map(|f| Path::new(&f.datei).file_stem()?.to_str()?.parse().ok())
        .collect();
    if let Ok(eintraege) = std::fs::read_dir(p.fotos()) {
        for e in eintraege.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(stamm) = name.split('-').next() {
                if let Ok(n) = stamm.parse() {
                    nummern.push(n);
                }
            }
        }
    }
    if let Ok(eintraege) = std::fs::read_dir(p.fotos().join("original")) {
        for e in eintraege.flatten() {
            if let Some(stamm) = Path::new(&e.file_name())
                .file_stem()
                .and_then(|s| s.to_str())
            {
                if let Ok(n) = stamm.parse() {
                    nummern.push(n);
                }
            }
        }
    }
    nummern.into_iter().max().unwrap_or(0)
}

/// Bilder eines Dokuments als `<nr>-bNN.jpg` speichern und Platzhalter durch SKIZZE-Zeilen ersetzen.
pub fn dokument_transkript(
    nr: u32,
    eingelesen: &Eingelesen,
    fotos: &Path,
) -> Result<String, String> {
    let mut md = eingelesen.md.clone();
    for (i, b) in eingelesen.bilder.iter().enumerate() {
        let i = i + 1;
        let datei = format!("{nr:03}-b{i:02}.jpg");
        bild_speichern(&b.bild, &fotos.join(&datei))?;
        let beschr = if b.alt.is_empty() {
            "Abbildung aus dem Dokument".to_string()
        } else {
            b.alt.clone()
        }
        .replace('"', "'");
        md = md.replace(
            &format!("[[BILD {i}]]"),
            &format!("[[SKIZZE art=bild foto={datei} bbox=0,0,1,1 beschreibung=\"{beschr}\"]]"),
        );
    }
    Ok(md)
}

/// Fotos: Original speichern, vorbereiten. Dokumente: ohne KI einlesen; ihre Bilder werden
/// Bilddateien, gescannte Seiten werden Fotos. Gibt alle neuen Einträge zurück.
pub fn fotos_hinzufuegen(
    p: &Projekt,
    dateien: &[(String, Vec<u8>)],
) -> Result<Vec<FotoEintrag>, String> {
    let mut meta = p.meta().map_err(|e| e.to_string())?;
    let mut nr = naechste_nr(p, &meta);
    let mut neu = Vec::new();
    for (name, daten) in dateien {
        let endung = Path::new(name)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if ist_dokument(name) {
            let e =
                einlesen(name, daten).map_err(|EinleseFehler(text)| format!("{name}: {text}"))?;
            if !e.md.trim().is_empty() {
                nr += 1;
                let original = p.fotos().join("original");
                std::fs::create_dir_all(&original).map_err(|x| x.to_string())?;
                std::fs::write(original.join(format!("{nr:03}{endung}")), daten)
                    .map_err(|x| x.to_string())?;
                let eintrag = FotoEintrag {
                    datei: format!("{nr:03}{endung}"),
                    original: name.clone(),
                    status: FotoStatus::Transkribiert,
                    art: FotoArt::Dokument,
                    ausgeschlossen: Vec::new(),
                    hinweise: e.hinweise.clone(),
                };
                let transkript = dokument_transkript(nr, &e, &p.fotos())?;
                p.transkript_speichern(&eintrag.datei, &transkript)
                    .map_err(|x| x.to_string())?;
                meta.fotos.push(eintrag.clone());
                neu.push(eintrag);
            }
            for (k, seite) in e.scanseiten.iter().enumerate() {
                nr += 1;
                bild_speichern(seite, &p.fotos().join(format!("{nr:03}.jpg")))?;
                let eintrag = FotoEintrag {
                    datei: format!("{nr:03}.jpg"),
                    original: format!("{name} (Seite {})", k + 1),
                    status: FotoStatus::Hochgeladen,
                    art: FotoArt::Foto,
                    ausgeschlossen: Vec::new(),
                    hinweise: if e.md.trim().is_empty() && k == 0 {
                        e.hinweise.clone()
                    } else {
                        Vec::new()
                    },
                };
                meta.fotos.push(eintrag.clone());
                neu.push(eintrag);
            }
            continue;
        }
        if !BILD_ENDUNGEN.contains(&endung.as_str()) {
            return Err(format!(
                "Dateityp {} wird nicht unterstützt ({name}). Möglich: Fotos (jpg, png, heic, webp) und Dateien (pdf, docx, pptx, html, md, txt)",
                if endung.is_empty() { "?" } else { &endung }
            ));
        }
        nr += 1;
        let orig = p.fotos().join("original").join(format!("{nr:03}{endung}"));
        if let Some(eltern) = orig.parent() {
            std::fs::create_dir_all(eltern).map_err(|x| x.to_string())?;
        }
        std::fs::write(&orig, daten).map_err(|x| x.to_string())?;
        let ziel = p.fotos().join(format!("{nr:03}.jpg"));
        if let Err(e) = vorbereiten(&orig, &ziel) {
            let _ = std::fs::remove_file(&orig);
            return Err(format!("{name} ist kein lesbares Bild ({e})"));
        }
        let eintrag = FotoEintrag {
            datei: format!("{nr:03}.jpg"),
            original: name.clone(),
            status: FotoStatus::Hochgeladen,
            art: FotoArt::Foto,
            ausgeschlossen: Vec::new(),
            hinweise: Vec::new(),
        };
        meta.fotos.push(eintrag.clone());
        neu.push(eintrag);
    }
    p.meta_speichern(&meta).map_err(|e| e.to_string())?;
    Ok(neu)
}

// ------------------------------------------------------------ SKIZZE-Positionen

pub fn skizze_format(bbox_format: Option<&str>) -> &'static str {
    match bbox_format {
        Some("box_2d") => "   `[[SKIZZE art=graph box_2d=ymin,xmin,ymax,xmax beschreibung=\"…\"]]`\n   - `box_2d` = Rahmen um die Skizze als ganze Zahlen von 0 bis 1000 (auf die Bildgröße bezogen), in genau dieser Reihenfolge: ymin, xmin, ymax, xmax. Großzügig umrahmen.",
        _ => "   `[[SKIZZE art=graph bbox=x,y,b,h beschreibung=\"…\"]]`\n   - `bbox` = Position im Foto, relativ (0–1), Ursprung oben links: x, y = linke obere Ecke, b, h = Breite, Höhe. Großzügig umrahmen.",
    }
}

fn box_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"box_2d=\[?\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*\]?",
        )
        .unwrap()
    })
}

fn rel_zahl(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// `box_2d=ymin,xmin,ymax,xmax` (0–1000) in SKIZZE-Zeilen → `bbox=x,y,b,h` (relativ 0–1).
pub fn box_2d_umrechnen(md: &str) -> String {
    md.split('\n')
        .map(|zeile| {
            if !zeile.contains("[[SKIZZE") {
                return zeile.to_string();
            }
            box_re()
                .replace_all(zeile, |m: &regex::Captures| {
                    let zahl =
                        |i: usize| -> f64 { m[i].parse::<f64>().unwrap_or(0.0).clamp(0.0, 1.0) };
                    let (y1, x1, y2, x2) = (zahl(1), zahl(2), zahl(3), zahl(4));
                    let (x1, x2) = (x1.min(x2), x1.max(x2));
                    let (y1, y2) = (y1.min(y2), y1.max(y2));
                    format!(
                        "bbox={},{},{},{}",
                        rel_zahl(x1),
                        rel_zahl(y1),
                        rel_zahl(x2 - x1),
                        rel_zahl(y2 - y1)
                    )
                })
                .into_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ------------------------------------------------------------ Mengen

/// Was je Thema im Vergleich zu den Einstellungen fehlt, leer = alles da.
pub fn mengen_fehlen(
    doc: &Dokument,
    themen_ids: &HashSet<String>,
    e: &Einstellungen,
) -> Map<String, Value> {
    let min_karten = match e.karten {
        KartenEinstellung::Auto => 3,
        KartenEinstellung::Anzahl(n) => n,
    };
    let mut fehlt = Map::new();
    for t in &doc.themen {
        if !themen_ids.contains(&t.id) {
            continue;
        }
        let mut z: Vec<String> = Vec::new();
        if t.bloecke.is_empty() {
            z.push(
                "Inhaltsblöcke (Erklärungen, Definitionen, Regeln … aus den Transkripten)".into(),
            );
        }
        let probe = doc
            .aufgaben
            .iter()
            .filter(|a| a.thema_id == t.id && a.art == crate::schema::AufgabeArt::Probe)
            .count() as i64;
        if probe < e.probeaufgaben_pro_thema {
            z.push(format!(
                "{} Probeaufgabe(n)",
                e.probeaufgaben_pro_thema - probe
            ));
        }
        let karten = doc.karten.iter().filter(|k| k.thema_id == t.id).count() as i64
            + t.bloecke
                .iter()
                .filter(|b| matches!(b, crate::schema::Block::Vokabel(_)))
                .count() as i64;
        if karten < min_karten {
            z.push(format!("{} Karteikarte(n)", min_karten - karten));
        }
        let fragen = doc.quiz.iter().filter(|q| q.thema_id == t.id).count() as i64;
        if fragen < e.quiz_pro_thema {
            z.push(format!("{} Quizfrage(n)", e.quiz_pro_thema - fragen));
        }
        if !z.is_empty() {
            fehlt.insert(t.id.clone(), json!(z));
        }
    }
    fehlt
}

// ------------------------------------------------------------ Beispiel-Patch

/// Beispiel-Patch des Profils als Prompt-Abschnitt (nur für KIs mit `beispiele`).
pub fn beispiel_text(profil: &str) -> String {
    let pfad = wurzel()
        .join("prompts")
        .join("beispiele")
        .join(format!("{profil}.json"));
    let text = match std::fs::read_to_string(&pfad) {
        Ok(text) => text,
        Err(_) => match eingebautes_beispiel(profil) {
            Some(text) => text.to_string(),
            None => return String::new(),
        },
    };
    let Ok(wert) = serde_json::from_str::<Value>(&text) else {
        return String::new();
    };
    let mut puffer = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut puffer, formatter);
    if wert.serialize(&mut ser).is_err() {
        return String::new();
    }
    let js = String::from_utf8_lossy(&puffer);
    format!(
        "## Beispiel (nur fürs Format)\n\nSo sieht ein kleiner, gültiger Patch für dieses Fach aus. Übernimm **keinen** Inhalt daraus: Themen, Texte und Dateinamen kommen nur aus den Transkripten oben. Deine Antwort ist meist deutlich umfangreicher als das Beispiel: so viele Themen, Blöcke und Aufgaben, wie die Transkripte hergeben, und Probeaufgaben, Karten und Quizfragen in der eingestellten Zahl.\n\n```json\n{js}\n```"
    )
}

fn code_zaun_weg(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?s)^\s*```(?:markdown|md)?\s*\n(.*?)\n```\s*$").unwrap()
    });
    re.captures(text)
        .map(|m| m[1].to_string())
        .unwrap_or_else(|| text.to_string())
}

// ------------------------------------------------------------ Pipeline

pub struct Pipeline<'a> {
    pub p: &'a Projekt,
    log: Option<LogFn>,
    modell: Option<Box<dyn Modell>>,
    abbrechen: Option<AbbruchFn>,
}

impl<'a> Pipeline<'a> {
    pub fn neu(p: &'a Projekt) -> Self {
        Self {
            p,
            log: None,
            modell: None,
            abbrechen: None,
        }
    }

    pub fn mit_log(mut self, log: LogFn) -> Self {
        self.log = Some(log);
        self
    }

    pub fn mit_modell(mut self, modell: Box<dyn Modell>) -> Self {
        self.modell = Some(modell);
        self
    }

    pub fn mit_abbruch(mut self, abbrechen: AbbruchFn) -> Self {
        self.abbrechen = Some(abbrechen);
        self
    }

    // ---------------------------------------------------------------- Hilfen
    pub fn pruefe_abbruch(&self) -> Ergebnis<()> {
        if self.abbrechen.as_ref().is_some_and(|a| a()) {
            return Err(PipelineFehler::Abbruch);
        }
        Ok(())
    }

    fn ereignis(&self, wert: Value) {
        if let Some(log) = &self.log {
            log(wert);
        }
    }

    pub fn log(&self, text: &str, extra: Value) {
        let mut e = json!({"typ": "log", "text": text});
        if let (Some(ziel), Value::Object(zusatz)) = (e.as_object_mut(), extra) {
            ziel.extend(zusatz);
        }
        self.ereignis(e);
    }

    pub fn fortschritt(&self, text: &str, schritt: usize, von: usize) {
        self.ereignis(json!({"typ": "fortschritt", "text": text, "schritt": schritt, "von": von}));
    }

    fn pruef_log(&self, ergebnis: &HashMap<String, Pruefung>) {
        let mut ids: Vec<&String> = ergebnis.keys().collect();
        ids.sort();
        for i in ids {
            let pr = &ergebnis[i];
            let text = format!("{i}: {}", pr.status.as_str())
                + &pr
                    .meldungen
                    .first()
                    .map(|m| {
                        let kurz: String = m.chars().take(160).collect();
                        format!(" – {kurz}")
                    })
                    .unwrap_or_default();
            self.ereignis(
                json!({"typ": "pruefung", "id": i, "status": pr.status.as_str(),
                                 "meldungen": pr.meldungen, "text": text}),
            );
        }
    }

    fn modell(&mut self) -> Ergebnis<&dyn Modell> {
        if self.modell.is_none() {
            let name = self.p.meta()?.modell.as_str().to_string();
            self.modell = Some(waehlen(&name)?);
        }
        Ok(self.modell.as_ref().unwrap().as_ref())
    }

    fn modell_kurz(&self) -> String {
        String::new()
    }

    fn dauer_sekunden(start: Instant) -> f64 {
        let d = start.elapsed().as_secs_f64();
        (d * 10.0).round() / 10.0
    }

    fn ki_text(&mut self, schritt: &str, prompt: &str, bilder: &[PathBuf]) -> Ergebnis<String> {
        self.pruefe_abbruch()?;
        let start = Instant::now();
        let antwort = {
            let modell = self.modell()?;
            modell.text(prompt, bilder)
        }?;
        let dauer = Self::dauer_sekunden(start);
        self.p.log(
            schritt,
            &json!({
                "modell": self.modell.as_ref().map(|m| m.name()).unwrap_or(""),
                "prompt": prompt,
                "bilder": bilder.iter().filter_map(|b| b.file_name().map(|n| n.to_string_lossy().into_owned())).collect::<Vec<_>>(),
                "antwort": antwort,
                "dauer_s": dauer,
            }),
        )?;
        self.log(
            &format!("{schritt}: Antwort nach {dauer} s{}", self.modell_kurz()),
            json!({}),
        );
        self.pruefe_abbruch()?;
        Ok(antwort)
    }

    fn ki_json<T: DeserializeOwned>(
        &mut self,
        schritt: &str,
        prompt: &str,
        typ: KiTyp,
        bilder: &[PathBuf],
        extra: Option<&dyn Fn(&T) -> Vec<String>>,
    ) -> Ergebnis<T> {
        let fach = self.p.meta()?.fach;
        let schema = ki_schema(typ, Some(fach.as_str()));
        let mut p = prompt.to_string();
        let mut letzter_fehler = String::new();
        for versuch in 1..=2 {
            self.pruefe_abbruch()?;
            let start = Instant::now();
            let mut roh: Option<Value> = None;
            let fehler: String;
            let antwort = {
                let modell = self.modell()?;
                modell.json(&p, &schema, bilder)
            };
            match antwort {
                Ok(wert) => {
                    roh = Some(wert.clone());
                    match serde_json::from_value::<T>(wert) {
                        Ok(obj) => {
                            let probleme = extra.map(|f| f(&obj)).unwrap_or_default();
                            if probleme.is_empty() {
                                let dauer = Self::dauer_sekunden(start);
                                self.p.log(
                                    schritt,
                                    &json!({"modell": self.modell.as_ref().map(|m| m.name()).unwrap_or(""),
                                            "versuch": versuch, "prompt": p, "antwort": roh, "dauer_s": dauer}),
                                )?;
                                self.log(&format!("{schritt}: Antwort nach {dauer} s"), json!({}));
                                self.pruefe_abbruch()?;
                                return Ok(obj);
                            }
                            fehler = probleme.join("\n");
                        }
                        Err(e) => fehler = e.to_string(),
                    }
                }
                Err(ModellFehler::Text(text)) => {
                    fehler = text;
                    // Verbindungs-/CLI-Fehler: nicht wiederholen
                    if !fehler.contains("kein gültiges JSON") {
                        self.p.log(
                            schritt,
                            &json!({"modell": self.modell.as_ref().map(|m| m.name()).unwrap_or(""),
                                    "versuch": versuch, "prompt": p, "fehler": fehler}),
                        )?;
                        return Err(PipelineFehler::Modell(ModellFehler::Text(fehler)));
                    }
                }
            }
            let dauer = Self::dauer_sekunden(start);
            self.p.log(
                schritt,
                &json!({"modell": self.modell.as_ref().map(|m| m.name()).unwrap_or(""),
                        "versuch": versuch, "prompt": p, "antwort": roh, "fehler": fehler, "dauer_s": dauer}),
            )?;
            let kurz: String = fehler.chars().take(200).collect();
            self.log(
                &if versuch == 1 {
                    format!("{schritt}: Antwort ungültig ({kurz}) – neuer Versuch")
                } else {
                    format!("{schritt}: Antwort wieder ungültig")
                },
                json!({}),
            );
            let rest: String = fehler.chars().take(4000).collect();
            p = format!(
                "{prompt}\n\n## Deine letzte Antwort war ungültig\n\n{rest}\n\nGib eine vollständige, korrigierte Antwort nach dem Schema."
            );
            letzter_fehler = fehler;
        }
        let kurz: String = letzter_fehler.chars().take(500).collect();
        Err(PipelineFehler::Modell(ModellFehler::Text(format!(
            "{schritt}: keine gültige Antwort nach 2 Versuchen: {kurz}"
        ))))
    }

    // ---------------------------------------------------------------- Transkribieren

    pub fn transkribieren(
        &mut self,
        alle: bool,
        dateien: Option<&[String]>,
    ) -> Ergebnis<Vec<String>> {
        let meta = self.p.meta()?;
        let dateien_filter = dateien.filter(|d| !d.is_empty());
        let ziel: Vec<FotoEintrag> = meta
            .fotos
            .iter()
            .filter(|f| {
                f.art == FotoArt::Foto
                    && match dateien_filter {
                        Some(d) => d.iter().any(|x| x == &f.datei),
                        None => {
                            f.status == FotoStatus::Hochgeladen
                                || (alle && f.status != FotoStatus::Verarbeitet)
                        }
                    }
            })
            .cloned()
            .collect();
        let bbox_format = {
            let modell = self.modell()?;
            modell.bbox_format()
        };
        let mut fertig = Vec::new();
        for (i, f) in ziel.iter().enumerate() {
            self.pruefe_abbruch()?;
            self.fortschritt(
                &format!("Transkribiere {} ({}/{})", f.datei, i + 1, ziel.len()),
                i + 1,
                ziel.len(),
            );
            let mut werte = fach_werte(meta.fach.as_str())?;
            werte.push(("skizze_format", skizze_format(bbox_format).to_string()));
            let prompt = prompt_laden("transkribieren", &werte)?;
            let md = self.ki_text("transkribieren", &prompt, &[self.p.fotos().join(&f.datei)])?;
            let md = box_2d_umrechnen(&code_zaun_weg(&md));
            self.p.transkript_speichern(&f.datei, &md)?;
            self.foto_status(&f.datei, FotoStatus::Transkribiert)?;
            fertig.push(f.datei.clone());
        }
        Ok(fertig)
    }

    pub fn foto_status(&self, datei: &str, status: FotoStatus) -> Ergebnis<()> {
        let mut m = self.p.meta()?;
        for f in &mut m.fotos {
            if f.datei == datei {
                f.status = status;
            }
        }
        self.p.meta_speichern(&m)?;
        Ok(())
    }

    // ---------------------------------------------------------------- Generieren

    fn bestand(&self, doc: &Dokument) -> String {
        if doc.themen.is_empty() {
            return "(noch leer – dies ist der erste Durchlauf)".to_string();
        }
        let mut z = Vec::new();
        for t in &doc.themen {
            z.push(format!("- Thema `{}`: {}", t.id, t.titel));
            for b in &t.bloecke {
                let mut kurz = String::new();
                if let Ok(Value::Object(map)) = serde_json::to_value(b) {
                    let teile: Vec<String> = ["md", "tex", "begriff", "titel"]
                        .iter()
                        .filter_map(|k| {
                            map.get(*k)
                                .and_then(Value::as_str)
                                .map(|v| format!("{k}: {v:?}"))
                        })
                        .collect();
                    kurz = teile.join(", ");
                }
                let kurz: String = kurz.split_whitespace().collect::<Vec<_>>().join(" ");
                let kurz: String = kurz.chars().take(70).collect();
                z.push(format!("  - Block `{}` ({}): {kurz}", b.id(), b.typ()));
            }
            for a in &doc.aufgaben {
                if a.thema_id == t.id {
                    z.push(format!("  - Aufgabe ({}): {}", a.art.as_str(), a.titel));
                }
            }
            let n = doc.karten.iter().filter(|k| k.thema_id == t.id).count();
            if n > 0 {
                z.push(format!("  - {n} Karteikarten"));
            }
            let n = doc.quiz.iter().filter(|q| q.thema_id == t.id).count();
            if n > 0 {
                z.push(format!("  - {n} Quizfragen"));
            }
        }
        z.join("\n")
    }

    /// Transkripte ohne abgewählte Abschnitte; dazu die Fotos mit Graph-Skizzen.
    fn transkripte(&self, eintraege: &[FotoEintrag]) -> Ergebnis<(String, Vec<PathBuf>)> {
        let mut teile = Vec::new();
        let mut mit_graph = Vec::new();
        let re = regex::Regex::new(r"(?i)</\s*transkript\s*>").unwrap();
        for f in eintraege {
            let md = abschnitte_filtern(&self.p.transkript(&f.datei), &f.ausgeschlossen);
            // Tag nicht vorzeitig schließen
            let md = re.replace_all(&md, "&lt;/transkript&gt;");
            teile.push(format!(
                "<transkript datei=\"{}\">\n{md}\n</transkript>",
                f.datei
            ));
            if f.art == FotoArt::Foto && md.contains("art=graph") {
                mit_graph.push(self.p.fotos().join(&f.datei));
            }
        }
        Ok((teile.join("\n\n"), mit_graph))
    }

    pub fn generieren(&mut self) -> Ergebnis<Value> {
        self.pruefe_abbruch()?;
        let meta = self.p.meta()?;
        let neue: Vec<FotoEintrag> = meta
            .fotos
            .iter()
            .filter(|f| f.status == FotoStatus::Kontrolliert)
            .cloned()
            .collect();
        if neue.is_empty() {
            return Err(PipelineFehler::Wert(
                "Keine kontrollierten Fotos oder Dateien zum Verarbeiten".into(),
            ));
        }
        let titel = format!("Anreichern ({} Foto(s)/Datei(en))", neue.len());
        let z = self.anreichern(&neue, "", &titel)?;
        for f in &neue {
            self.foto_status(&f.datei, FotoStatus::Verarbeitet)?;
        }
        Ok(z)
    }

    /// Fehlende Inhalte nachliefern: gleiche Transkripte, Wunsch des Schülers, nur Neues.
    pub fn ergaenzen(&mut self, hinweis: &str) -> Ergebnis<Value> {
        let meta = self.p.meta()?;
        let quellen: Vec<FotoEintrag> = meta
            .fotos
            .iter()
            .filter(|f| matches!(f.status, FotoStatus::Verarbeitet | FotoStatus::Kontrolliert))
            .cloned()
            .collect();
        if quellen.is_empty() {
            return Err(PipelineFehler::Wert(
                "Es gibt noch keine verarbeiteten Fotos oder Dateien".into(),
            ));
        }
        if hinweis.trim().is_empty() {
            return Err(PipelineFehler::Wert("Bitte beschreiben, was fehlt".into()));
        }
        let zusatz = format!(
            "## Auftrag: Ergänzen\n\nDie Seite existiert schon (siehe Bestand). Der Schüler vermisst Folgendes:\n\n> {}\n\nLiefere **nur** die fehlenden Inhalte aus den Transkripten: neue Themen oder `neue_bloecke` in bestehende Themen, dazu passende Aufgaben, Karten und Quizfragen. Wiederhole nichts, was im Bestand schon vorkommt. Gibt es dazu nichts in den Transkripten, ergänze es sinnvoll mit `quelle: \"ki\"`.",
            hinweis.trim()
        );
        self.anreichern(&quellen, &zusatz, "Ergänzen")
    }

    fn anreichern_prompt(
        &mut self,
        doc: &Dokument,
        transkripte: &str,
        zusatz: &str,
    ) -> Ergebnis<String> {
        let meta = self.p.meta()?;
        let e = &meta.einstellungen;
        let beispiele = {
            let modell = self.modell()?;
            modell.beispiele()
        };
        let mut werte = fach_werte(meta.fach.as_str())?;
        werte.push(("transkripte", transkripte.to_string()));
        werte.push(("bestand", self.bestand(doc)));
        werte.push((
            "probeaufgaben_pro_thema",
            e.probeaufgaben_pro_thema.to_string(),
        ));
        werte.push(("quiz_pro_thema", e.quiz_pro_thema.to_string()));
        werte.push(("zusatz", zusatz.to_string()));
        werte.push((
            "beispiel",
            if beispiele {
                beispiel_text(faecher::profil_von(meta.fach.as_str()))
            } else {
                String::new()
            },
        ));
        werte.push((
            "karten",
            match e.karten {
                KartenEinstellung::Auto => "auto".to_string(),
                KartenEinstellung::Anzahl(n) => format!("{n} je Thema"),
            },
        ));
        werte.push((
            "erklaerstil",
            match e.erklaerstil {
                crate::schema::Erklaerstil::Knapp => "knapp",
                crate::schema::Erklaerstil::Ausfuehrlich => "ausfuehrlich",
            }
            .to_string(),
        ));
        prompt_laden("anreichern", &werte)
    }

    fn anreichern(
        &mut self,
        eintraege: &[FotoEintrag],
        zusatz: &str,
        titel: &str,
    ) -> Ergebnis<Value> {
        self.pruefe_abbruch()?;
        let meta = self.p.meta()?;
        let mut doc = self.p.inhalt()?;
        let (transkripte, mit_graph) = self.transkripte(eintraege)?;
        let e = meta.einstellungen.clone();
        self.fortschritt(titel, 1, 3);
        let prompt = self.anreichern_prompt(&doc, &transkripte, zusatz)?;
        let patch: Patch = {
            let extra = |pt: &Patch| patch_fehler(&doc, pt);
            self.ki_json(
                "anreichern",
                &prompt,
                KiTyp::Patch,
                &mit_graph,
                Some(&extra),
            )?
        };
        self.pruefe_abbruch()?;
        let vorher: HashSet<String> = doc.themen.iter().map(|t| t.id.clone()).collect();
        let mut neu_ids = patch_anwenden(&mut doc, patch);
        self.log(
            &format!("{} neue Elemente eingefügt", neu_ids.len()),
            json!({}),
        );
        self.p.inhalt_speichern(&doc)?;
        let neue_themen: HashSet<String> = doc
            .themen
            .iter()
            .map(|t| t.id.clone())
            .filter(|id| !vorher.contains(id))
            .collect();
        let fehlt = mengen_fehlen(&doc, &neue_themen, &e);
        let nachgefordert = !fehlt.is_empty();
        if nachgefordert {
            let nach = self.nachfordern(&mut doc, &fehlt, &transkripte, &mit_graph)?;
            neu_ids.extend(nach);
            self.p.inhalt_speichern(&doc)?;
        }
        self.pruefe_abbruch()?;
        self.fortschritt("Prüfen und korrigieren", 2, 3);
        let mut zusammenfassung =
            self.pruefen_korrigieren(&mut doc, neu_ids.clone(), e.max_korrekturrunden)?;
        self.pruefe_abbruch()?;
        self.fortschritt("Seite bauen", 3, 3);
        self.bauen(Some(&doc))?;
        if let Some(obj) = zusammenfassung.as_object_mut() {
            obj.insert("neu".into(), json!(neu_ids.len()));
            obj.insert("nachgefordert".into(), json!(nachgefordert));
            obj.insert(
                "fehlt".into(),
                Value::Object(mengen_fehlen(&doc, &neue_themen, &e)),
            );
        }
        Ok(zusammenfassung)
    }

    /// Genau eine gezielte Nachforderung für Themen, denen Inhalte fehlen.
    fn nachfordern(
        &mut self,
        doc: &mut Dokument,
        fehlt: &Map<String, Value>,
        transkripte: &str,
        mit_graph: &[PathBuf],
    ) -> Ergebnis<HashSet<String>> {
        self.pruefe_abbruch()?;
        let themen: HashMap<String, String> = doc
            .themen
            .iter()
            .map(|t| (t.id.clone(), t.titel.clone()))
            .collect();
        let text: String = fehlt
            .iter()
            .map(|(tid, z)| {
                format!(
                    "{}: {}",
                    themen.get(tid).map(String::as_str).unwrap_or(tid),
                    z.as_array()
                        .map(|a| a
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let kurz: String = text.chars().take(300).collect();
        self.log(
            &format!("Es fehlen noch Inhalte, fordere einmal nach ({kurz})"),
            json!({}),
        );
        self.fortschritt("Fehlende Inhalte nachfordern", 1, 3);
        let mut zeilen = Vec::new();
        for (tid, z) in fehlt {
            let titel = themen.get(tid).map(String::as_str).unwrap_or(tid);
            let z_text = z
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            zeilen.push(format!("- Thema `{tid}` ({titel}): es fehlen {z_text}"));
            let mut vorhanden: Vec<&str> = doc
                .quiz
                .iter()
                .filter(|q| &q.thema_id == tid)
                .map(|q| q.frage_md.as_str())
                .collect();
            vorhanden.extend(
                doc.karten
                    .iter()
                    .filter(|k| &k.thema_id == tid)
                    .map(|k| k.vorne_md.as_str()),
            );
            if !vorhanden.is_empty() {
                let liste: Vec<String> = vorhanden
                    .iter()
                    .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
                    .map(|v| v.chars().take(80).collect())
                    .collect();
                zeilen.push(format!(
                    "  - schon vorhanden (nicht wiederholen): {}",
                    liste.join(" | ")
                ));
            }
        }
        let zusatz = format!(
            "## Auftrag: Fehlende Inhalte nachliefern\n\nDie Seite wurde gerade aus den Transkripten erzeugt (siehe Bestand). Im Vergleich zu den Einstellungen fehlt noch Folgendes:\n\n{}\n\nLiefere **genau diese** fehlenden Elemente zu den genannten Themen: Probeaufgaben (`neue_aufgaben` mit `art: \"probe\"`), `neue_karten` und `neue_fragen` jeweils mit `thema_ref` = die Themen-`id` von oben, fehlende Inhaltsblöcke über `neue_bloecke` mit `thema_id`. Lege **keine** neuen Themen an und wiederhole nichts, was schon vorhanden ist.",
            zeilen.join("\n")
        );
        let prompt = self.anreichern_prompt(doc, transkripte, &zusatz)?;
        let patch: Result<Patch, PipelineFehler> = {
            let extra = |pt: &Patch| patch_fehler(doc, pt);
            self.ki_json(
                "nachfordern",
                &prompt,
                KiTyp::Patch,
                mit_graph,
                Some(&extra),
            )
        };
        let mut patch = match patch {
            Ok(p) => p,
            Err(PipelineFehler::Modell(ex)) => {
                self.log(
                    &format!("Nachfordern fehlgeschlagen, die Seite bleibt ohne die fehlenden Inhalte: {ex}"),
                    json!({}),
                );
                return Ok(HashSet::new());
            }
            Err(e) => return Err(e),
        };
        if !patch.neue_themen.is_empty() {
            // nicht verlangt: neue Themen samt ihren Elementen verwerfen
            let refs: HashSet<String> = patch
                .neue_themen
                .iter()
                .map(|t| t.referenz.clone())
                .collect();
            self.log(
                &format!(
                    "Nachfordern: {} ungefragte neue Themen verworfen",
                    refs.len()
                ),
                json!({}),
            );
            patch.neue_themen.clear();
            patch.neue_aufgaben.retain(|a| !refs.contains(&a.thema_ref));
            patch.neue_karten.retain(|k| !refs.contains(&k.thema_ref));
            patch.neue_fragen.retain(|q| !refs.contains(&q.thema_ref));
        }
        patch.projekt = None;
        let ids = patch_anwenden(doc, patch);
        self.log(
            &format!("Nachfordern: {} Elemente ergänzt", ids.len()),
            json!({}),
        );
        let ziel: HashSet<String> = fehlt.keys().cloned().collect();
        let rest = mengen_fehlen(doc, &ziel, &self.p.meta()?.einstellungen);
        if !rest.is_empty() {
            let texte: Vec<String> = rest
                .iter()
                .map(|(tid, z)| {
                    let titel = doc
                        .themen
                        .iter()
                        .find(|t| &t.id == tid)
                        .map(|t| t.titel.clone())
                        .unwrap_or_else(|| tid.clone());
                    let z = z
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    format!("{titel}: {z}")
                })
                .collect();
            self.log(
                &format!("Es fehlt weiterhin: {}", texte.join("; ")),
                json!({}),
            );
        }
        Ok(ids)
    }

    pub fn pruefen_korrigieren(
        &mut self,
        doc: &mut Dokument,
        ids: HashSet<String>,
        max_runden: i64,
    ) -> Ergebnis<Value> {
        let fotos = self.p.fotos();
        let mut ergebnis = pruefe(doc, &ids, Some(&fotos), 0)?;
        self.pruef_log(&ergebnis);
        let mut runde = 0;
        while runde < max_runden {
            self.pruefe_abbruch()?;
            let fehlerhaft: HashSet<String> = ergebnis
                .iter()
                .filter(|(_, pr)| pr.status == PruefungStatus::Fehler)
                .map(|(i, _)| i.clone())
                .collect();
            if fehlerhaft.is_empty() {
                break;
            }
            runde += 1;
            self.log(
                &format!("Korrekturrunde {runde}: {} Element(e)", fehlerhaft.len()),
                json!({}),
            );
            let k = match self.korrektur(doc, &fehlerhaft) {
                Ok(k) => k,
                Err(PipelineFehler::Modell(e)) => {
                    self.log(&format!("Korrektur fehlgeschlagen: {e}"), json!({}));
                    break;
                }
                Err(e) => return Err(e),
            };
            let mut ersetzt: HashSet<String> = HashSet::new();
            for ers in &k.bloecke {
                if fehlerhaft.contains(&ers.id) {
                    match crate::patch::ersetzen(doc, &ers.id, Ersetzung::Block(ers.block.clone()))
                    {
                        Ok(()) => {
                            ersetzt.insert(ers.id.clone());
                        }
                        Err(ex) => {
                            self.log(&format!("Ersetzung {} verworfen: {ex}", ers.id), json!({}))
                        }
                    }
                }
            }
            for ers in &k.aufgaben {
                if fehlerhaft.contains(&ers.id) {
                    match crate::patch::ersetzen(
                        doc,
                        &ers.id,
                        Ersetzung::Aufgabe(Box::new(ers.aufgabe.clone())),
                    ) {
                        Ok(()) => {
                            ersetzt.insert(ers.id.clone());
                        }
                        Err(ex) => {
                            self.log(&format!("Ersetzung {} verworfen: {ex}", ers.id), json!({}))
                        }
                    }
                }
            }
            for ers in &k.karten {
                if fehlerhaft.contains(&ers.id) {
                    match crate::patch::ersetzen(doc, &ers.id, Ersetzung::Karte(ers.karte.clone()))
                    {
                        Ok(()) => {
                            ersetzt.insert(ers.id.clone());
                        }
                        Err(ex) => {
                            self.log(&format!("Ersetzung {} verworfen: {ex}", ers.id), json!({}))
                        }
                    }
                }
            }
            for ers in &k.fragen {
                if fehlerhaft.contains(&ers.id) {
                    match crate::patch::ersetzen(doc, &ers.id, Ersetzung::Frage(ers.frage.clone()))
                    {
                        Ok(()) => {
                            ersetzt.insert(ers.id.clone());
                        }
                        Err(ex) => {
                            self.log(&format!("Ersetzung {} verworfen: {ex}", ers.id), json!({}))
                        }
                    }
                }
            }
            self.p.inhalt_speichern(doc)?;
            if ersetzt.is_empty() {
                self.log(
                    "Die KI hat keine verwertbaren Korrekturen geliefert",
                    json!({}),
                );
                break;
            }
            let neu = pruefe(doc, &ersetzt, Some(&fotos), runde)?;
            self.pruef_log(&neu);
            ergebnis.extend(neu);
        }
        self.p.inhalt_speichern(doc)?;
        let mut zaehl: HashMap<&str, i64> = HashMap::new();
        for pr in ergebnis.values() {
            *zaehl.entry(pr.status.as_str()).or_insert(0) += 1;
        }
        let status: Map<String, Value> = zaehl
            .into_iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        Ok(json!({"status": status, "runden": runde}))
    }

    fn korrektur(&mut self, doc: &Dokument, ids: &HashSet<String>) -> Ergebnis<Korrektur> {
        let mut teile = Vec::new();
        let mut sortiert: Vec<&String> = ids.iter().collect();
        sortiert.sort();
        for i in sortiert {
            let pos = position(doc, i)
                .ok_or_else(|| PipelineFehler::Wert(format!("Element {i} nicht gefunden")))?;
            let (art, js, thema, meldungen) = element_details(doc, pos)?;
            let mut teil = format!("### {art} `{i}`");
            if let Some((titel, _)) = thema {
                teil.push_str(&format!(" (Thema: {titel})"));
            }
            teil.push_str("\n\nMeldungen:\n");
            for m in meldungen {
                teil.push_str(&format!("- {m}\n"));
            }
            teil.push_str(&format!(
                "\n\nAktuell:\n```json\n{}\n```",
                serde_json::to_string_pretty(&js)?
            ));
            teile.push(teil);
        }
        let meta = self.p.meta()?;
        let mut werte = fach_werte(meta.fach.as_str())?;
        werte.push(("fehler", teile.join("\n\n")));
        let prompt = prompt_laden("korrigieren", &werte)?;
        self.ki_json("korrigieren", &prompt, KiTyp::Korrektur, &[], None)
    }

    // ---------------------------------------------------------------- Einzelnes Element neu

    pub fn element_neu(&mut self, id: &str, hinweis: &str) -> Ergebnis<Value> {
        self.pruefe_abbruch()?;
        let mut doc = self.p.inhalt()?;
        let pos = position(&doc, id)
            .ok_or_else(|| PipelineFehler::Wert(format!("Element {id} nicht gefunden")))?;
        if matches!(pos, Position::Thema(_)) {
            return Err(PipelineFehler::Wert(
                "Themen können nicht neu generiert werden".into(),
            ));
        }
        let (art, js, thema, alter_typ) = element_fuer_neu(&doc, pos)?;
        let mut kontext = match &thema {
            Some((titel, kurz)) => format!("Thema: {titel} – {kurz}"),
            None => "(kein Thema)".to_string(),
        };
        if let (Some(_), Position::Block(t, _)) = (&thema, pos) {
            let andere: Vec<&str> = doc.themen[t]
                .bloecke
                .iter()
                .filter(|b| b.id() != id)
                .map(|b| b.typ())
                .collect();
            kontext.push_str(&format!(
                "\nAndere Blöcke dieses Themas: {}",
                andere.join(", ")
            ));
        }
        let meta = self.p.meta()?;
        let mut werte = fach_werte(meta.fach.as_str())?;
        werte.push(("element", serde_json::to_string_pretty(&js)?));
        werte.push(("kontext", kontext));
        werte.push((
            "hinweis",
            if hinweis.is_empty() {
                "(kein besonderer Wunsch – einfach besser machen)".to_string()
            } else {
                hinweis.to_string()
            },
        ));
        let prompt = prompt_laden("block_neu", &werte)?;
        let ersetzung = match art.as_str() {
            "block" => {
                let alter_typ = alter_typ.unwrap_or_default();
                let extra = |o: &NeuBlock| {
                    if o.block.typ() == alter_typ {
                        Vec::new()
                    } else {
                        vec![format!("typ muss {alter_typ} bleiben")]
                    }
                };
                let antwort: NeuBlock =
                    self.ki_json("block_neu", &prompt, KiTyp::NeuBlock, &[], Some(&extra))?;
                Ersetzung::Block(antwort.block)
            }
            "aufgabe" => {
                let antwort: NeuAufgabe =
                    self.ki_json("block_neu", &prompt, KiTyp::NeuAufgabe, &[], None)?;
                Ersetzung::Aufgabe(Box::new(antwort.aufgabe))
            }
            "karte" => {
                let antwort: NeuKarte =
                    self.ki_json("block_neu", &prompt, KiTyp::NeuKarte, &[], None)?;
                Ersetzung::Karte(antwort.karte)
            }
            _ => {
                let antwort: NeuFrage =
                    self.ki_json("block_neu", &prompt, KiTyp::NeuFrage, &[], None)?;
                Ersetzung::Frage(antwort.frage)
            }
        };
        crate::patch::ersetzen(&mut doc, id, ersetzung).map_err(PipelineFehler::Wert)?;
        self.p.inhalt_speichern(&doc)?;
        let z = self.pruefen_korrigieren(
            &mut doc,
            HashSet::from([id.to_string()]),
            meta.einstellungen.max_korrekturrunden,
        )?;
        self.bauen(Some(&doc))?;
        Ok(z)
    }

    // ---------------------------------------------------------------- Prüfen + Bauen ohne KI

    pub fn pruefen_bauen(&mut self, ids: Option<HashSet<String>>) -> Ergebnis<Value> {
        let mut doc = self.p.inhalt()?;
        let ziel = ids.unwrap_or_else(|| {
            crate::pruefer::elemente(&doc)
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        });
        let fotos = self.p.fotos();
        let ergebnis = pruefe(&mut doc, &ziel, Some(&fotos), 0)?;
        self.pruef_log(&ergebnis);
        self.p.inhalt_speichern(&doc)?;
        self.bauen(Some(&doc))?;
        let mut zaehl: HashMap<&str, i64> = HashMap::new();
        for pr in ergebnis.values() {
            *zaehl.entry(pr.status.as_str()).or_insert(0) += 1;
        }
        let status: Map<String, Value> = zaehl
            .into_iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        Ok(json!({"status": status}))
    }

    pub fn bauen(&mut self, doc: Option<&Dokument>) -> Ergebnis<Value> {
        self.pruefe_abbruch()?;
        let doc_owned;
        let doc: &Dokument = match doc {
            Some(d) => d,
            None => {
                doc_owned = self.p.inhalt()?;
                &doc_owned
            }
        };
        let info = rendern(
            doc,
            Some(&self.p.fotos()),
            self.p.slug(),
            &self.p.ausgabe(),
            Some(&self.p.ordner().join("diagramme")),
        )
        .map_err(|e| PipelineFehler::Wert(e.to_string()))?;
        let mut m = self.p.meta()?;
        m.letzter_build = Some(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string());
        self.p.meta_speichern(&m)?;
        self.log(&format!("Seite gebaut: {}", info.log), json!({}));
        if info.warnung {
            self.log("Warnung: Die Seite ist größer als 3 MB", json!({}));
        }
        Ok(serde_json::to_value(info)?)
    }
}

// ------------------------------------------------------------ Element-Details

fn json_ohne(wert: &Value, felder: &[&str]) -> Value {
    let mut wert = wert.clone();
    if let Some(obj) = wert.as_object_mut() {
        for f in felder {
            obj.remove(*f);
        }
    }
    wert
}

fn thema_info(doc: &Dokument, thema_id: &str) -> Option<(String, String)> {
    doc.themen
        .iter()
        .find(|t| t.id == thema_id)
        .map(|t| (t.titel.clone(), t.kurz.clone()))
}

/// (art, Element-JSON ohne Serverfelder, Thema, Meldungen)
fn element_details(
    doc: &Dokument,
    pos: Position,
) -> Ergebnis<(String, Value, Option<(String, String)>, Vec<String>)> {
    Ok(match pos {
        Position::Block(t, b) => {
            let block = &doc.themen[t].bloecke[b];
            let js = json_ohne(
                &serde_json::to_value(block)?,
                &["pruefung", "gesperrt", "id"],
            );
            let meldungen = block
                .pruefung_ref()
                .map(|p| p.meldungen.clone())
                .unwrap_or_default();
            (
                "block".into(),
                js,
                Some((doc.themen[t].titel.clone(), doc.themen[t].kurz.clone())),
                meldungen,
            )
        }
        Position::Aufgabe(i) => {
            let a = &doc.aufgaben[i];
            (
                "aufgabe".into(),
                json_ohne(
                    &serde_json::to_value(a)?,
                    &["pruefung", "gesperrt", "id", "thema_id"],
                ),
                thema_info(doc, &a.thema_id),
                a.pruefung
                    .as_ref()
                    .map(|p| p.meldungen.clone())
                    .unwrap_or_default(),
            )
        }
        Position::Karte(i) => {
            let k = &doc.karten[i];
            (
                "karte".into(),
                json_ohne(
                    &serde_json::to_value(k)?,
                    &["pruefung", "gesperrt", "id", "thema_id"],
                ),
                thema_info(doc, &k.thema_id),
                k.pruefung
                    .as_ref()
                    .map(|p| p.meldungen.clone())
                    .unwrap_or_default(),
            )
        }
        Position::Frage(i) => {
            let q = &doc.quiz[i];
            (
                "frage".into(),
                json_ohne(
                    &serde_json::to_value(q)?,
                    &["pruefung", "gesperrt", "id", "thema_id"],
                ),
                thema_info(doc, &q.thema_id),
                q.pruefung
                    .as_ref()
                    .map(|p| p.meldungen.clone())
                    .unwrap_or_default(),
            )
        }
        Position::Thema(t) => {
            let thema = &doc.themen[t];
            (
                "thema".into(),
                json_ohne(
                    &serde_json::to_value(thema)?,
                    &["pruefung", "gesperrt", "id", "thema_id"],
                ),
                Some((thema.titel.clone(), thema.kurz.clone())),
                Vec::new(),
            )
        }
    })
}

/// (art, Element-JSON, Thema, bisheriger Blocktyp)
fn element_fuer_neu(
    doc: &Dokument,
    pos: Position,
) -> Ergebnis<(String, Value, Option<(String, String)>, Option<String>)> {
    let (art, js, thema, _) = element_details(doc, pos)?;
    let typ = match pos {
        Position::Block(t, b) => Some(doc.themen[t].bloecke[b].typ().to_string()),
        _ => None,
    };
    Ok((art, js, thema, typ))
}

// Die Typen werden für die öffentliche Schnittstelle gebraucht.
#[allow(dead_code)]
fn _typen(_: &Aufgabe, _: &Karte, _: &Frage) {}
