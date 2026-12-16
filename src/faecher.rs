//! Fächer und Fach-Profile.
//!
//! Jedes Fach gehört zu genau einem Profil. Das Profil bestimmt die Prompt-Regeln, welche Blocktypen
//! und Prüfarten die KI im Schema angeboten bekommt, und die Akzentfarbe der Lernseite.

use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profil {
    pub name: &'static str,
    /// Zusätzlich zu [`GEMEINSAME_BLOECKE`].
    pub bloecke: BTreeSet<&'static str>,
    pub checks: BTreeSet<&'static str>,
    /// Zusatzregel fürs Abschreiben.
    pub transkript: &'static str,
}

impl Profil {
    fn neu(
        name: &'static str,
        bloecke: &[&'static str],
        checks: &[&'static str],
        transkript: &'static str,
    ) -> Self {
        Self {
            name,
            bloecke: bloecke.iter().copied().collect(),
            checks: checks.iter().copied().collect(),
            transkript,
        }
    }
}

pub static GEMEINSAME_BLOECKE: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    [
        "text",
        "definition",
        "regel",
        "tabelle",
        "bild",
        "hinweis",
        "diagramm",
    ]
    .into_iter()
    .collect()
});

pub static PROFILE: LazyLock<HashMap<&'static str, Profil>> = LazyLock::new(|| {
    let mut profile = HashMap::new();
    profile.insert(
        "mathe_nw",
        Profil::neu(
            "Mathematik & Naturwissenschaften",
            &["formel", "graph", "reaktion"],
            &["gleich", "loesungen", "numerisch", "einheit", "reaktion"],
            "Chemische Formeln und Reaktionsgleichungen schreibst du mit mhchem: `\\(\\ce{2H2 + O2 -> 2H2O}\\)`. \
             Einheiten gehören zur Zahl (z. B. `\\(12\\,\\mathrm{m/s}\\)`). \
             Gezeichnete Strukturformeln bekommen eine SKIZZE-Zeile (`art=bild`); nenne in der beschreibung das Molekül \
             und die Halbstrukturformel, z. B. „Valenzstrichformel von Ethanol, CH3-CH2-OH“.",
        ),
    );
    profile.insert(
        "programmieren",
        Profil::neu(
            "Programmieren",
            &["code", "befehl"],
            &[],
            "Code schreibst du exakt mit Einrückung in einen Markdown-Codeblock mit Sprache (z. B. ```java). \
             Nichts am Code verbessern, auch keine Tippfehler.",
        ),
    );
    profile.insert(
        "datenbanken",
        Profil::neu(
            "Datenbanken",
            &["code", "sql"],
            &["sql"],
            "SQL schreibst du exakt in einen Codeblock ```sql. Tabellen als Markdown-Tabellen.",
        ),
    );
    profile.insert(
        "netzwerk",
        Profil::neu(
            "Netzwerktechnik",
            &["befehl", "code", "subnetzrechner"],
            &["subnetz", "numerisch"],
            "Befehle und Konfigurationen (Cisco IOS, Linux) schreibst du exakt in einen Codeblock. \
             IP-Adressen und Masken genau übernehmen.",
        ),
    );
    profile.insert(
        "sprachen",
        Profil::neu(
            "Sprachen",
            &["vokabel", "lueckentext", "textsorte", "werk"],
            &[],
            "Fremdsprachige Texte schreibst du in der Originalsprache ab, nicht übersetzen. \
             Lücken in Übungen als `___`.",
        ),
    );
    profile.insert(
        "wissen",
        Profil::neu(
            "Wissen",
            &["zeitleiste", "klimadiagramm", "formel"],
            &["numerisch", "gleich"],
            "Diagramme (z. B. Klimadiagramme, Gantt) beschreibst du in der SKIZZE-Zeile mit allen ablesbaren Werten.",
        ),
    );
    profile
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fach {
    pub name: &'static str,
    pub kurz: &'static str,
    pub profil: &'static str,
    /// Fachspezifischer Zusatz für den Anreichern-Prompt.
    pub hinweis: &'static str,
    /// Blocktypen nur für dieses Fach (zusätzlich zum Profil).
    pub bloecke: BTreeSet<&'static str>,
}

impl Fach {
    fn neu(
        name: &'static str,
        kurz: &'static str,
        profil: &'static str,
        hinweis: &'static str,
    ) -> Self {
        Self {
            name,
            kurz,
            profil,
            hinweis,
            bloecke: BTreeSet::new(),
        }
    }

    fn mit_bloecken(
        name: &'static str,
        kurz: &'static str,
        profil: &'static str,
        hinweis: &'static str,
        bloecke: &[&'static str],
    ) -> Self {
        Self {
            bloecke: bloecke.iter().copied().collect(),
            ..Self::neu(name, kurz, profil, hinweis)
        }
    }
}

pub static FAECHER: LazyLock<HashMap<&'static str, Fach>> = LazyLock::new(|| {
    let mut faecher = HashMap::new();
    faecher.insert("mathe", Fach::neu("Mathematik", "AM", "mathe_nw", ""));
    faecher.insert(
        "physik",
        Fach::neu(
            "Physik",
            "Physik",
            "mathe_nw",
            "Physikaufgaben bekommen einen Check `einheit`, damit Zahl **und** Einheit geprüft werden.",
        ),
    );
    faecher.insert(
        "chemie",
        Fach::mit_bloecken(
            "Chemie",
            "Chemie",
            "mathe_nw",
            "Reaktionsgleichungen als Block `reaktion` (mhchem-Syntax), Ausgleichsaufgaben mit Check `reaktion`. \
             Strukturformeln (Valenzstrich-, Skelettformel) immer als Block `struktur` mit SMILES – das Programm \
             zeichnet sie; niemals Strukturformeln als ASCII-Zeichnung, Code-Block, Tabelle oder Mermaid-Diagramm. \
             Halbstrukturformeln (Kurzschreibweise) im Text als `\\(\\ce{CH3-CH2-OH}\\)`, Doppel- und \
             Dreifachbindung als `=` und `#`.",
            &["struktur"],
        ),
    );
    faecher.insert(
        "pos",
        Fach::neu(
            "Programmieren und Software Engineering",
            "POS",
            "programmieren",
            "Hauptsprache Java. Code-Beispiele in Java, außer das Foto zeigt etwas anderes.",
        ),
    );
    faecher.insert(
        "wmc",
        Fach::neu(
            "Web- und Mobile Computing",
            "WMC",
            "programmieren",
            "Sprachen: JavaScript/TypeScript, HTML, CSS.",
        ),
    );
    faecher.insert(
        "dsai",
        Fach::neu(
            "Data Science und Artificial Intelligence",
            "DSAI",
            "programmieren",
            "Hauptsprache Python (numpy, pandas, scikit-learn, matplotlib).",
        ),
    );
    faecher.insert(
        "dbi",
        Fach::neu(
            "Datenbanken und Informationssysteme",
            "DBI",
            "datenbanken",
            "",
        ),
    );
    faecher.insert(
        "nscs",
        Fach::neu("Netzwerksysteme und Cybersecurity", "NSCS", "netzwerk", ""),
    );
    faecher.insert(
        "englisch",
        Fach::neu(
            "Englisch",
            "E",
            "sprachen",
            "Beispiele, Vokabeln, Texte und Quizfragen auf **Englisch**; Erklärungen, Regeln und Tipps auf **Deutsch**.",
        ),
    );
    faecher.insert(
        "deutsch",
        Fach::neu(
            "Deutsch",
            "D",
            "sprachen",
            "Grammatik und Rechtschreibung mit Lückentexten; Textsorten als Block `textsorte`, Literatur als Block `werk`.",
        ),
    );
    faecher.insert("geographie", Fach::neu("Geographie", "GGP", "wissen", ""));
    faecher.insert(
        "syp",
        Fach::neu(
            "Systemplanung und Projektentwicklung",
            "SYP",
            "wissen",
            "Projektmanagement-Diagramme (Gantt, Projektstrukturplan, Netzplan, UML) als Block `diagramm`.",
        ),
    );
    faecher.insert("sonstiges", Fach::neu("Allgemein", "–", "wissen", ""));
    faecher
});

/// Werte aus früheren Versionen.
pub static ALTE_FAECHER: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut alt = HashMap::new();
    alt.insert("netzwerk", "nscs");
    alt
});

pub fn fach(key: &str) -> &'static Fach {
    let key = ALTE_FAECHER.get(key).copied().unwrap_or(key);
    FAECHER.get(key).unwrap_or_else(|| &FAECHER["sonstiges"])
}

pub fn profil_von(key: &str) -> &'static str {
    fach(key).profil
}

pub fn profil(key: &str) -> &'static Profil {
    &PROFILE[profil_von(key)]
}

pub fn erlaubte_bloecke(key: &str) -> BTreeSet<&'static str> {
    GEMEINSAME_BLOECKE
        .iter()
        .chain(profil(key).bloecke.iter())
        .chain(fach(key).bloecke.iter())
        .copied()
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FachListeEintrag {
    pub key: &'static str,
    pub name: &'static str,
    pub kurz: &'static str,
    pub profil: &'static str,
    pub profil_name: &'static str,
}

/// Für die UI: Fächer gruppiert nach Profil, in der Reihenfolge der Oberfläche.
pub const REIHENFOLGE: [&str; 13] = [
    "mathe",
    "physik",
    "chemie",
    "pos",
    "wmc",
    "dsai",
    "dbi",
    "nscs",
    "englisch",
    "deutsch",
    "geographie",
    "syp",
    "sonstiges",
];

/// Für die UI: Fächer gruppiert nach Profil.
pub fn liste() -> Vec<FachListeEintrag> {
    REIHENFOLGE
        .iter()
        .filter_map(|key| FAECHER.get(key).map(|f| (*key, f)))
        .map(|(key, f)| FachListeEintrag {
            key,
            name: f.name,
            kurz: f.kurz,
            profil: f.profil,
            profil_name: PROFILE[f.profil].name,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altes_fach_wird_umgeleitet() {
        assert_eq!(fach("netzwerk").name, "Netzwerksysteme und Cybersecurity");
        assert_eq!(profil_von("netzwerk"), "netzwerk");
    }

    #[test]
    fn unbekanntes_fach_ist_allgemein() {
        assert_eq!(fach("gibt-es-nicht").name, "Allgemein");
    }

    #[test]
    fn chemie_hat_struktur_zusaetzlich() {
        assert!(erlaubte_bloecke("chemie").contains("struktur"));
        assert!(!erlaubte_bloecke("mathe").contains("struktur"));
        assert!(erlaubte_bloecke("mathe").contains("text"));
    }
}
