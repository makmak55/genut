//! Datenmodell von `inhalt.json` und der KI-Antworten.
//!
//! Felder, die nur der Server schreibt (`id`, `gesperrt`, `pruefung`, `ausdruck_js`, `thema_id`),
//! sind im KI-Schema nicht enthalten, bleiben aber im normalen JSON erhalten.

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

// ---------------------------------------------------------------- Grundtypen

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Quelle {
    Foto,
    Ki,
}

/// Fachschlüssel; alte Werte werden umgeleitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fach {
    Mathe,
    Physik,
    Chemie,
    Pos,
    Wmc,
    Dsai,
    Dbi,
    Nscs,
    Englisch,
    Deutsch,
    Geographie,
    Syp,
    Sonstiges,
}

impl Fach {
    pub const ALLE: [Fach; 13] = [
        Fach::Mathe,
        Fach::Physik,
        Fach::Chemie,
        Fach::Pos,
        Fach::Wmc,
        Fach::Dsai,
        Fach::Dbi,
        Fach::Nscs,
        Fach::Englisch,
        Fach::Deutsch,
        Fach::Geographie,
        Fach::Syp,
        Fach::Sonstiges,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Fach::Mathe => "mathe",
            Fach::Physik => "physik",
            Fach::Chemie => "chemie",
            Fach::Pos => "pos",
            Fach::Wmc => "wmc",
            Fach::Dsai => "dsai",
            Fach::Dbi => "dbi",
            Fach::Nscs => "nscs",
            Fach::Englisch => "englisch",
            Fach::Deutsch => "deutsch",
            Fach::Geographie => "geographie",
            Fach::Syp => "syp",
            Fach::Sonstiges => "sonstiges",
        }
    }

    /// Alte Werte früherer Versionen werden umgeleitet (`netzwerk` → `nscs`).
    pub fn aus_schluessel(key: &str) -> Option<Self> {
        let key = match key {
            "netzwerk" => "nscs",
            anderer => anderer,
        };
        Self::ALLE.into_iter().find(|f| f.as_str() == key)
    }
}

impl Default for Fach {
    fn default() -> Self {
        Fach::Mathe
    }
}

impl fmt::Display for Fach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Fach {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Fach {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Fach::aus_schluessel(&text)
            .ok_or_else(|| de::Error::custom(format!("unbekanntes Fach: {text:?}")))
    }
}

/// KI-Modell; `grok` aus alten Projektdateien wird zu `gemini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Modell {
    #[serde(rename = "claude_code")]
    ClaudeCode,
    Gemini,
    Ollama,
}

impl<'de> Deserialize<'de> for Modell {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Modell::aus_schluessel(&text).ok_or_else(|| {
            de::Error::unknown_variant(&text, &["claude_code", "gemini", "ollama"])
        })
    }
}

impl Modell {
    pub fn as_str(self) -> &'static str {
        match self {
            Modell::ClaudeCode => "claude_code",
            Modell::Gemini => "gemini",
            Modell::Ollama => "ollama",
        }
    }

    /// Liest einen Modellnamen; `grok` aus alten Dateien wird zu `gemini`.
    pub fn aus_schluessel(key: &str) -> Option<Self> {
        match key {
            "claude_code" => Some(Modell::ClaudeCode),
            "gemini" | "grok" => Some(Modell::Gemini),
            "ollama" => Some(Modell::Ollama),
            _ => None,
        }
    }
}

impl Default for Modell {
    fn default() -> Self {
        Modell::ClaudeCode
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PruefungStatus {
    Ok,
    Fehler,
    Ungeprueft,
    NichtPruefbar,
}

impl PruefungStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Fehler => "fehler",
            Self::Ungeprueft => "ungeprueft",
            Self::NichtPruefbar => "nicht_pruefbar",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pruefung {
    pub status: PruefungStatus,
    #[serde(default)]
    pub meldungen: Vec<String>,
    #[serde(default)]
    pub runden: i64,
    #[serde(default)]
    pub zeit: String,
}

// ---------------------------------------------------------------- Graph

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Funktion {
    /// SymPy-Syntax, Variable x und Parameternamen, z. B. `a*x**2 + 1`.
    pub ausdruck: String,
    #[serde(default)]
    pub label: String,
    #[schemars(skip)]
    #[serde(default)]
    pub ausdruck_js: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    /// Ein Buchstabe (nicht x, nicht e) oder Buchstabe_Ziffer, z. B. `a` oder `k_1`.
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub schritt: f64,
    pub start: f64,
    #[serde(default)]
    pub bedeutung: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flaeche {
    /// Index in `funktionen`.
    #[serde(default)]
    pub funktion: i64,
    pub von: f64,
    pub bis: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub x_min: f64,
    pub x_max: f64,
    #[serde(default)]
    pub y_min: Option<f64>,
    #[serde(default)]
    pub y_max: Option<f64>,
    pub funktionen: Vec<Funktion>,
    #[serde(default)]
    pub parameter: Vec<Parameter>,
    #[serde(default)]
    pub flaeche: Option<Flaeche>,
}

// ---------------------------------------------------------------- Blöcke
//
// Jeder Block trägt die gemeinsamen Felder id, quelle, foto, spick, gesperrt, pruefung.
// Das Makro erzeugt die vollständige Struktur (Makros können keine einzelnen Felder erzeugen).

macro_rules! block {
    ($name:ident, { $($rest:tt)* }) => {
        block!(@bau $name, { #[serde(default)] pub foto: Option<String>, }, { $($rest)* });
    };
    ($name:ident, foto: $foto:ty, { $($rest:tt)* }) => {
        block!(@bau $name, { pub foto: $foto, }, { $($rest)* });
    };
    (@bau $name:ident, { $($foto:tt)* }, { $($rest:tt)* }) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            #[schemars(skip)]
            #[serde(default)]
            pub id: String,
            pub quelle: Quelle,
            $($foto)*
            #[serde(default)]
            pub spick: bool,
            #[schemars(skip)]
            #[serde(default)]
            pub gesperrt: bool,
            #[schemars(skip)]
            #[serde(default)]
            pub pruefung: Option<Pruefung>,
            $($rest)*
        }
    };
}

block!(TextBlock, {
    pub md: String,
});

block!(DefinitionBlock, {
    pub begriff: String,
    pub md: String,
});

block!(RegelBlock, {
    pub titel: String,
    pub md: String,
    #[serde(default)]
    pub beispiele: Vec<String>,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    /// TeX, z. B. `s` oder `f'(x)`.
    pub name: String,
    pub bedeutung: String,
}

block!(FormelBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    /// TeX ohne Begrenzer `\[` `\]`.
    pub tex: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
    #[serde(default)]
    pub variablen: Vec<Variable>,
    #[serde(default)]
    pub graph: Option<Graph>,
});

block!(GraphBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    pub graph: Graph,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
});

block!(TabelleBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    pub kopf: Vec<String>,
    pub zeilen: Vec<Vec<String>>,
});

block!(BildBlock, foto: String, {
    /// `[x, y, breite, hoehe]`, relativ 0–1, Ursprung oben links.
    pub bbox: Vec<f64>,
    pub alt: String,
    #[serde(default)]
    pub beschriftung: Option<String>,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HinweisArt {
    Tipp,
    Falle,
}

block!(HinweisBlock, {
    pub art: HinweisArt,
    pub md: String,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZeilenErklaerung {
    /// Zeilennummer oder Bereich, z. B. `3` oder `5-7` (ab 1 gezählt).
    pub zeilen: String,
    pub md: String,
}

block!(CodeBlock, {
    pub sprache: String,
    pub code: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
    /// Erklärung Zeile für Zeile.
    #[serde(default)]
    pub erklaerungen: Vec<ZeilenErklaerung>,
});

block!(BefehlBlock, {
    pub befehl: String,
    pub erklaerung_md: String,
    #[serde(default)]
    pub kontext: Option<String>,
});

block!(VokabelBlock, {
    pub wort: String,
    pub uebersetzung: String,
    #[serde(default)]
    pub beispiel: Option<String>,
});

block!(ReaktionBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    /// mhchem-Syntax ohne `\ce{}`, z. B. `2H2 + O2 -> 2H2O`.
    pub gleichung: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
    /// true = Atome und Ladung müssen ausgeglichen sein (wird geprüft).
    #[serde(default = "wahr")]
    pub ausgleichen: bool,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StrukturDarstellung {
    Valenzstrich,
    Skelett,
    Beide,
}

impl Default for StrukturDarstellung {
    fn default() -> Self {
        Self::Beide
    }
}

block!(StrukturBlock, {
    /// Name des Moleküls, z. B. Ethanol.
    pub name: String,
    /// SMILES des Moleküls, z. B. `CCO` (Ethanol).
    pub smiles: String,
    /// Summenformel in mhchem-Syntax ohne `\ce{}`, z. B. `C2H6O`.
    pub summenformel: String,
    #[serde(default)]
    pub halbstruktur: Option<String>,
    #[serde(default)]
    pub darstellung: StrukturDarstellung,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum SqlWert {
    Text(String),
    Ganz(i64),
    Komma(f64),
    Nichts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SqlErgebnis {
    #[serde(default)]
    pub spalten: Vec<String>,
    #[serde(default)]
    pub zeilen: Vec<Vec<SqlWert>>,
    #[serde(default)]
    pub fehler: Option<String>,
}

block!(SqlBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    #[serde(default)]
    pub aufgabe_md: Option<String>,
    pub schema_sql: String,
    pub abfrage: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
    #[schemars(skip)]
    #[serde(default)]
    pub ergebnis: Option<SqlErgebnis>,
});

block!(SubnetzrechnerBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    #[serde(default = "subnetz_start")]
    pub start: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
});

fn subnetz_start() -> String {
    "192.168.1.10/24".to_string()
}

fn wahr() -> bool {
    true
}

block!(LueckentextBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    #[serde(default)]
    pub anweisung_md: Option<String>,
    /// Markdown; jede Lücke als `[[Lösung]]`, Alternativen als `[[Lösung|Alternative]]`.
    pub text: String,
});

block!(TextsorteBlock, {
    pub name: String,
    #[serde(default)]
    pub zweck_md: Option<String>,
    /// Gliederung, ein Punkt pro Teil (Markdown).
    pub aufbau: Vec<String>,
    #[serde(default)]
    pub merkmale: Vec<String>,
    /// Nützliche Formulierungen/Phrasen.
    #[serde(default)]
    pub formulierungen: Vec<String>,
    #[serde(default)]
    pub beispiel_md: Option<String>,
});

block!(WerkBlock, {
    pub titel: String,
    pub autor: String,
    #[serde(default)]
    pub jahr: Option<String>,
    #[serde(default)]
    pub epoche: Option<String>,
    #[serde(default)]
    pub gattung: Option<String>,
    pub inhalt_md: String,
    #[serde(default)]
    pub motive: Vec<String>,
    #[serde(default)]
    pub zitat: Option<String>,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZeitEintrag {
    /// z. B. `1914`, `1918–1938` oder `3000 v. Chr.`.
    pub zeit: String,
    pub titel: String,
    #[serde(default)]
    pub md: Option<String>,
}

block!(ZeitleisteBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    pub eintraege: Vec<ZeitEintrag>,
});

block!(KlimadiagrammBlock, {
    pub ort: String,
    /// z. B. `48° N, 16° O, 171 m`.
    #[serde(default)]
    pub lage: Option<String>,
    /// Klimazone/Klimatyp.
    #[serde(default)]
    pub klima: Option<String>,
    /// 12 Monatsmittel in °C, Jänner bis Dezember.
    pub temperatur: Vec<f64>,
    /// 12 Monatssummen in mm, Jänner bis Dezember.
    pub niederschlag: Vec<f64>,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
});

block!(DiagrammBlock, {
    #[serde(default)]
    pub titel: Option<String>,
    /// Mermaid-Quelltext, z. B. `classDiagram`, `erDiagram`, `gantt`, `flowchart TD`.
    pub mermaid: String,
    #[serde(default)]
    pub erklaerung_md: Option<String>,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "typ", rename_all = "snake_case")]
pub enum Block {
    Text(TextBlock),
    Definition(DefinitionBlock),
    Regel(RegelBlock),
    Formel(FormelBlock),
    Graph(GraphBlock),
    Tabelle(TabelleBlock),
    Bild(BildBlock),
    Hinweis(HinweisBlock),
    Code(CodeBlock),
    Befehl(BefehlBlock),
    Vokabel(VokabelBlock),
    Reaktion(ReaktionBlock),
    Struktur(StrukturBlock),
    Sql(SqlBlock),
    Subnetzrechner(SubnetzrechnerBlock),
    Lueckentext(LueckentextBlock),
    Textsorte(TextsorteBlock),
    Werk(WerkBlock),
    Zeitleiste(ZeitleisteBlock),
    Klimadiagramm(KlimadiagrammBlock),
    Diagramm(DiagrammBlock),
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Block::Text(b) => &b.id,
            Block::Definition(b) => &b.id,
            Block::Regel(b) => &b.id,
            Block::Formel(b) => &b.id,
            Block::Graph(b) => &b.id,
            Block::Tabelle(b) => &b.id,
            Block::Bild(b) => &b.id,
            Block::Hinweis(b) => &b.id,
            Block::Code(b) => &b.id,
            Block::Befehl(b) => &b.id,
            Block::Vokabel(b) => &b.id,
            Block::Reaktion(b) => &b.id,
            Block::Struktur(b) => &b.id,
            Block::Sql(b) => &b.id,
            Block::Subnetzrechner(b) => &b.id,
            Block::Lueckentext(b) => &b.id,
            Block::Textsorte(b) => &b.id,
            Block::Werk(b) => &b.id,
            Block::Zeitleiste(b) => &b.id,
            Block::Klimadiagramm(b) => &b.id,
            Block::Diagramm(b) => &b.id,
        }
    }

    pub fn id_mut(&mut self) -> &mut String {
        match self {
            Block::Text(b) => &mut b.id,
            Block::Definition(b) => &mut b.id,
            Block::Regel(b) => &mut b.id,
            Block::Formel(b) => &mut b.id,
            Block::Graph(b) => &mut b.id,
            Block::Tabelle(b) => &mut b.id,
            Block::Bild(b) => &mut b.id,
            Block::Hinweis(b) => &mut b.id,
            Block::Code(b) => &mut b.id,
            Block::Befehl(b) => &mut b.id,
            Block::Vokabel(b) => &mut b.id,
            Block::Reaktion(b) => &mut b.id,
            Block::Struktur(b) => &mut b.id,
            Block::Sql(b) => &mut b.id,
            Block::Subnetzrechner(b) => &mut b.id,
            Block::Lueckentext(b) => &mut b.id,
            Block::Textsorte(b) => &mut b.id,
            Block::Werk(b) => &mut b.id,
            Block::Zeitleiste(b) => &mut b.id,
            Block::Klimadiagramm(b) => &mut b.id,
            Block::Diagramm(b) => &mut b.id,
        }
    }

    /// Prüfstatus des Blocks (wird beim Ersetzen zurückgesetzt).
    pub fn pruefung_ref(&self) -> Option<&Pruefung> {
        match self {
            Block::Text(b) => b.pruefung.as_ref(),
            Block::Definition(b) => b.pruefung.as_ref(),
            Block::Regel(b) => b.pruefung.as_ref(),
            Block::Formel(b) => b.pruefung.as_ref(),
            Block::Graph(b) => b.pruefung.as_ref(),
            Block::Tabelle(b) => b.pruefung.as_ref(),
            Block::Bild(b) => b.pruefung.as_ref(),
            Block::Hinweis(b) => b.pruefung.as_ref(),
            Block::Code(b) => b.pruefung.as_ref(),
            Block::Befehl(b) => b.pruefung.as_ref(),
            Block::Vokabel(b) => b.pruefung.as_ref(),
            Block::Reaktion(b) => b.pruefung.as_ref(),
            Block::Struktur(b) => b.pruefung.as_ref(),
            Block::Sql(b) => b.pruefung.as_ref(),
            Block::Subnetzrechner(b) => b.pruefung.as_ref(),
            Block::Lueckentext(b) => b.pruefung.as_ref(),
            Block::Textsorte(b) => b.pruefung.as_ref(),
            Block::Werk(b) => b.pruefung.as_ref(),
            Block::Zeitleiste(b) => b.pruefung.as_ref(),
            Block::Klimadiagramm(b) => b.pruefung.as_ref(),
            Block::Diagramm(b) => b.pruefung.as_ref(),
        }
    }

    /// Prüfstatus des Blocks (wird beim Ersetzen zurückgesetzt).
    pub fn pruefung_mut(&mut self) -> &mut Option<Pruefung> {
        match self {
            Block::Text(b) => &mut b.pruefung,
            Block::Definition(b) => &mut b.pruefung,
            Block::Regel(b) => &mut b.pruefung,
            Block::Formel(b) => &mut b.pruefung,
            Block::Graph(b) => &mut b.pruefung,
            Block::Tabelle(b) => &mut b.pruefung,
            Block::Bild(b) => &mut b.pruefung,
            Block::Hinweis(b) => &mut b.pruefung,
            Block::Code(b) => &mut b.pruefung,
            Block::Befehl(b) => &mut b.pruefung,
            Block::Vokabel(b) => &mut b.pruefung,
            Block::Reaktion(b) => &mut b.pruefung,
            Block::Struktur(b) => &mut b.pruefung,
            Block::Sql(b) => &mut b.pruefung,
            Block::Subnetzrechner(b) => &mut b.pruefung,
            Block::Lueckentext(b) => &mut b.pruefung,
            Block::Textsorte(b) => &mut b.pruefung,
            Block::Werk(b) => &mut b.pruefung,
            Block::Zeitleiste(b) => &mut b.pruefung,
            Block::Klimadiagramm(b) => &mut b.pruefung,
            Block::Diagramm(b) => &mut b.pruefung,
        }
    }

    /// Sperre des Blocks (vom Nutzer geändert = gesperrt).
    pub fn gesperrt_mut(&mut self) -> &mut bool {
        match self {
            Block::Text(b) => &mut b.gesperrt,
            Block::Definition(b) => &mut b.gesperrt,
            Block::Regel(b) => &mut b.gesperrt,
            Block::Formel(b) => &mut b.gesperrt,
            Block::Graph(b) => &mut b.gesperrt,
            Block::Tabelle(b) => &mut b.gesperrt,
            Block::Bild(b) => &mut b.gesperrt,
            Block::Hinweis(b) => &mut b.gesperrt,
            Block::Code(b) => &mut b.gesperrt,
            Block::Befehl(b) => &mut b.gesperrt,
            Block::Vokabel(b) => &mut b.gesperrt,
            Block::Reaktion(b) => &mut b.gesperrt,
            Block::Struktur(b) => &mut b.gesperrt,
            Block::Sql(b) => &mut b.gesperrt,
            Block::Subnetzrechner(b) => &mut b.gesperrt,
            Block::Lueckentext(b) => &mut b.gesperrt,
            Block::Textsorte(b) => &mut b.gesperrt,
            Block::Werk(b) => &mut b.gesperrt,
            Block::Zeitleiste(b) => &mut b.gesperrt,
            Block::Klimadiagramm(b) => &mut b.gesperrt,
            Block::Diagramm(b) => &mut b.gesperrt,
        }
    }

    /// true = zusätzlich auf dem Spickzettel.
    pub fn spick(&self) -> bool {
        match self {
            Block::Text(b) => b.spick,
            Block::Definition(b) => b.spick,
            Block::Regel(b) => b.spick,
            Block::Formel(b) => b.spick,
            Block::Graph(b) => b.spick,
            Block::Tabelle(b) => b.spick,
            Block::Bild(b) => b.spick,
            Block::Hinweis(b) => b.spick,
            Block::Code(b) => b.spick,
            Block::Befehl(b) => b.spick,
            Block::Vokabel(b) => b.spick,
            Block::Reaktion(b) => b.spick,
            Block::Struktur(b) => b.spick,
            Block::Sql(b) => b.spick,
            Block::Subnetzrechner(b) => b.spick,
            Block::Lueckentext(b) => b.spick,
            Block::Textsorte(b) => b.spick,
            Block::Werk(b) => b.spick,
            Block::Zeitleiste(b) => b.spick,
            Block::Klimadiagramm(b) => b.spick,
            Block::Diagramm(b) => b.spick,
        }
    }

    /// Blocktyp als Schlüssel, wie er im JSON steht.
    pub fn typ(&self) -> &'static str {
        match self {
            Block::Text(_) => "text",
            Block::Definition(_) => "definition",
            Block::Regel(_) => "regel",
            Block::Formel(_) => "formel",
            Block::Graph(_) => "graph",
            Block::Tabelle(_) => "tabelle",
            Block::Bild(_) => "bild",
            Block::Hinweis(_) => "hinweis",
            Block::Code(_) => "code",
            Block::Befehl(_) => "befehl",
            Block::Vokabel(_) => "vokabel",
            Block::Reaktion(_) => "reaktion",
            Block::Struktur(_) => "struktur",
            Block::Sql(_) => "sql",
            Block::Subnetzrechner(_) => "subnetzrechner",
            Block::Lueckentext(_) => "lueckentext",
            Block::Textsorte(_) => "textsorte",
            Block::Werk(_) => "werk",
            Block::Zeitleiste(_) => "zeitleiste",
            Block::Klimadiagramm(_) => "klimadiagramm",
            Block::Diagramm(_) => "diagramm",
        }
    }
}

// ---------------------------------------------------------------- Checks

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "art", rename_all = "snake_case")]
pub enum Check {
    Gleich(CheckGleich),
    Loesungen(CheckLoesungen),
    Numerisch(CheckNumerisch),
    Einheit(CheckEinheit),
    Reaktion(CheckReaktion),
    Sql(CheckSql),
    Subnetz(CheckSubnetz),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckGleich {
    /// Die Angabe selbst in SymPy, z. B. `integrate(x**2, (x, 0, 2))`.
    pub ausdruck: String,
    /// Angegebenes Ergebnis in SymPy, z. B. `8/3`.
    pub erwartet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckLoesungen {
    /// `"x**2 - 4"` bedeutet = 0, oder `"Eq(links, rechts)"`.
    pub gleichungen: Vec<String>,
    pub variablen: Vec<String>,
    /// z. B. `[{"x": "-2"}, {"x": "2"}]`.
    pub erwartet: Vec<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckNumerisch {
    pub ausdruck: String,
    pub erwartet: f64,
    #[serde(default = "toleranz_01")]
    pub toleranz: f64,
}

fn toleranz_01() -> f64 {
    0.01
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckEinheit {
    /// Die Angabe mit Einheiten, z. B. `12*m/s * 3*s`.
    pub ausdruck: String,
    /// Ergebnis mit Einheit, z. B. `36*m`.
    pub erwartet: String,
    /// Relative Toleranz.
    #[serde(default = "toleranz_0001")]
    pub toleranz: f64,
}

fn toleranz_0001() -> f64 {
    0.001
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckReaktion {
    /// Ausgeglichene Gleichung in mhchem-Syntax, z. B. `2H2 + O2 -> 2H2O`.
    pub gleichung: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckSql {
    /// CREATE TABLE und INSERT (SQLite).
    pub schema_sql: String,
    /// Musterlösung (SQLite).
    pub abfrage: String,
    /// Erwartete Ergebniszeilen, jeder Wert als Text.
    pub erwartet: Vec<Vec<String>>,
    /// true = Zeilenreihenfolge muss stimmen (bei ORDER BY).
    #[serde(default)]
    pub reihenfolge: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubnetzWerte {
    #[serde(default)]
    pub netzadresse: Option<String>,
    #[serde(default)]
    pub broadcast: Option<String>,
    #[serde(default)]
    pub erster_host: Option<String>,
    #[serde(default)]
    pub letzter_host: Option<String>,
    /// Anzahl nutzbarer Hosts.
    #[serde(default)]
    pub hosts: Option<i64>,
    /// Subnetzmaske in Punktnotation (nur IPv4).
    #[serde(default)]
    pub maske: Option<String>,
    #[serde(default)]
    pub praefix: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckSubnetz {
    /// Adresse mit Präfix laut Angabe, z. B. `192.168.10.77/26`.
    pub netz: String,
    /// Nur die Werte, nach denen die Aufgabe fragt.
    pub erwartet: SubnetzWerte,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ergebnis {
    pub md: String,
    #[serde(default)]
    pub check: Option<Check>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Schritt {
    pub titel: String,
    pub quelle: Quelle,
    pub bloecke: Vec<Block>,
}

// ---------------------------------------------------------------- Aufgaben, Karten, Quiz

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AufgabeArt {
    /// Vom Foto.
    Foto,
    /// Von der KI erzeugte Übungsaufgabe.
    Probe,
}

impl AufgabeArt {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Foto => "foto",
            Self::Probe => "probe",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FrageArt {
    /// 4 Antworten, eine richtig.
    Mc,
    /// Aussage beurteilen.
    Wahrfalsch,
}

impl FrageArt {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Mc => "mc",
            Self::Wahrfalsch => "wahrfalsch",
        }
    }
}

macro_rules! aufgabe {
    ($name:ident) => {
        aufgabe!(@bau $name, {});
    };
    ($name:ident, { $($extra:tt)* }) => {
        aufgabe!(@bau $name, { $($extra)* });
    };
    (@bau $name:ident, { $($extra:tt)* }) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            #[schemars(skip)]
            #[serde(default)]
            pub id: String,
            /// foto = vom Foto, probe = von der KI erzeugte Übungsaufgabe.
            pub art: AufgabeArt,
            pub quelle: Quelle,
            #[serde(default)]
            pub foto: Option<String>,
            #[schemars(skip)]
            #[serde(default)]
            pub thema_id: String,
            pub titel: String,
            /// 1 bis 3.
            #[serde(default = "zwei")]
            pub schwierigkeit: i64,
            pub angabe_md: String,
            /// true, wenn die Aufgabe ein eindeutiges, maschinell prüfbares Ergebnis hat.
            #[serde(default)]
            pub rechenaufgabe: bool,
            pub schritte: Vec<Schritt>,
            pub ergebnis: Ergebnis,
            #[schemars(skip)]
            #[serde(default)]
            pub gesperrt: bool,
            #[schemars(skip)]
            #[serde(default)]
            pub pruefung: Option<Pruefung>,
            $($extra)*
        }
    };
}

fn zwei() -> i64 {
    2
}

aufgabe!(Aufgabe);

macro_rules! karte {
    ($name:ident) => {
        karte!(@bau $name, {});
    };
    ($name:ident, { $($extra:tt)* }) => {
        karte!(@bau $name, { $($extra)* });
    };
    (@bau $name:ident, { $($extra:tt)* }) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            #[schemars(skip)]
            #[serde(default)]
            pub id: String,
            #[schemars(skip)]
            #[serde(default)]
            pub thema_id: String,
            pub quelle: Quelle,
            pub vorne_md: String,
            pub hinten_md: String,
            #[schemars(skip)]
            #[serde(default)]
            pub gesperrt: bool,
            #[schemars(skip)]
            #[serde(default)]
            pub pruefung: Option<Pruefung>,
            $($extra)*
        }
    };
}

karte!(Karte);

macro_rules! frage {
    ($name:ident) => {
        frage!(@bau $name, {});
    };
    ($name:ident, { $($extra:tt)* }) => {
        frage!(@bau $name, { $($extra)* });
    };
    (@bau $name:ident, { $($extra:tt)* }) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            #[schemars(skip)]
            #[serde(default)]
            pub id: String,
            #[schemars(skip)]
            #[serde(default)]
            pub thema_id: String,
            pub quelle: Quelle,
            /// mc = 4 Antworten, eine richtig; wahrfalsch = Aussage beurteilen.
            pub art: FrageArt,
            /// Frage bzw. Aussage (Markdown, darf Codeblöcke enthalten).
            pub frage_md: String,
            /// Bei mc genau 4 Antwortmöglichkeiten, bei wahrfalsch leer.
            #[serde(default)]
            pub optionen: Vec<String>,
            /// Bei mc: Index 0–3 der richtigen Option.
            #[serde(default)]
            pub richtig: Option<i64>,
            /// Bei wahrfalsch: ist die Aussage wahr?
            #[serde(default)]
            pub wahr: Option<bool>,
            pub erklaerung_md: String,
            /// Optional bei Rechenfragen; erwartet = Wert der richtigen Option.
            #[serde(default)]
            pub check: Option<Check>,
            #[schemars(skip)]
            #[serde(default)]
            pub gesperrt: bool,
            #[schemars(skip)]
            #[serde(default)]
            pub pruefung: Option<Pruefung>,
            $($extra)*
        }
    };
}

frage!(Frage);

// ---------------------------------------------------------------- Dokument

/// `schema_version` ist genau 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SchemaVersion;

impl Serialize for SchemaVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(1)
    }
}

impl<'de> Deserialize<'de> for SchemaVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let version = u64::deserialize(deserializer)?;
        if version == 1 {
            Ok(Self)
        } else {
            Err(de::Error::custom(format!(
                "schema_version muss 1 sein, nicht {version}"
            )))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjektKopf {
    pub titel: String,
    #[serde(default)]
    pub untertitel: String,
    #[serde(default)]
    pub fach: Fach,
    #[serde(default = "deutsch")]
    pub sprache: String,
}

fn deutsch() -> String {
    "de".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Thema {
    pub id: String,
    pub titel: String,
    #[serde(default)]
    pub kurz: String,
    pub quelle: Quelle,
    #[serde(default)]
    pub bloecke: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dokument {
    #[serde(default)]
    pub schema_version: SchemaVersion,
    pub projekt: ProjektKopf,
    #[serde(default)]
    pub themen: Vec<Thema>,
    #[serde(default)]
    pub aufgaben: Vec<Aufgabe>,
    #[serde(default)]
    pub karten: Vec<Karte>,
    #[serde(default)]
    pub quiz: Vec<Frage>,
}

impl Dokument {
    /// Dokument ohne Inhalt, wie es ein frisches Projekt hat.
    pub fn neu(titel: impl Into<String>, fach: Fach) -> Self {
        Self {
            schema_version: SchemaVersion,
            projekt: ProjektKopf {
                titel: titel.into(),
                untertitel: String::new(),
                fach,
                sprache: "de".to_string(),
            },
            themen: Vec::new(),
            aufgaben: Vec::new(),
            karten: Vec::new(),
            quiz: Vec::new(),
        }
    }

    /// Alle Blöcke: Themenblöcke und Blöcke in Aufgabenschritten.
    pub fn alle_bloecke(&self) -> impl Iterator<Item = &Block> {
        let in_themen = self.themen.iter().flat_map(|t| t.bloecke.iter());
        let in_schritten = self
            .aufgaben
            .iter()
            .flat_map(|a| a.schritte.iter())
            .flat_map(|s| s.bloecke.iter());
        in_themen.chain(in_schritten)
    }

    /// Ein Element anhand seiner ID finden (Block, Aufgabe, Karte, Frage, Thema).
    pub fn element(&self, id: &str) -> Option<Element<'_>> {
        for thema in &self.themen {
            if thema.id == id {
                return Some(Element::Thema(thema));
            }
            if let Some(block) = thema.bloecke.iter().find(|b| b.id() == id) {
                return Some(Element::Block(block));
            }
        }
        for aufgabe in &self.aufgaben {
            if aufgabe.id == id {
                return Some(Element::Aufgabe(aufgabe));
            }
            for schritt in &aufgabe.schritte {
                if let Some(block) = schritt.bloecke.iter().find(|b| b.id() == id) {
                    return Some(Element::Block(block));
                }
            }
        }
        if let Some(karte) = self.karten.iter().find(|k| k.id == id) {
            return Some(Element::Karte(karte));
        }
        if let Some(frage) = self.quiz.iter().find(|f| f.id == id) {
            return Some(Element::Frage(frage));
        }
        None
    }
}

/// Gefundenes Element in einem Dokument.
#[derive(Debug, Clone, Copy)]
pub enum Element<'a> {
    Block(&'a Block),
    Aufgabe(&'a Aufgabe),
    Karte(&'a Karte),
    Frage(&'a Frage),
    Thema(&'a Thema),
}

// ---------------------------------------------------------------- KI-Antworten

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchKopf {
    pub titel: String,
    #[serde(default)]
    pub untertitel: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuesThema {
    /// Frei gewählte Kurzreferenz, z. B. `T1`.
    #[serde(rename = "ref")]
    pub referenz: String,
    pub titel: String,
    #[serde(default)]
    pub kurz: String,
    pub quelle: Quelle,
    #[serde(default)]
    pub bloecke: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuerBlock {
    /// ID eines BESTEHENDEN Themas.
    pub thema_id: String,
    /// null = ans Ende des Themas.
    #[serde(default)]
    pub nach_block_id: Option<String>,
    pub block: Block,
}

aufgabe!(NeueAufgabe, {
    /// ref aus neue_themen oder id eines bestehenden Themas.
    pub thema_ref: String,
});

karte!(NeueKarte, {
    /// ref aus neue_themen oder id eines bestehenden Themas.
    pub thema_ref: String,
});

frage!(NeueFrage, {
    /// ref aus neue_themen oder id eines bestehenden Themas.
    pub thema_ref: String,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    #[serde(default)]
    pub projekt: Option<PatchKopf>,
    #[serde(default)]
    pub neue_themen: Vec<NeuesThema>,
    #[serde(default)]
    pub neue_bloecke: Vec<NeuerBlock>,
    #[serde(default)]
    pub neue_aufgaben: Vec<NeueAufgabe>,
    #[serde(default)]
    pub neue_karten: Vec<NeueKarte>,
    #[serde(default)]
    pub neue_fragen: Vec<NeueFrage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlockErsetzung {
    pub id: String,
    pub block: Block,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AufgabeErsetzung {
    pub id: String,
    pub aufgabe: Aufgabe,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KarteErsetzung {
    pub id: String,
    pub karte: Karte,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrageErsetzung {
    pub id: String,
    pub frage: Frage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Korrektur {
    #[serde(default)]
    pub bloecke: Vec<BlockErsetzung>,
    #[serde(default)]
    pub aufgaben: Vec<AufgabeErsetzung>,
    #[serde(default)]
    pub karten: Vec<KarteErsetzung>,
    #[serde(default)]
    pub fragen: Vec<FrageErsetzung>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuBlock {
    pub block: Block,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuAufgabe {
    pub aufgabe: Aufgabe,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuKarte {
    pub karte: Karte,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NeuFrage {
    pub frage: Frage,
}

// ---------------------------------------------------------------- Projekt-Metadaten

/// `"auto"` oder eine feste Anzahl Karten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KartenEinstellung {
    Auto,
    Anzahl(i64),
}

impl Default for KartenEinstellung {
    fn default() -> Self {
        Self::Auto
    }
}

impl Serialize for KartenEinstellung {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Anzahl(n) => serializer.serialize_i64(*n),
        }
    }
}

impl<'de> Deserialize<'de> for KartenEinstellung {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KartenVisitor;

        impl<'de> Visitor<'de> for KartenVisitor {
            type Value = KartenEinstellung;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("\"auto\" oder eine ganze Zahl")
            }

            fn visit_str<E: de::Error>(self, wert: &str) -> Result<Self::Value, E> {
                if wert == "auto" {
                    Ok(KartenEinstellung::Auto)
                } else {
                    Err(E::invalid_value(de::Unexpected::Str(wert), &self))
                }
            }

            fn visit_i64<E: de::Error>(self, wert: i64) -> Result<Self::Value, E> {
                Ok(KartenEinstellung::Anzahl(wert))
            }

            fn visit_u64<E: de::Error>(self, wert: u64) -> Result<Self::Value, E> {
                i64::try_from(wert)
                    .map(KartenEinstellung::Anzahl)
                    .map_err(|_| E::custom("Zahl zu groß"))
            }
        }

        deserializer.deserialize_any(KartenVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Erklaerstil {
    Knapp,
    Ausfuehrlich,
}

impl Default for Erklaerstil {
    fn default() -> Self {
        Self::Knapp
    }
}

fn im_bereich<'de, D: Deserializer<'de>>(
    deserializer: D,
    min: i64,
    max: i64,
) -> Result<i64, D::Error> {
    let wert = i64::deserialize(deserializer)?;
    if (min..=max).contains(&wert) {
        Ok(wert)
    } else {
        Err(de::Error::custom(format!(
            "Wert muss zwischen {min} und {max} liegen"
        )))
    }
}

fn zahl_0_bis_5<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    im_bereich(d, 0, 5)
}

fn zahl_0_bis_10<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    im_bereich(d, 0, 10)
}

fn drei() -> i64 {
    3
}

fn fuenf() -> i64 {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Einstellungen {
    #[serde(default = "zwei", deserialize_with = "zahl_0_bis_5")]
    pub probeaufgaben_pro_thema: i64,
    #[serde(default)]
    pub karten: KartenEinstellung,
    #[serde(default = "drei", deserialize_with = "zahl_0_bis_5")]
    pub max_korrekturrunden: i64,
    #[serde(default)]
    pub erklaerstil: Erklaerstil,
    #[serde(default = "fuenf", deserialize_with = "zahl_0_bis_10")]
    pub quiz_pro_thema: i64,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            probeaufgaben_pro_thema: 2,
            karten: KartenEinstellung::Auto,
            max_korrekturrunden: 3,
            erklaerstil: Erklaerstil::Knapp,
            quiz_pro_thema: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FotoStatus {
    Hochgeladen,
    Transkribiert,
    Kontrolliert,
    Verarbeitet,
}

impl Default for FotoStatus {
    fn default() -> Self {
        Self::Hochgeladen
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FotoArt {
    Foto,
    /// Text ohne KI eingelesen (docx, pdf, …).
    Dokument,
}

impl Default for FotoArt {
    fn default() -> Self {
        Self::Foto
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FotoEintrag {
    pub datei: String,
    pub original: String,
    #[serde(default)]
    pub status: FotoStatus,
    #[serde(default)]
    pub art: FotoArt,
    /// Abgewählte Überschriften (Themenauswahl).
    #[serde(default)]
    pub ausgeschlossen: Vec<String>,
    /// Hinweise beim Einlesen (z. B. Google-Docs-Ansicht).
    #[serde(default)]
    pub hinweise: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PagesStatus {
    #[serde(default)]
    pub veroeffentlicht: bool,
    #[serde(default)]
    pub zuletzt: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

impl Default for PagesStatus {
    fn default() -> Self {
        Self {
            veroeffentlicht: false,
            zuletzt: None,
            url: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjektMeta {
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub fach: Fach,
    #[serde(default)]
    pub modell: Modell,
    #[serde(default)]
    pub einstellungen: Einstellungen,
    #[serde(default)]
    pub fotos: Vec<FotoEintrag>,
    #[serde(default)]
    pub pages: PagesStatus,
    #[serde(default)]
    pub letzter_build: Option<String>,
    #[serde(default)]
    pub gruppe: Option<String>,
}

// ---------------------------------------------------------------- Schemas für eigene Serde-Typen

impl schemars::JsonSchema for Fach {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Fach".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "enum": ["mathe", "physik", "chemie", "pos", "wmc", "dsai", "dbi", "nscs",
                     "englisch", "deutsch", "geographie", "syp", "sonstiges"]
        })
    }
}

impl schemars::JsonSchema for KartenEinstellung {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "KartenEinstellung".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [
                {"type": "string", "const": "auto"},
                {"type": "integer"}
            ]
        })
    }
}

impl schemars::JsonSchema for SchemaVersion {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SchemaVersion".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "integer", "const": 1})
    }
}

// ---------------------------------------------------------------- Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dokument_ohne_optionale_felder() {
        let doc: Dokument = serde_json::from_str(r#"{"projekt":{"titel":"Test"}}"#).unwrap();
        assert_eq!(doc.schema_version, SchemaVersion);
        assert_eq!(doc.projekt.fach, Fach::Mathe);
        assert_eq!(doc.projekt.sprache, "de");
        assert!(doc.themen.is_empty());

        let json = serde_json::to_value(&doc).unwrap();
        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["projekt"]["untertitel"], "");
        assert_eq!(json["projekt"]["fach"], "mathe");
        assert_eq!(json["aufgaben"], serde_json::json!([]));
    }

    #[test]
    fn falsche_schema_version_abgelehnt() {
        assert!(serde_json::from_str::<Dokument>(r#"{"schema_version":2,"projekt":{"titel":"x"}}"#).is_err());
    }

    #[test]
    fn block_mit_typ_und_zusatzfeldern() {
        let block: Block = serde_json::from_str(
            r#"{"id":"b-1","typ":"hinweis","quelle":"ki","art":"tipp","md":"Hallo"}"#,
        )
        .unwrap();
        assert_eq!(block.typ(), "hinweis");
        assert_eq!(block.id(), "b-1");
        assert!(serde_json::from_str::<Block>(
            r#"{"typ":"hinweis","quelle":"ki","art":"tipp","md":"Hallo","html":"<script>"}"#
        )
        .is_err());
        assert!(serde_json::from_str::<Block>(
            r#"{"typ":"quatsch","quelle":"ki","md":"Hallo"}"#
        )
        .is_err());
    }

    #[test]
    fn bild_braucht_foto() {
        assert!(serde_json::from_str::<Block>(
            r#"{"typ":"bild","quelle":"foto","bbox":[0,0,1,1],"alt":"x"}"#
        )
        .is_err());
        let block: Block = serde_json::from_str(
            r#"{"typ":"bild","quelle":"foto","foto":"001.jpg","bbox":[0,0,1,1],"alt":"x"}"#,
        )
        .unwrap();
        assert_eq!(block.typ(), "bild");
    }

    #[test]
    fn check_union() {
        let check: Check = serde_json::from_str(
            r#"{"art":"numerisch","ausdruck":"1+1","erwartet":2}"#,
        )
        .unwrap();
        match check {
            Check::Numerisch(c) => assert_eq!(c.toleranz, 0.01),
            andere => panic!("falscher Check: {andere:?}"),
        }
    }

    #[test]
    fn fach_altwert_wird_umgeleitet() {
        let kopf: ProjektKopf = serde_json::from_str(r#"{"titel":"x","fach":"netzwerk"}"#).unwrap();
        assert_eq!(kopf.fach, Fach::Nscs);
        assert!(serde_json::from_str::<ProjektKopf>(r#"{"titel":"x","fach":[]}"#).is_err());
        assert!(serde_json::from_str::<ProjektKopf>(r#"{"titel":"x","fach":"quatsch"}"#).is_err());
    }

    #[test]
    fn einstellungen_mit_grenzen() {
        let e: Einstellungen = serde_json::from_str(
            r#"{"probeaufgaben_pro_thema":5,"karten":3,"max_korrekturrunden":0,"quiz_pro_thema":10}"#,
        )
        .unwrap();
        assert_eq!(e.karten, KartenEinstellung::Anzahl(3));
        assert_eq!(e.erklaerstil, Erklaerstil::Knapp);
        assert!(serde_json::from_str::<Einstellungen>(r#"{"quiz_pro_thema":11}"#).is_err());
        assert!(serde_json::from_str::<Einstellungen>(r#"{"karten":"viele"}"#).is_err());
        let auto: Einstellungen = serde_json::from_str(r#"{"karten":"auto"}"#).unwrap();
        assert_eq!(auto.karten, KartenEinstellung::Auto);
    }

    #[test]
    fn projektmeta_altes_modell() {
        let meta: ProjektMeta = serde_json::from_str(
            r#"{"name":"x","slug":"x","modell":"grok"}"#,
        )
        .unwrap();
        assert_eq!(meta.modell, Modell::Gemini);
    }

    #[test]
    fn patch_mit_ref() {
        let patch: Patch = serde_json::from_str(
            r#"{"neue_themen":[{"ref":"T1","titel":"Thema","quelle":"ki"}]}"#,
        )
        .unwrap();
        assert_eq!(patch.neue_themen[0].referenz, "T1");
        let json = serde_json::to_value(&patch).unwrap();
        assert_eq!(json["neue_themen"][0]["ref"], "T1");
    }

    #[test]
    fn element_finden() {
        let doc: Dokument = serde_json::from_str(
            r#"{"projekt":{"titel":"x"},"themen":[{"id":"t-1","titel":"T","quelle":"ki","bloecke":[{"id":"b-1","typ":"text","quelle":"ki","md":"x"}]}],"quiz":[{"id":"f-1","quelle":"ki","art":"mc","frage_md":"?","erklaerung_md":"!"}]}"#,
        )
        .unwrap();
        assert!(matches!(doc.element("t-1"), Some(Element::Thema(_))));
        assert!(matches!(doc.element("b-1"), Some(Element::Block(_))));
        assert!(matches!(doc.element("f-1"), Some(Element::Frage(_))));
        assert!(doc.element("gibt-es-nicht").is_none());
    }
}
