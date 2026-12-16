//! Register der Projektgruppen (`projekte/gruppen.json`).

use crate::config::projekte_ordner;
use crate::projekt::{atomar_schreiben, Projekt, ProjektFehler};
use crate::text::falten;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

pub const NAME_MAX: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gruppe {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Register {
    schema_version: u32,
    gruppen: Vec<Gruppe>,
}

#[derive(Debug, thiserror::Error)]
pub enum GruppenFehler {
    #[error("{0}")]
    NameFehler(String),
    #[error("{0}")]
    NameVergeben(String),
    #[error("Gruppe nicht gefunden")]
    GruppeUnbekannt,
    #[error(transparent)]
    Projekt(#[from] ProjektFehler),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Ergebnis<T> = std::result::Result<T, GruppenFehler>;

fn id_muster() -> &'static regex::Regex {
    static MUSTER: OnceLock<regex::Regex> = OnceLock::new();
    MUSTER.get_or_init(|| regex::Regex::new(r"^g-[0-9a-f]{8}$").unwrap())
}

fn sperre() -> &'static Mutex<()> {
    static SPERRE: Mutex<()> = Mutex::new(());
    &SPERRE
}

fn pfad() -> std::path::PathBuf {
    projekte_ordner().join("gruppen.json")
}

/// Liest das Register; bei kaputter Datei oder falscher Form leer.
pub fn laden() -> Vec<Gruppe> {
    let Ok(text) = std::fs::read_to_string(pfad()) else {
        return Vec::new();
    };
    let Ok(daten) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let Some(liste) = daten.get("gruppen").and_then(|g| g.as_array()) else {
        return Vec::new();
    };
    let mut gruppen = Vec::with_capacity(liste.len());
    for eintrag in liste {
        let (Some(id), Some(name)) = (
            eintrag.get("id").and_then(|v| v.as_str()),
            eintrag.get("name").and_then(|v| v.as_str()),
        ) else {
            // Wie im Original: eine kaputte Zeile macht das ganze Register unlesbar.
            return Vec::new();
        };
        gruppen.push(Gruppe {
            id: id.to_string(),
            name: name.to_string(),
        });
    }
    gruppen
}

fn speichern(gruppen: &[Gruppe]) -> Ergebnis<()> {
    let register = Register {
        schema_version: 1,
        gruppen: gruppen.to_vec(),
    };
    atomar_schreiben(&pfad(), &serde_json::to_string_pretty(&register)?)?;
    Ok(())
}

fn name_pruefen(name: &str, gruppen: &[Gruppe], eigene_id: Option<&str>) -> Ergebnis<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX {
        return Err(GruppenFehler::NameFehler(format!(
            "Der Name muss 1 bis {NAME_MAX} Zeichen lang sein."
        )));
    }
    let gefaltet = falten(name);
    if gruppen
        .iter()
        .any(|g| Some(g.id.as_str()) != eigene_id && falten(&g.name) == gefaltet)
    {
        return Err(GruppenFehler::NameVergeben(name.to_string()));
    }
    Ok(name.to_string())
}

pub fn existiert(id: &str) -> bool {
    id_muster().is_match(id) && laden().iter().any(|g| g.id == id)
}

pub fn anlegen(name: &str) -> Ergebnis<Gruppe> {
    let _sperre = sperre().lock().unwrap_or_else(|e| e.into_inner());
    let gruppen = laden();
    let name = name_pruefen(name, &gruppen, None)?;
    let vorhanden: std::collections::HashSet<&str> =
        gruppen.iter().map(|g| g.id.as_str()).collect();
    let neu = loop {
        let uuid = uuid::Uuid::new_v4().simple().to_string();
        let kandidat = format!("g-{}", &uuid[..8]);
        if !vorhanden.contains(kandidat.as_str()) {
            break kandidat;
        }
    };
    let gruppe = Gruppe { id: neu, name };
    let mut alle = gruppen;
    alle.push(gruppe.clone());
    speichern(&alle)?;
    Ok(gruppe)
}

pub fn umbenennen(id: &str, name: &str) -> Ergebnis<Gruppe> {
    let _sperre = sperre().lock().unwrap_or_else(|e| e.into_inner());
    let mut gruppen = laden();
    if !id_muster().is_match(id) {
        return Err(GruppenFehler::GruppeUnbekannt);
    }
    let index = gruppen
        .iter()
        .position(|g| g.id == id)
        .ok_or(GruppenFehler::GruppeUnbekannt)?;
    gruppen[index].name = name_pruefen(name, &gruppen, Some(id))?;
    speichern(&gruppen)?;
    Ok(gruppen[index].clone())
}

/// Löscht die Gruppe und setzt sie bei allen Projekten auf `None`. Liefert die Anzahl.
pub fn loeschen(id: &str) -> Ergebnis<usize> {
    let _sperre = sperre().lock().unwrap_or_else(|e| e.into_inner());
    let gruppen = laden();
    if !id_muster().is_match(id) || !gruppen.iter().any(|g| g.id == id) {
        return Err(GruppenFehler::GruppeUnbekannt);
    }
    let mut verschoben = 0;
    for p in Projekt::alle() {
        let Ok(mut m) = p.meta() else {
            continue;
        };
        if m.gruppe.as_deref() == Some(id) {
            m.gruppe = None;
            p.meta_speichern(&m)?;
            verschoben += 1;
        }
    }
    let rest: Vec<Gruppe> = gruppen.into_iter().filter(|g| g.id != id).collect();
    speichern(&rest)?;
    Ok(verschoben)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn register_leer_und_kaputt() {
        let _s = Sandkasten::neu();
        assert!(laden().is_empty());
        std::fs::create_dir_all(projekte_ordner()).unwrap();
        std::fs::write(pfad(), "{kaputt").unwrap();
        assert!(laden().is_empty());
        std::fs::write(pfad(), r#"{"gruppen":[{"id":"g-00000000"}]}"#).unwrap();
        assert!(laden().is_empty());
    }

    #[test]
    fn anlegen_und_existiert() {
        let _s = Sandkasten::neu();
        let g = anlegen("  Schularbeit  ").unwrap();
        assert_eq!(g.name, "Schularbeit");
        assert_eq!(g.id.len(), 10);
        assert!(g.id.starts_with("g-"));
        assert!(existiert(&g.id));
        assert!(!existiert("g-../../x"));
        assert_eq!(laden(), vec![g]);
    }

    #[test]
    fn namensregeln() {
        let _s = Sandkasten::neu();
        anlegen("Mathe").unwrap();
        for schlecht in ["", "   ", &"x".repeat(61)] {
            assert!(matches!(
                anlegen(schlecht),
                Err(GruppenFehler::NameFehler(_))
            ));
        }
        assert!(matches!(
            anlegen("MATHE"),
            Err(GruppenFehler::NameVergeben(_))
        ));
        assert_eq!(anlegen(&"x".repeat(60)).unwrap().name, "x".repeat(60));
    }

    #[test]
    fn umbenennen_regeln() {
        let _s = Sandkasten::neu();
        let a = anlegen("Mathe").unwrap();
        anlegen("Physik").unwrap();
        assert_eq!(umbenennen(&a.id, "MATHE").unwrap().name, "MATHE");
        assert!(matches!(
            umbenennen(&a.id, "physik"),
            Err(GruppenFehler::NameVergeben(_))
        ));
        assert!(matches!(
            umbenennen("g-00000000", "Neu"),
            Err(GruppenFehler::GruppeUnbekannt)
        ));
        assert!(matches!(
            umbenennen("../x", "Neu"),
            Err(GruppenFehler::GruppeUnbekannt)
        ));
    }

    #[test]
    fn loeschen_verschiebt_projekte() {
        let _s = Sandkasten::neu();
        let g = anlegen("Mathe").unwrap();
        let p = Projekt::anlegen("Eins").unwrap();
        let mut m = p.meta().unwrap();
        m.gruppe = Some(g.id.clone());
        p.meta_speichern(&m).unwrap();
        Projekt::anlegen("Zwei").unwrap();
        assert_eq!(loeschen(&g.id).unwrap(), 1);
        assert_eq!(Projekt::laden("eins").unwrap().meta().unwrap().gruppe, None);
        assert!(laden().is_empty());
        assert!(matches!(
            loeschen(&g.id),
            Err(GruppenFehler::GruppeUnbekannt)
        ));
    }

    #[test]
    fn loeschen_unbekannte_kennung() {
        let _s = Sandkasten::neu();
        for schlecht in ["g-00000000", "../x", ""] {
            assert!(matches!(
                loeschen(schlecht),
                Err(GruppenFehler::GruppeUnbekannt)
            ));
        }
    }

    #[test]
    fn loeschen_laesst_andere_unveraendert() {
        let _s = Sandkasten::neu();
        let g = anlegen("Mathe").unwrap();
        let h = anlegen("Physik").unwrap();
        let p = Projekt::anlegen("Eins").unwrap();
        let q = Projekt::anlegen("Zwei").unwrap();
        for (proj, gr) in [(&p, &g), (&q, &h)] {
            let mut m = proj.meta().unwrap();
            m.gruppe = Some(gr.id.clone());
            proj.meta_speichern(&m).unwrap();
        }
        let vorher = Projekt::laden("zwei").unwrap().meta().unwrap();
        assert_eq!(loeschen(&g.id).unwrap(), 1);
        assert_eq!(Projekt::laden("zwei").unwrap().meta().unwrap(), vorher);
        let nachher = Projekt::laden("eins").unwrap().meta().unwrap();
        assert_eq!(nachher.gruppe, None);
        assert_eq!(nachher.name, "Eins");
        assert_eq!(laden(), vec![h]);
    }
}
