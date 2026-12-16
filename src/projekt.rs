//! Projekte auf der Platte: `projekte/<slug>/` mit `projekt.json`, `fotos/`, `transkript/`, `inhalt.json` …

use crate::config::projekte_ordner;
use crate::schema::{Dokument, Fach, ProjektKopf, ProjektMeta};
use chrono::Local;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const VERLAUF_MAX: usize = 20;

fn slug_muster() -> &'static regex::Regex {
    static MUSTER: OnceLock<regex::Regex> = OnceLock::new();
    MUSTER.get_or_init(|| regex::Regex::new(r"^[a-z0-9-]+$").unwrap())
}

#[derive(Debug, thiserror::Error)]
pub enum ProjektFehler {
    #[error("{0}")]
    NichtGefunden(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Ergebnis<T> = std::result::Result<T, ProjektFehler>;

/// Dateinamenfreundlicher Slug: klein, Umlaute ausgeschrieben, alles andere als Bindestrich.
pub fn slug_aus(name: &str) -> String {
    let mut s = name.to_lowercase();
    for (von, nach) in [("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")] {
        s = s.replace(von, nach);
    }
    let s: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|teil| !teil.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() {
        "projekt".to_string()
    } else {
        s
    }
}

/// Schreibt erst in eine temporäre Datei neben dem Ziel und ersetzt dann atomar.
pub fn atomar_schreiben(pfad: &Path, text: &str) -> std::io::Result<()> {
    if let Some(eltern) = pfad.parent() {
        fs::create_dir_all(eltern)?;
    }
    let eltern = pfad.parent().unwrap_or(Path::new("."));
    let mut tmp = tempfile::Builder::new()
        .prefix(&format!(
            ".{}.",
            pfad.file_name().unwrap_or_default().to_string_lossy()
        ))
        .tempfile_in(eltern)?;
    tmp.write_all(text.as_bytes())?;
    tmp.persist(pfad).map_err(|fehler| fehler.error).map(|_| ())
}

#[derive(Debug, Clone)]
pub struct Projekt {
    ordner: PathBuf,
    slug: String,
}

impl Projekt {
    pub fn ordner(&self) -> &Path {
        &self.ordner
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    // ---------------------------------------------------------------- Pfade
    pub fn fotos(&self) -> PathBuf {
        self.ordner.join("fotos")
    }

    pub fn transkripte(&self) -> PathBuf {
        self.ordner.join("transkript")
    }

    pub fn inhalt_pfad(&self) -> PathBuf {
        self.ordner.join("inhalt.json")
    }

    pub fn ausgabe(&self) -> PathBuf {
        self.ordner.join("out").join("index.html")
    }

    pub fn logs(&self) -> PathBuf {
        self.ordner.join("logs")
    }

    // ---------------------------------------------------------------- Anlegen / Laden
    pub fn anlegen(name: &str) -> Ergebnis<Self> {
        Self::anlegen_mit(name, |_| {})
    }

    /// Legt das Projekt an und ruft `bearbeiten` vor dem ersten Speichern der Metadaten auf.
    pub fn anlegen_mit(name: &str, bearbeiten: impl FnOnce(&mut ProjektMeta)) -> Ergebnis<Self> {
        let basis = projekte_ordner();
        let slug = slug_aus(name);
        let mut kandidat = slug.clone();
        let mut n = 2;
        while basis.join(&kandidat).exists() {
            kandidat = format!("{slug}-{n}");
            n += 1;
        }
        let ordner = basis.join(&kandidat);
        for d in ["fotos/original", "transkript", "verlauf", "logs", "out"] {
            fs::create_dir_all(ordner.join(d))?;
        }
        let p = Self {
            ordner,
            slug: kandidat.clone(),
        };
        let mut meta = ProjektMeta {
            name: name.to_string(),
            slug: kandidat,
            fach: Fach::Mathe,
            modell: crate::schema::Modell::ClaudeCode,
            einstellungen: Default::default(),
            fotos: Vec::new(),
            pages: Default::default(),
            letzter_build: None,
            gruppe: None,
        };
        bearbeiten(&mut meta);
        p.meta_speichern(&meta)?;
        Ok(p)
    }

    pub fn laden(slug: &str) -> Ergebnis<Self> {
        if !slug_muster().is_match(slug) {
            return Err(ProjektFehler::NichtGefunden(slug.to_string()));
        }
        let ordner = projekte_ordner().join(slug);
        if !ordner.join("projekt.json").exists() {
            return Err(ProjektFehler::NichtGefunden(slug.to_string()));
        }
        Ok(Self {
            ordner,
            slug: slug.to_string(),
        })
    }

    pub fn alle() -> Vec<Self> {
        let basis = projekte_ordner();
        if !basis.exists() {
            return Vec::new();
        }
        let mut ordner: Vec<PathBuf> = match fs::read_dir(&basis) {
            Ok(eintraege) => eintraege
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|d| d.join("projekt.json").exists())
                .collect(),
            Err(_) => return Vec::new(),
        };
        ordner.sort();
        ordner
            .into_iter()
            .filter_map(|ordner| {
                let slug = ordner.file_name()?.to_string_lossy().into_owned();
                Some(Self { ordner, slug })
            })
            .collect()
    }

    pub fn meta(&self) -> Ergebnis<ProjektMeta> {
        let text = fs::read_to_string(self.ordner.join("projekt.json"))?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn meta_speichern(&self, m: &ProjektMeta) -> Ergebnis<()> {
        atomar_schreiben(
            &self.ordner.join("projekt.json"),
            &serde_json::to_string_pretty(m)?,
        )?;
        Ok(())
    }

    /// Übersicht für die UI: alle Metadaten plus Seiten-/Auftragsstatus und Inhaltszahlen.
    pub fn uebersicht(&self, laeuft: Option<&str>) -> Ergebnis<serde_json::Value> {
        let m = self.meta()?;
        let mut d = match serde_json::to_value(m)? {
            serde_json::Value::Object(map) => map,
            _ => unreachable!("ProjektMeta ist ein Objekt"),
        };
        d.insert(
            "hat_seite".into(),
            serde_json::Value::Bool(self.ausgabe().exists()),
        );
        d.insert("laeuft".into(), serde_json::json!(laeuft));
        if self.hat_inhalt() {
            let doc = self.inhalt()?;
            d.insert(
                "zahlen".into(),
                serde_json::json!({
                    "themen": doc.themen.len(),
                    "aufgaben": doc.aufgaben.len(),
                    "karten": doc.karten.len(),
                    "quiz": doc.quiz.len(),
                }),
            );
        }
        Ok(serde_json::Value::Object(d))
    }

    pub fn loeschen(&self) -> Ergebnis<()> {
        let papierkorb = projekte_ordner().join(".geloescht");
        fs::create_dir_all(&papierkorb)?;
        let ziel = papierkorb.join(format!(
            "{}-{}",
            self.slug,
            Local::now().format("%Y%m%d-%H%M%S")
        ));
        fs::rename(&self.ordner, ziel)?;
        Ok(())
    }

    // ---------------------------------------------------------------- Inhalt
    pub fn hat_inhalt(&self) -> bool {
        self.inhalt_pfad().exists()
    }

    pub fn inhalt(&self) -> Ergebnis<Dokument> {
        if !self.inhalt_pfad().exists() {
            let m = self.meta()?;
            return Ok(Dokument {
                schema_version: Default::default(),
                projekt: ProjektKopf {
                    titel: m.name,
                    untertitel: String::new(),
                    fach: m.fach,
                    sprache: "de".to_string(),
                },
                themen: Vec::new(),
                aufgaben: Vec::new(),
                karten: Vec::new(),
                quiz: Vec::new(),
            });
        }
        let text = fs::read_to_string(self.inhalt_pfad())?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn inhalt_speichern(&self, doc: &Dokument) -> Ergebnis<()> {
        let pfad = self.inhalt_pfad();
        if pfad.exists() {
            let verlauf = self.ordner.join("verlauf");
            fs::create_dir_all(&verlauf)?;
            let ziel = verlauf.join(format!(
                "inhalt.{}.json",
                Local::now().format("%Y%m%d-%H%M%S-%6f")
            ));
            fs::copy(&pfad, ziel)?;
            let mut alte: Vec<PathBuf> = fs::read_dir(&verlauf)?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().unwrap_or_default().to_string_lossy();
                    name.starts_with("inhalt.") && name.ends_with(".json")
                })
                .collect();
            alte.sort();
            let zu_viel = alte.len().saturating_sub(VERLAUF_MAX);
            for datei in alte.into_iter().take(zu_viel) {
                let _ = fs::remove_file(datei);
            }
        }
        atomar_schreiben(&pfad, &serde_json::to_string_pretty(doc)?)?;
        Ok(())
    }

    // ---------------------------------------------------------------- Transkripte
    pub fn transkript_pfad(&self, datei: &str) -> PathBuf {
        let stem = Path::new(datei)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| datei.to_string());
        self.transkripte().join(format!("{stem}.md"))
    }

    pub fn transkript(&self, datei: &str) -> String {
        fs::read_to_string(self.transkript_pfad(datei)).unwrap_or_default()
    }

    pub fn transkript_speichern(&self, datei: &str, md: &str) -> Ergebnis<()> {
        atomar_schreiben(&self.transkript_pfad(datei), md)?;
        Ok(())
    }

    pub fn log(&self, schritt: &str, daten: &serde_json::Value) -> Ergebnis<()> {
        fs::create_dir_all(self.logs())?;
        let pfad = self.logs().join(format!(
            "{}-{schritt}.json",
            Local::now().format("%Y%m%d-%H%M%S-%6f")
        ));
        fs::write(pfad, serde_json::to_string_pretty(daten)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Einstellungen, Modell};

    struct Sandkasten {
        _sperre: std::sync::MutexGuard<'static, ()>,
        _ordner: tempfile::TempDir,
        alt: Option<std::ffi::OsString>,
    }

    impl Sandkasten {
        fn neu() -> Self {
            let sperre = crate::test_env::PROJEKTE
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let ordner = tempfile::tempdir().unwrap();
            let alt = std::env::var_os("GENUT_PROJEKTE");
            std::env::set_var("GENUT_PROJEKTE", ordner.path().join("projekte"));
            Self {
                _sperre: sperre,
                _ordner: ordner,
                alt,
            }
        }
    }

    impl Drop for Sandkasten {
        fn drop(&mut self) {
            match self.alt.take() {
                Some(wert) => std::env::set_var("GENUT_PROJEKTE", wert),
                None => std::env::remove_var("GENUT_PROJEKTE"),
            }
        }
    }

    #[test]
    fn slug_regeln() {
        assert_eq!(slug_aus("Test Integral"), "test-integral");
        assert_eq!(slug_aus("Übung: Größe & Maß"), "uebung-groesse-mass");
        assert_eq!(slug_aus("..."), "projekt");
        assert_eq!(slug_aus("ÄÖÜß"), "aeoeuess");
    }

    #[test]
    fn anlegen_laden_und_kollisionen() {
        let _s = Sandkasten::neu();
        let p1 = Projekt::anlegen("Test Integral").unwrap();
        assert_eq!(p1.slug(), "test-integral");
        assert!(p1.fotos().exists());
        assert!(p1.ordner().join("fotos/original").exists());
        let p2 = Projekt::anlegen("Test Integral").unwrap();
        assert_eq!(p2.slug(), "test-integral-2");
        let p3 = Projekt::anlegen("Test Integral").unwrap();
        assert_eq!(p3.slug(), "test-integral-3");

        assert_eq!(
            Projekt::laden("test-integral").unwrap().slug(),
            "test-integral"
        );
        assert!(matches!(
            Projekt::laden("../etc"),
            Err(ProjektFehler::NichtGefunden(_))
        ));
        assert!(matches!(
            Projekt::laden("gibt-es-nicht"),
            Err(ProjektFehler::NichtGefunden(_))
        ));
        assert_eq!(Projekt::alle().len(), 3);
    }

    #[test]
    fn meta_und_standardinhalt() {
        let _s = Sandkasten::neu();
        let p = Projekt::anlegen_mit("Mathe", |m| {
            m.fach = Fach::Physik;
            m.modell = Modell::Ollama;
            m.einstellungen = Einstellungen {
                quiz_pro_thema: 7,
                ..Default::default()
            };
        })
        .unwrap();
        let m = p.meta().unwrap();
        assert_eq!(m.fach, Fach::Physik);
        assert_eq!(m.modell, Modell::Ollama);
        assert_eq!(m.einstellungen.quiz_pro_thema, 7);

        assert!(!p.hat_inhalt());
        let doc = p.inhalt().unwrap();
        assert_eq!(doc.projekt.titel, "Mathe");
        assert_eq!(doc.projekt.fach, Fach::Physik);
        assert_eq!(doc.projekt.sprache, "de");
        assert!(doc.themen.is_empty());
    }

    #[test]
    fn inhalt_speichern_macht_verlauf_und_begrenzt() {
        let _s = Sandkasten::neu();
        let p = Projekt::anlegen("Verlauf").unwrap();
        for i in 0..(VERLAUF_MAX + 4) {
            let mut doc = p.inhalt().unwrap();
            doc.projekt.untertitel = format!("Runde {i}");
            p.inhalt_speichern(&doc).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let anzahl = std::fs::read_dir(p.ordner().join("verlauf"))
            .unwrap()
            .count();
        assert_eq!(anzahl, VERLAUF_MAX);
        // Der neueste Verlauf entspricht dem vorletzten Stand.
        let mut dateien: Vec<PathBuf> = std::fs::read_dir(p.ordner().join("verlauf"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        dateien.sort();
        let letzter: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dateien.last().unwrap()).unwrap())
                .unwrap();
        assert_eq!(
            letzter["projekt"]["untertitel"],
            format!("Runde {}", VERLAUF_MAX + 2)
        );
        assert_eq!(
            p.inhalt().unwrap().projekt.untertitel,
            format!("Runde {}", VERLAUF_MAX + 3)
        );
    }

    #[test]
    fn transkript_und_log() {
        let _s = Sandkasten::neu();
        let p = Projekt::anlegen("Proto").unwrap();
        assert_eq!(p.transkript("001.jpg"), "");
        p.transkript_speichern("001.jpg", "# Hallo").unwrap();
        assert_eq!(p.transkript("001.jpg"), "# Hallo");
        assert!(p.transkript_pfad("001.png").ends_with("001.md"));

        p.log("transkribieren", &serde_json::json!({"ok": true}))
            .unwrap();
        let logs: Vec<PathBuf> = std::fs::read_dir(p.logs())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(logs.len(), 1);
        assert!(logs[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-transkribieren.json"));
    }

    #[test]
    fn loeschen_verschiebt_in_papierkorb() {
        let _s = Sandkasten::neu();
        let p = Projekt::anlegen("Weg damit").unwrap();
        let ordner = p.ordner().to_path_buf();
        p.loeschen().unwrap();
        assert!(!ordner.exists());
        let papierkorb = projekte_ordner().join(".geloescht");
        let eintraege: Vec<_> = std::fs::read_dir(papierkorb).unwrap().collect();
        assert_eq!(eintraege.len(), 1);
        let name = eintraege[0].as_ref().unwrap().file_name();
        assert!(name.to_string_lossy().starts_with("weg-damit-"));
    }
}
