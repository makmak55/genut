//! Gruppierte und sortierte Projektliste (`GET /api/projektliste`).

use crate::faecher;
use crate::gruppen;
use crate::text::falten;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

pub const MODI: [&str; 3] = ["gruppen", "fach", "keine"];
pub const SORTIERUNGEN: [&str; 3] = ["name", "gebaut", "fach"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ListenFehler {
    #[error("Ungültiger Modus oder ungültige Sortierung")]
    Ungueltig,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Abschnitt {
    pub id: String,
    pub titel: String,
    pub art: String,
    pub anzahl: usize,
    pub projekte: Vec<Value>,
}

fn feld<'a>(p: &'a Value, name: &str) -> &'a str {
    p.get(name).and_then(Value::as_str).unwrap_or("")
}

/// Gültiger Fach-Schlüssel (alte Werte umgesetzt) oder None.
fn fach_schluessel(p: &Value) -> Option<&'static str> {
    let k = p.get("fach").and_then(Value::as_str)?;
    let k = faecher::ALTE_FAECHER.get(k).copied().unwrap_or(k);
    faecher::FAECHER.get_key_value(k).map(|(key, _)| *key)
}

fn nach_gebaut(projekte: &[Value]) -> Vec<Value> {
    let (mut mit, mut ohne): (Vec<Value>, Vec<Value>) = projekte
        .iter()
        .cloned()
        .partition(|p| !feld(p, "letzter_build").is_empty());
    mit.sort_by(|a, b| feld(a, "slug").cmp(feld(b, "slug")));
    mit.sort_by(|a, b| feld(b, "letzter_build").cmp(feld(a, "letzter_build")));
    ohne.sort_by_key(|p| (falten(feld(p, "name")), feld(p, "slug").to_string()));
    mit.extend(ohne);
    mit
}

fn nach_name(projekte: &[Value]) -> Vec<Value> {
    let mut liste = projekte.to_vec();
    liste.sort_by_key(|p| (falten(feld(p, "name")), feld(p, "slug").to_string()));
    liste
}

fn nach_fach(projekte: &[Value]) -> Vec<Value> {
    let mut liste = projekte.to_vec();
    liste.sort_by_key(|p| {
        let k = fach_schluessel(p);
        (
            k.is_none(),
            k.map(|k| falten(faecher::fach(k).name)).unwrap_or_default(),
            falten(feld(p, "name")),
            feld(p, "slug").to_string(),
        )
    });
    liste
}

fn sortieren(projekte: &[Value], sortierung: &str) -> Vec<Value> {
    match sortierung {
        "name" => nach_name(projekte),
        "fach" => nach_fach(projekte),
        _ => nach_gebaut(projekte),
    }
}

fn abschnitt(
    id: impl Into<String>,
    titel: impl Into<String>,
    art: &str,
    liste: Vec<Value>,
) -> Abschnitt {
    Abschnitt {
        id: id.into(),
        titel: titel.into(),
        art: art.to_string(),
        anzahl: liste.len(),
        projekte: liste,
    }
}

/// `projekte` sind fertige Übersichten (wie `GET /api/projekte`).
pub fn abschnitte(
    projekte: &[Value],
    modus: &str,
    sortierung: &str,
) -> Result<Vec<Abschnitt>, ListenFehler> {
    if !MODI.contains(&modus) || !SORTIERUNGEN.contains(&sortierung) {
        return Err(ListenFehler::Ungueltig);
    }
    if modus == "keine" {
        return Ok(vec![abschnitt(
            "alle",
            "Alle Projekte",
            "alle",
            sortieren(projekte, sortierung),
        )]);
    }
    if modus == "fach" {
        let mut je: HashMap<&'static str, Vec<Value>> = HashMap::new();
        let mut ohne_fach: Vec<Value> = Vec::new();
        for p in projekte {
            match fach_schluessel(p) {
                Some(k) => je.entry(k).or_default().push(p.clone()),
                None => ohne_fach.push(p.clone()),
            }
        }
        let mut schluessel: Vec<&'static str> = je.keys().copied().collect();
        schluessel.sort_by_key(|k| (falten(faecher::fach(k).name), *k));
        let mut res: Vec<Abschnitt> = schluessel
            .into_iter()
            .map(|k| {
                abschnitt(
                    k,
                    faecher::fach(k).name,
                    "fach",
                    sortieren(&je[k], sortierung),
                )
            })
            .collect();
        if !ohne_fach.is_empty() {
            res.push(abschnitt(
                "ohne",
                "Ohne Fach",
                "ohne",
                sortieren(&ohne_fach, sortierung),
            ));
        }
        return Ok(res);
    }

    let mut eigene = gruppen::laden();
    eigene.sort_by_key(|g| (falten(&g.name), g.id.clone()));
    let bekannt: std::collections::HashSet<&str> = eigene.iter().map(|g| g.id.as_str()).collect();
    let mut inhalt: HashMap<String, Vec<Value>> =
        eigene.iter().map(|g| (g.id.clone(), Vec::new())).collect();
    let mut ohne: Vec<Value> = Vec::new();
    for p in projekte {
        let g = feld(p, "gruppe");
        if bekannt.contains(g) {
            inhalt.get_mut(g).expect("angelegt").push(p.clone());
        } else {
            ohne.push(p.clone());
        }
    }
    let mut res: Vec<Abschnitt> = eigene
        .iter()
        .map(|g| {
            abschnitt(
                g.id.clone(),
                g.name.clone(),
                "gruppe",
                sortieren(&inhalt[&g.id], sortierung),
            )
        })
        .collect();
    if !ohne.is_empty() || eigene.is_empty() {
        res.push(abschnitt(
            "ohne",
            "Ohne Gruppe",
            "ohne",
            sortieren(&ohne, sortierung),
        ));
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(name: &str, slug: &str, fach: &str, gruppe: Option<&str>, build: Option<&str>) -> Value {
        json!({
            "name": name,
            "slug": slug,
            "fach": fach,
            "gruppe": gruppe,
            "letzter_build": build,
        })
    }

    fn namen(a: &Abschnitt) -> Vec<&str> {
        a.projekte
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn name_ohne_gross_klein_umlaut_und_eszett() {
        let projekte: Vec<Value> = [
            "zebra",
            "Äpfel",
            "Banane",
            "apfelsaft",
            "Straße",
            "strasse x",
            "Strand",
            "Ökonomie",
            "Olive",
        ]
        .iter()
        .map(|n| p(n, &n.to_lowercase(), "mathe", None, None))
        .collect();
        let [a] = abschnitte(&projekte, "keine", "name")
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(a.id, "alle");
        assert_eq!(a.art, "alle");
        assert_eq!(
            namen(&a),
            [
                "Äpfel",
                "apfelsaft",
                "Banane",
                "Ökonomie",
                "Olive",
                "Strand",
                "Straße",
                "strasse x",
                "zebra"
            ]
        );
    }

    #[test]
    fn gebaut_absteigend_ohne_build_am_ende() {
        let projekte = vec![
            p("Alt", "alt", "mathe", None, Some("2026-01-01T10:00:00")),
            p("Neu", "neu", "mathe", None, Some("2026-03-01T10:00:00")),
            p("Mitte", "mitte", "mathe", None, Some("2026-02-01T10:00:00")),
            p("Zeta", "zeta", "mathe", None, None),
            p("alpha", "alpha", "mathe", None, None),
        ];
        let [a] = abschnitte(&projekte, "keine", "gebaut")
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(namen(&a), ["Neu", "Mitte", "Alt", "alpha", "Zeta"]);
    }

    #[test]
    fn fach_nach_fachname_dann_name() {
        let projekte = vec![
            p("Zwei", "zwei", "physik", None, None),
            p("Eins", "eins", "physik", None, None),
            p("Mathe B", "mathe-b", "mathe", None, None),
            p("Mathe A", "mathe-a", "mathe", None, None),
            p("Deutsch 1", "deutsch-1", "deutsch", None, None),
        ];
        let [a] = abschnitte(&projekte, "keine", "fach")
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(
            namen(&a),
            ["Deutsch 1", "Mathe A", "Mathe B", "Eins", "Zwei"]
        );
    }

    #[test]
    fn modus_fach_nur_faecher_mit_projekten() {
        let projekte = vec![
            p("P1", "p1", "physik", None, None),
            p("M1", "m1", "mathe", None, None),
            p("M2", "m2", "mathe", None, None),
        ];
        let ab = abschnitte(&projekte, "fach", "name").unwrap();
        let eintraege: Vec<(&str, &str, &str, usize)> = ab
            .iter()
            .map(|a| (a.id.as_str(), a.titel.as_str(), a.art.as_str(), a.anzahl))
            .collect();
        assert_eq!(
            eintraege,
            [
                ("mathe", "Mathematik", "fach", 2),
                ("physik", "Physik", "fach", 1)
            ]
        );
        assert_eq!(namen(&ab[0]), ["M1", "M2"]);
    }

    #[test]
    fn modus_keine_ein_abschnitt_alle() {
        let projekte = vec![
            p("A", "a", "mathe", Some("g-1"), None),
            p("B", "b", "physik", None, None),
        ];
        let ab = abschnitte(&projekte, "keine", "name").unwrap();
        assert_eq!(ab.len(), 1);
        assert_eq!(ab[0].id, "alle");
        assert_eq!(ab[0].anzahl, 2);
    }

    #[test]
    fn ungueltige_parameter() {
        for (modus, sortierung) in [
            ("quatsch", "name"),
            ("keine", "quatsch"),
            ("", "name"),
            ("GRUPPEN", "name"),
        ] {
            assert_eq!(
                abschnitte(&[], modus, sortierung),
                Err(ListenFehler::Ungueltig)
            );
        }
    }

    #[test]
    fn gleichstand_stabil_nach_slug() {
        let projekte = vec![
            p("Gleich", "gleich", "mathe", None, None),
            p("gleich", "gleich-2", "mathe", None, None),
            p("Gleich", "gleich-3", "mathe", None, None),
        ];
        for (modus, sortierung) in [("keine", "name"), ("keine", "fach"), ("fach", "name")] {
            let ab = abschnitte(&projekte, modus, sortierung).unwrap();
            let slugs: Vec<&str> = ab[0]
                .projekte
                .iter()
                .map(|p| p["slug"].as_str().unwrap())
                .collect();
            assert_eq!(slugs, ["gleich", "gleich-2", "gleich-3"]);
        }
    }

    #[test]
    fn altes_fach_wird_abgebildet() {
        let projekte = vec![
            p("Rest", "rest", "netzwerk", None, None),
            p("Mathe", "mathe", "mathe", None, None),
        ];
        let ab = abschnitte(&projekte, "fach", "name").unwrap();
        let ids: Vec<&str> = ab.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["mathe", "nscs"]);
    }
}
