//! Patches der KI anwenden, IDs vergeben, Elemente ersetzen/löschen.

use crate::schema::{
    Aufgabe, Block, Dokument, Frage, Karte, NeueAufgabe, NeueFrage, NeueKarte, Patch, Thema,
};
use std::collections::{HashMap, HashSet};

pub fn neue_id(praefix: &str, vergeben: &mut HashSet<String>) -> String {
    loop {
        let uuid = uuid::Uuid::new_v4().simple().to_string();
        let id = format!("{praefix}-{}", &uuid[..8]);
        if vergeben.insert(id.clone()) {
            return id;
        }
    }
}

pub fn alle_ids(doc: &Dokument) -> HashSet<String> {
    let mut ids = HashSet::new();
    for t in &doc.themen {
        ids.insert(t.id.clone());
        ids.extend(t.bloecke.iter().map(|b| b.id().to_string()));
    }
    for a in &doc.aufgaben {
        ids.insert(a.id.clone());
        ids.extend(
            a.schritte
                .iter()
                .flat_map(|s| s.bloecke.iter())
                .map(|b| b.id().to_string()),
        );
    }
    ids.extend(doc.karten.iter().map(|k| k.id.clone()));
    ids.extend(doc.quiz.iter().map(|q| q.id.clone()));
    ids
}

fn block_ids(bloecke: &mut [Block], vergeben: &mut HashSet<String>) {
    for b in bloecke {
        *b.id_mut() = neue_id("b", vergeben);
        b.pruefung_mut().take();
        *b.gesperrt_mut() = false;
    }
}

fn aufgabe_ids(a: &mut Aufgabe, vergeben: &mut HashSet<String>) {
    if a.id.is_empty() {
        a.id = neue_id("a", vergeben);
    }
    for s in &mut a.schritte {
        block_ids(&mut s.bloecke, vergeben);
    }
}

/// Referenzfehler, die die KI korrigieren muss. Leere Liste = Patch ist anwendbar.
pub fn patch_fehler(doc: &Dokument, patch: &Patch) -> Vec<String> {
    let themen: HashSet<&str> = doc.themen.iter().map(|t| t.id.as_str()).collect();
    let refs: Vec<&str> = patch
        .neue_themen
        .iter()
        .map(|t| t.referenz.as_str())
        .collect();
    let mut fehler = Vec::new();
    let eindeutig: HashSet<&str> = refs.iter().copied().collect();
    if refs.len() != eindeutig.len() {
        fehler.push("ref-Werte in neue_themen sind nicht eindeutig".to_string());
    }
    let gueltig: HashSet<&str> = themen.union(&eindeutig).copied().collect();
    for nb in &patch.neue_bloecke {
        if !themen.contains(nb.thema_id.as_str()) {
            let mut bestehende: Vec<&str> = themen.iter().copied().collect();
            bestehende.sort();
            fehler.push(format!(
                "neue_bloecke: thema_id {:?} gibt es nicht (bestehende: {bestehende:?})",
                nb.thema_id
            ));
        }
    }
    for a in &patch.neue_aufgaben {
        if !gueltig.contains(a.thema_ref.as_str()) {
            fehler.push(format!(
                "neue_aufgaben {:?}: thema_ref {:?} unbekannt",
                a.titel, a.thema_ref
            ));
        }
    }
    for k in &patch.neue_karten {
        if !gueltig.contains(k.thema_ref.as_str()) {
            fehler.push(format!(
                "neue_karten: thema_ref {:?} unbekannt",
                k.thema_ref
            ));
        }
    }
    for q in &patch.neue_fragen {
        if !gueltig.contains(q.thema_ref.as_str()) {
            fehler.push(format!(
                "neue_fragen: thema_ref {:?} unbekannt",
                q.thema_ref
            ));
        }
    }
    fehler
}

impl NeueAufgabe {
    pub fn in_aufgabe(self) -> Aufgabe {
        Aufgabe {
            id: String::new(),
            art: self.art,
            quelle: self.quelle,
            foto: self.foto,
            thema_id: String::new(),
            titel: self.titel,
            schwierigkeit: self.schwierigkeit,
            angabe_md: self.angabe_md,
            rechenaufgabe: self.rechenaufgabe,
            schritte: self.schritte,
            ergebnis: self.ergebnis,
            gesperrt: self.gesperrt,
            pruefung: self.pruefung,
        }
    }

    pub fn thema_ref(&self) -> &str {
        &self.thema_ref
    }
}

impl NeueKarte {
    pub fn in_karte(self) -> Karte {
        Karte {
            id: String::new(),
            thema_id: String::new(),
            quelle: self.quelle,
            vorne_md: self.vorne_md,
            hinten_md: self.hinten_md,
            gesperrt: self.gesperrt,
            pruefung: self.pruefung,
        }
    }

    pub fn thema_ref(&self) -> &str {
        &self.thema_ref
    }
}

impl NeueFrage {
    pub fn in_frage(self) -> Frage {
        Frage {
            id: String::new(),
            thema_id: String::new(),
            quelle: self.quelle,
            art: self.art,
            frage_md: self.frage_md,
            optionen: self.optionen,
            richtig: self.richtig,
            wahr: self.wahr,
            erklaerung_md: self.erklaerung_md,
            check: self.check,
            gesperrt: self.gesperrt,
            pruefung: self.pruefung,
        }
    }

    pub fn thema_ref(&self) -> &str {
        &self.thema_ref
    }
}

/// Wendet einen (vorher mit [`patch_fehler`] geprüften) Patch an. Gibt die IDs der neuen
/// Elemente der obersten Ebene zurück (Blöcke in Themen, Aufgaben, Karten, Fragen).
pub fn patch_anwenden(doc: &mut Dokument, patch: Patch) -> HashSet<String> {
    let mut vergeben = alle_ids(doc);
    let mut neu: HashSet<String> = HashSet::new();
    if let Some(kopf) = patch.projekt {
        if doc.themen.is_empty() {
            doc.projekt.titel = if kopf.titel.is_empty() {
                doc.projekt.titel.clone()
            } else {
                kopf.titel
            };
            doc.projekt.untertitel = kopf.untertitel;
        }
    }
    let mut ref_zu_id: HashMap<String, String> = doc
        .themen
        .iter()
        .map(|t| (t.id.clone(), t.id.clone()))
        .collect();
    for nt in patch.neue_themen {
        let id = neue_id("t", &mut vergeben);
        let mut thema = Thema {
            id,
            titel: nt.titel,
            kurz: nt.kurz,
            quelle: nt.quelle,
            bloecke: nt.bloecke,
        };
        block_ids(&mut thema.bloecke, &mut vergeben);
        neu.extend(thema.bloecke.iter().map(|b| b.id().to_string()));
        ref_zu_id.insert(nt.referenz, thema.id.clone());
        doc.themen.push(thema);
    }
    for nb in patch.neue_bloecke {
        let Some(thema) = doc.themen.iter_mut().find(|t| t.id == nb.thema_id) else {
            continue; // patch_fehler hat das schon gemeldet
        };
        let mut block = nb.block;
        block_ids(std::slice::from_mut(&mut block), &mut vergeben);
        let pos = nb
            .nach_block_id
            .as_deref()
            .and_then(|ziel| thema.bloecke.iter().position(|b| b.id() == ziel))
            .map(|i| i + 1)
            .unwrap_or(thema.bloecke.len());
        thema.bloecke.insert(pos, block);
        neu.insert(thema.bloecke[pos].id().to_string());
    }
    for na in patch.neue_aufgaben {
        let thema_id = ref_zu_id.get(na.thema_ref()).cloned().unwrap_or_default();
        let mut a = na.in_aufgabe();
        a.thema_id = thema_id;
        if a.art == crate::schema::AufgabeArt::Probe {
            a.quelle = crate::schema::Quelle::Ki;
        }
        aufgabe_ids(&mut a, &mut vergeben);
        neu.insert(a.id.clone());
        doc.aufgaben.push(a);
    }
    for nk in patch.neue_karten {
        let thema_id = ref_zu_id.get(nk.thema_ref()).cloned().unwrap_or_default();
        let mut k = nk.in_karte();
        k.id = neue_id("k", &mut vergeben);
        k.thema_id = thema_id;
        neu.insert(k.id.clone());
        doc.karten.push(k);
    }
    for nq in patch.neue_fragen {
        let thema_id = ref_zu_id.get(nq.thema_ref()).cloned().unwrap_or_default();
        let mut q = nq.in_frage();
        q.id = neue_id("q", &mut vergeben);
        q.thema_id = thema_id;
        neu.insert(q.id.clone());
        doc.quiz.push(q);
    }
    neu
}

// ---------------------------------------------------------------- Einzelne Elemente

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    Block,
    Aufgabe,
    Karte,
    Frage,
    Thema,
}

impl Art {
    pub fn as_str(self) -> &'static str {
        match self {
            Art::Block => "block",
            Art::Aufgabe => "aufgabe",
            Art::Karte => "karte",
            Art::Frage => "frage",
            Art::Thema => "thema",
        }
    }
}

/// Wo ein Element im Dokument liegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Thema(usize),
    Block(usize, usize),
    Aufgabe(usize),
    Karte(usize),
    Frage(usize),
}

impl Position {
    pub fn art(self) -> Art {
        match self {
            Position::Thema(_) => Art::Thema,
            Position::Block(..) => Art::Block,
            Position::Aufgabe(_) => Art::Aufgabe,
            Position::Karte(_) => Art::Karte,
            Position::Frage(_) => Art::Frage,
        }
    }
}

pub fn position(doc: &Dokument, id: &str) -> Option<Position> {
    for (ti, t) in doc.themen.iter().enumerate() {
        if t.id == id {
            return Some(Position::Thema(ti));
        }
        if let Some(bi) = t.bloecke.iter().position(|b| b.id() == id) {
            return Some(Position::Block(ti, bi));
        }
    }
    if let Some(i) = doc.aufgaben.iter().position(|a| a.id == id) {
        return Some(Position::Aufgabe(i));
    }
    if let Some(i) = doc.karten.iter().position(|k| k.id == id) {
        return Some(Position::Karte(i));
    }
    if let Some(i) = doc.quiz.iter().position(|q| q.id == id) {
        return Some(Position::Frage(i));
    }
    None
}

/// Element als JSON mit seiner Art (für `GET /api/projekte/{slug}/elemente/{id}`).
pub fn element_json(doc: &Dokument, id: &str) -> Option<(Art, serde_json::Value)> {
    let pos = position(doc, id)?;
    let wert = match pos {
        Position::Thema(i) => serde_json::to_value(&doc.themen[i]),
        Position::Block(t, b) => serde_json::to_value(&doc.themen[t].bloecke[b]),
        Position::Aufgabe(i) => serde_json::to_value(&doc.aufgaben[i]),
        Position::Karte(i) => serde_json::to_value(&doc.karten[i]),
        Position::Frage(i) => serde_json::to_value(&doc.quiz[i]),
    }
    .ok()?;
    Some((pos.art(), wert))
}

/// Element, das ersetzt werden soll.
#[derive(Debug, Clone)]
pub enum Ersetzung {
    Block(Block),
    Aufgabe(Box<Aufgabe>),
    Karte(Karte),
    Frage(Frage),
}

/// Ersetzt ein Element; ID und Thema-Zuordnung bleiben, Prüfstatus wird zurückgesetzt.
pub fn ersetzen(doc: &mut Dokument, id: &str, neu: Ersetzung) -> Result<(), String> {
    let pos = position(doc, id).ok_or_else(|| id.to_string())?;
    let mut vergeben = alle_ids(doc);
    match (pos, neu) {
        (Position::Block(ti, bi), Ersetzung::Block(mut block)) => {
            let alt = &doc.themen[ti].bloecke[bi];
            if alt.typ() != block.typ() {
                return Err(format!(
                    "Typ darf sich nicht ändern ({} → {})",
                    alt.typ(),
                    block.typ()
                ));
            }
            *block.id_mut() = id.to_string();
            block.pruefung_mut().take();
            *block.gesperrt_mut() = false;
            doc.themen[ti].bloecke[bi] = block;
        }
        (Position::Aufgabe(i), Ersetzung::Aufgabe(mut a)) => {
            a.id = id.to_string();
            a.thema_id = doc.aufgaben[i].thema_id.clone();
            for s in &mut a.schritte {
                block_ids(&mut s.bloecke, &mut vergeben);
            }
            a.pruefung = None;
            a.gesperrt = false;
            doc.aufgaben[i] = *a;
        }
        (Position::Karte(i), Ersetzung::Karte(mut k)) => {
            k.id = id.to_string();
            k.thema_id = doc.karten[i].thema_id.clone();
            k.pruefung = None;
            k.gesperrt = false;
            doc.karten[i] = k;
        }
        (Position::Frage(i), Ersetzung::Frage(mut q)) => {
            q.id = id.to_string();
            q.thema_id = doc.quiz[i].thema_id.clone();
            q.pruefung = None;
            q.gesperrt = false;
            doc.quiz[i] = q;
        }
        _ => return Err("Themen werden nicht ersetzt".to_string()),
    }
    Ok(())
}

/// Löscht ein Element; beim Thema gehen Aufgaben, Karten und Quizfragen mit.
pub fn loeschen(doc: &mut Dokument, id: &str) -> Result<(), ()> {
    let pos = position(doc, id).ok_or(())?;
    match pos {
        Position::Thema(i) => {
            doc.themen.remove(i);
            doc.aufgaben.retain(|a| a.thema_id != id);
            doc.karten.retain(|k| k.thema_id != id);
            doc.quiz.retain(|q| q.thema_id != id);
        }
        Position::Block(t, b) => {
            doc.themen[t].bloecke.remove(b);
        }
        Position::Aufgabe(i) => {
            doc.aufgaben.remove(i);
        }
        Position::Karte(i) => {
            doc.karten.remove(i);
        }
        Position::Frage(i) => {
            doc.quiz.remove(i);
        }
    }
    Ok(())
}

/// Setzt die Sperre eines Elements (vom Nutzer geändert = gesperrt).
pub fn set_gesperrt(doc: &mut Dokument, id: &str, wert: bool) {
    match position(doc, id) {
        Some(Position::Block(t, b)) => *doc.themen[t].bloecke[b].gesperrt_mut() = wert,
        Some(Position::Aufgabe(i)) => doc.aufgaben[i].gesperrt = wert,
        Some(Position::Karte(i)) => doc.karten[i].gesperrt = wert,
        Some(Position::Frage(i)) => doc.quiz[i].gesperrt = wert,
        _ => {}
    }
}

/// Vergibt fehlende IDs (z. B. nach Bearbeitung im JSON-Editor).
pub fn ids_vergeben(doc: &mut Dokument) {
    let mut vergeben = alle_ids(doc);
    vergeben.remove("");
    for t in &mut doc.themen {
        if t.id.is_empty() {
            t.id = neue_id("t", &mut vergeben);
        }
        for b in &mut t.bloecke {
            if b.id().is_empty() {
                *b.id_mut() = neue_id("b", &mut vergeben);
            }
        }
    }
    for a in &mut doc.aufgaben {
        if a.id.is_empty() {
            a.id = neue_id("a", &mut vergeben);
        }
        for s in &mut a.schritte {
            for b in &mut s.bloecke {
                if b.id().is_empty() {
                    *b.id_mut() = neue_id("b", &mut vergeben);
                }
            }
        }
    }
    for k in &mut doc.karten {
        if k.id.is_empty() {
            k.id = neue_id("k", &mut vergeben);
        }
    }
    for q in &mut doc.quiz {
        if q.id.is_empty() {
            q.id = neue_id("q", &mut vergeben);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Block, Dokument, Patch, ProjektKopf, Quelle, TextBlock};

    fn fixture() -> Dokument {
        serde_json::from_str(include_str!("../tests/fixtures/integral/inhalt.json")).unwrap()
    }

    fn patch_fixture() -> Patch {
        serde_json::from_value(serde_json::json!({
            "projekt": {"titel": "Integrale", "untertitel": "SA 1"},
            "neue_themen": [{"ref": "T1", "titel": "Grundlagen", "quelle": "foto",
                             "bloecke": [{"typ": "text", "quelle": "foto", "md": "Hallo"}]}],
            "neue_aufgaben": [{"thema_ref": "T1", "art": "probe", "quelle": "foto", "titel": "A", "angabe_md": "x",
                               "schritte": [{"titel": "s", "quelle": "ki", "bloecke": [{"typ": "text", "quelle": "ki", "md": "y"}]}],
                               "ergebnis": {"md": "1", "check": {"art": "gleich", "ausdruck": "1", "erwartet": "1"}}}],
            "neue_karten": [{"thema_ref": "T1", "quelle": "ki", "vorne_md": "v", "hinten_md": "h"}],
        }))
        .unwrap()
    }

    #[test]
    fn erster_patch() {
        let mut doc = Dokument::neu("leer", crate::schema::Fach::Mathe);
        let p = patch_fixture();
        assert!(patch_fehler(&doc, &p).is_empty());
        let neu = patch_anwenden(&mut doc, p);
        assert_eq!(doc.projekt.titel, "Integrale");
        assert_eq!(doc.projekt.untertitel, "SA 1");
        let t = &doc.themen[0];
        assert!(t.id.starts_with("t-") && t.bloecke[0].id().starts_with("b-"));
        assert_eq!(doc.aufgaben[0].thema_id, t.id);
        assert_eq!(doc.aufgaben[0].quelle, Quelle::Ki, "probe ⇒ ki");
        assert!(doc.aufgaben[0].schritte[0].bloecke[0]
            .id()
            .starts_with("b-"));
        assert_eq!(doc.karten[0].thema_id, t.id);
        let erwartet: HashSet<String> = [
            t.bloecke[0].id().to_string(),
            doc.aufgaben[0].id.clone(),
            doc.karten[0].id.clone(),
        ]
        .into_iter()
        .collect();
        assert_eq!(neu, erwartet);
    }

    #[test]
    fn zweiter_patch_aendert_bestehendes_nicht() {
        let mut doc = fixture();
        let vorher: HashMap<String, String> = alle_elemente_json(&doc);
        let titel = doc.projekt.titel.clone();
        let p: Patch = serde_json::from_value(serde_json::json!({
            "projekt": {"titel": "Anders"},
            "neue_themen": [{"ref": "N", "titel": "Neu", "quelle": "ki", "bloecke": []}],
            "neue_bloecke": [{"thema_id": "t-00000001", "nach_block_id": "b-00000002",
                              "block": {"typ": "text", "quelle": "foto", "md": "eingeschoben"}}],
            "neue_aufgaben": [{"thema_ref": "t-00000002", "art": "probe", "quelle": "foto", "titel": "A", "angabe_md": "x",
                               "schritte": [], "ergebnis": {"md": "1"}}],
            "neue_karten": [{"thema_ref": "N", "quelle": "ki", "vorne_md": "a", "hinten_md": "b"}],
        }))
        .unwrap();
        assert!(patch_fehler(&doc, &p).is_empty());
        let neu = patch_anwenden(&mut doc, p);
        let nachher = alle_elemente_json(&doc);
        for (id, js) in &vorher {
            assert_eq!(&nachher[id], js, "{id} wurde verändert");
        }
        assert_eq!(doc.projekt.titel, titel, "Kopf nur beim ersten Lauf");
        match &doc.themen[0].bloecke[2] {
            Block::Text(b) => assert_eq!(b.md, "eingeschoben"),
            anderer => panic!("falscher Block: {anderer:?}"),
        }
        assert_eq!(neu.len(), 3);
    }

    fn alle_elemente_json(doc: &Dokument) -> HashMap<String, String> {
        let mut karte = HashMap::new();
        for t in &doc.themen {
            for b in &t.bloecke {
                karte.insert(b.id().to_string(), serde_json::to_string(b).unwrap());
            }
        }
        for a in &doc.aufgaben {
            karte.insert(a.id.clone(), serde_json::to_string(a).unwrap());
        }
        for k in &doc.karten {
            karte.insert(k.id.clone(), serde_json::to_string(k).unwrap());
        }
        for q in &doc.quiz {
            karte.insert(q.id.clone(), serde_json::to_string(q).unwrap());
        }
        karte
    }

    #[test]
    fn referenzfehler() {
        let doc = fixture();
        let p: Patch = serde_json::from_value(serde_json::json!({
            "neue_bloecke": [{"thema_id": "t-gibtsnicht", "block": {"typ": "text", "quelle": "ki", "md": "x"}}],
            "neue_karten": [{"thema_ref": "X9", "quelle": "ki", "vorne_md": "a", "hinten_md": "b"}],
        }))
        .unwrap();
        assert_eq!(patch_fehler(&doc, &p).len(), 2);
    }

    #[test]
    fn ersetzen_behaelt_id_und_typ() {
        let mut doc = fixture();
        let neu = Block::Text(TextBlock {
            id: String::new(),
            quelle: Quelle::Ki,
            foto: None,
            spick: false,
            gesperrt: false,
            pruefung: None,
            md: "neu".into(),
        });
        ersetzen(&mut doc, "b-00000001", Ersetzung::Block(neu)).unwrap();
        let (art, el) = element_json(&doc, "b-00000001").unwrap();
        assert_eq!(art, Art::Block);
        assert_eq!(el["md"], "neu");
        assert_eq!(el["id"], "b-00000001");
        assert_eq!(el["pruefung"], serde_json::Value::Null);

        let falscher_typ = Block::Text(TextBlock {
            id: String::new(),
            quelle: Quelle::Ki,
            foto: None,
            spick: false,
            gesperrt: false,
            pruefung: None,
            md: "falscher typ".into(),
        });
        assert!(ersetzen(&mut doc, "b-00000002", Ersetzung::Block(falscher_typ)).is_err());
    }

    #[test]
    fn aufgabe_ersetzen_behaelt_thema() {
        let mut doc = fixture();
        let mut a = doc.aufgaben[0].clone();
        a.thema_id.clear();
        a.titel = "neu".into();
        ersetzen(&mut doc, &a.id.clone(), Ersetzung::Aufgabe(Box::new(a))).unwrap();
        assert_eq!(doc.aufgaben[0].thema_id, "t-00000001");
        assert_eq!(doc.aufgaben[0].titel, "neu");
    }

    #[test]
    fn thema_loeschen_nimmt_aufgaben_mit() {
        let mut doc = fixture();
        loeschen(&mut doc, "t-00000002").unwrap();
        assert!(doc.aufgaben.iter().all(|a| a.thema_id != "t-00000002"));
        assert!(doc.karten.iter().all(|k| k.thema_id != "t-00000002"));
        assert!(position(&doc, "b-00000011").is_none());
    }

    #[test]
    fn ids_vergeben_fuellt_luecken() {
        let mut doc = fixture();
        doc.themen[0].id.clear();
        doc.themen[0].bloecke[0].id_mut().clear();
        ids_vergeben(&mut doc);
        assert!(doc.themen[0].id.starts_with("t-"));
        assert!(doc.themen[0].bloecke[0].id().starts_with("b-"));
        let ids = alle_ids(&doc);
        assert_eq!(ids.len(), alle_ids(&doc).len());
        assert!(!ids.contains(""));
    }

    #[test]
    fn patch_kopf_wird_nur_bei_leerem_dokument_gesetzt() {
        let mut doc = Dokument {
            projekt: ProjektKopf {
                titel: "alt".into(),
                untertitel: "u".into(),
                fach: crate::schema::Fach::Mathe,
                sprache: "de".into(),
            },
            ..Dokument::neu("x", crate::schema::Fach::Mathe)
        };
        let p: Patch =
            serde_json::from_value(serde_json::json!({"projekt": {"titel": "neu"}})).unwrap();
        patch_anwenden(&mut doc, p);
        assert_eq!(doc.projekt.titel, "neu");
        assert_eq!(doc.projekt.untertitel, "");
    }
}
