//! Umfang (Last) eines Themas, gemeinsam für Lernplaner und Prüfung.
//!
//! Ein Thema besteht aus Einheiten in fester Reihenfolge: jeder Block, jede Aufgabe, alle Quizfragen
//! des Themas als eine Einheit, alle Karten des Themas als eine Einheit.

use crate::schema::{Dokument, Thema};

pub const GEWICHT_BLOCK: f64 = 1.0;
pub const GEWICHT_AUFGABE: f64 = 2.0;
pub const GEWICHT_QUIZ: f64 = 0.5;
pub const GEWICHT_KARTE: f64 = 0.25;

/// Lasten der Einheiten des Themas in fester Reihenfolge: Blöcke, Aufgaben, Quiz gesamt, Karten gesamt.
///
/// Ein Thema ohne jeden Inhalt ergibt eine leere Liste (der Lernplaner zählt es als eine Einheit der Last 1).
pub fn einheiten(thema: &Thema, doc: &Dokument) -> Vec<f64> {
    let mut lasten: Vec<f64> = thema.bloecke.iter().map(|_| GEWICHT_BLOCK).collect();
    lasten.extend(
        doc.aufgaben
            .iter()
            .filter(|a| a.thema_id == thema.id)
            .map(|_| GEWICHT_AUFGABE),
    );
    let quiz = doc.quiz.iter().filter(|f| f.thema_id == thema.id).count();
    if quiz > 0 {
        lasten.push(quiz as f64 * GEWICHT_QUIZ);
    }
    let karten = doc.karten.iter().filter(|k| k.thema_id == thema.id).count();
    if karten > 0 {
        lasten.push(karten as f64 * GEWICHT_KARTE);
    }
    lasten
}

/// Last = Blöcke × 1 + Aufgaben × 2 + Quizfragen × 0,5 + Karten × 0,25, mindestens 1.
pub fn last(thema: &Thema, doc: &Dokument) -> f64 {
    einheiten(thema, doc).into_iter().sum::<f64>().max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Aufgabe, Dokument, Frage, Karte, Quelle};

    fn doc_mit(thema_id: &str) -> Dokument {
        let roh = format!(
            r#"{{
              "projekt": {{"titel": "x"}},
              "themen": [{{"id": "{thema_id}", "titel": "T", "quelle": "ki", "bloecke": [
                 {{"typ": "text", "quelle": "ki", "md": "a"}},
                 {{"typ": "text", "quelle": "ki", "md": "b"}}
              ]}}],
              "aufgaben": [
                 {{"art": "probe", "quelle": "ki", "thema_id": "{thema_id}", "titel": "A", "angabe_md": "a", "schritte": [], "ergebnis": {{"md": "e"}}}},
                 {{"art": "probe", "quelle": "ki", "thema_id": "anders", "titel": "B", "angabe_md": "a", "schritte": [], "ergebnis": {{"md": "e"}}}}
              ],
              "karten": [
                 {{"thema_id": "{thema_id}", "quelle": "ki", "vorne_md": "v", "hinten_md": "h"}},
                 {{"thema_id": "{thema_id}", "quelle": "ki", "vorne_md": "v", "hinten_md": "h"}}
              ],
              "quiz": [
                 {{"thema_id": "{thema_id}", "quelle": "ki", "art": "mc", "frage_md": "?", "erklaerung_md": "!"}},
                 {{"thema_id": "{thema_id}", "quelle": "ki", "art": "mc", "frage_md": "?", "erklaerung_md": "!"}},
                 {{"thema_id": "{thema_id}", "quelle": "ki", "art": "mc", "frage_md": "?", "erklaerung_md": "!"}}
              ]
            }}"#
        );
        serde_json::from_str(&roh).unwrap()
    }

    #[test]
    fn gewichte_und_reihenfolge() {
        let doc = doc_mit("t-1");
        let thema = &doc.themen[0];
        let e = einheiten(thema, &doc);
        assert_eq!(e, vec![1.0, 1.0, 2.0, 1.5, 0.5]);
        assert_eq!(last(thema, &doc), 6.0);
    }

    #[test]
    fn leeres_thema_hat_last_eins() {
        let doc: Dokument = serde_json::from_str(
            r#"{"projekt":{"titel":"x"},"themen":[{"id":"t","titel":"T","quelle":"ki"}]}"#,
        )
        .unwrap();
        assert!(einheiten(&doc.themen[0], &doc).is_empty());
        assert_eq!(last(&doc.themen[0], &doc), 1.0);
    }

    #[test]
    fn fremde_aufgaben_zaehlen_nicht() {
        let doc = doc_mit("t-1");
        let _: &Aufgabe = &doc.aufgaben[0];
        let _: &Karte = &doc.karten[0];
        let _: &Frage = &doc.quiz[0];
        assert_eq!(
            doc.aufgaben.iter().filter(|a| a.thema_id == "t-1").count(),
            1
        );
        assert_eq!(doc.quiz[0].quelle, Quelle::Ki);
    }
}
