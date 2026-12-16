//! Lädt `config.toml` aus dem Projektwurzelordner.
//!
//! Die Wurzel ist `GENUT_WURZEL`, sonst das aktuelle Arbeitsverzeichnis. Abweichend vom
//! Python-Original (Paketordner) ist das für ein eigenständiges Programm vorhersagbar.

use anyhow::{anyhow, Context, Result};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use toml::{Table, Value};

pub fn wurzel() -> PathBuf {
    env::var_os("GENUT_WURZEL")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub fn config_pfad() -> PathBuf {
    env::var_os("GENUT_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| wurzel().join("config.toml"))
}

pub fn projekte_ordner() -> PathBuf {
    env::var_os("GENUT_PROJEKTE")
        .map(PathBuf::from)
        .unwrap_or_else(|| wurzel().join("projekte"))
}

/// Node.js: `GENUT_NODE`, sonst die vom Setup mitgebrachte Version in `.werkzeuge/node`,
/// sonst `node` aus dem PATH.
pub fn node_befehl() -> String {
    if let Ok(befehl) = env::var("GENUT_NODE") {
        if !befehl.is_empty() {
            return befehl;
        }
    }
    for kandidat in [
        wurzel()
            .join(".werkzeuge")
            .join("node")
            .join("bin")
            .join("node"),
        wurzel().join(".werkzeuge").join("node").join("node.exe"),
    ] {
        if kandidat.exists() {
            return kandidat.to_string_lossy().into_owned();
        }
    }
    "node".to_string()
}

pub fn standard() -> Table {
    let mut server = Table::new();
    server.insert("host".into(), Value::String("127.0.0.1".into()));
    server.insert("port".into(), Value::Integer(8765));

    let mut modell = Table::new();
    modell.insert("standard".into(), Value::String("claude_code".into()));
    modell.insert(
        "auswahl".into(),
        Value::Array(vec![
            Value::String("claude_code".into()),
            Value::String("gemini".into()),
        ]),
    );

    let mut claude_code = Table::new();
    claude_code.insert("befehl".into(), Value::String("claude".into()));
    claude_code.insert("modell".into(), Value::String(String::new()));

    let mut gemini = Table::new();
    gemini.insert("modell".into(), Value::String(String::new()));

    let mut ollama = Table::new();
    ollama.insert("url".into(), Value::String("http://localhost:11434".into()));
    ollama.insert("modell".into(), Value::String("gemma3:4b".into()));

    let mut pages = Table::new();
    pages.insert("aktiv".into(), Value::Boolean(false));
    pages.insert("repo_pfad".into(), Value::String(String::new()));
    pages.insert("basis_url".into(), Value::String(String::new()));

    let mut funktionen = Table::new();
    funktionen.insert("lernplan".into(), Value::Boolean(true));
    funktionen.insert("pruefung".into(), Value::String("auto".into()));
    funktionen.insert("ki_einrichtung".into(), Value::Boolean(true));
    funktionen.insert("austausch".into(), Value::Boolean(true));

    let mut cfg = Table::new();
    cfg.insert("server".into(), Value::Table(server));
    cfg.insert("modell".into(), Value::Table(modell));
    cfg.insert("claude_code".into(), Value::Table(claude_code));
    cfg.insert("gemini".into(), Value::Table(gemini));
    cfg.insert("ollama".into(), Value::Table(ollama));
    cfg.insert("pages".into(), Value::Table(pages));
    cfg.insert("funktionen".into(), Value::Table(funktionen));
    cfg
}

pub fn laden() -> Table {
    let pfad = config_pfad();
    let daten = fs::read_to_string(&pfad)
        .ok()
        .and_then(|text| text.parse::<Table>().ok())
        .unwrap_or_default();
    let mut cfg = standard();
    for (abschnitt, werte) in daten {
        match (cfg.get_mut(&abschnitt), werte) {
            (Some(Value::Table(ziel)), Value::Table(neu)) => ziel.extend(neu),
            (Some(ziel), neu) => *ziel = neu,
            (None, neu) => {
                cfg.insert(abschnitt, neu);
            }
        }
    }
    cfg
}

/// JSON-Zeichenketten sind gültige TOML-Zeichenketten.
fn wert_toml(wert: &ConfigWert) -> String {
    match wert {
        ConfigWert::Text(text) => {
            serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
        }
        ConfigWert::Liste(liste) => format!(
            "[{}]",
            liste
                .iter()
                .map(|w| wert_toml(&ConfigWert::Text(w.clone())))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConfigWert {
    Text(String),
    Liste(Vec<String>),
}

impl ConfigWert {
    fn als_toml(&self) -> Value {
        match self {
            Self::Text(text) => Value::String(text.clone()),
            Self::Liste(liste) => Value::Array(liste.iter().cloned().map(Value::String).collect()),
        }
    }
}

impl From<&str> for ConfigWert {
    fn from(wert: &str) -> Self {
        Self::Text(wert.to_string())
    }
}

impl From<String> for ConfigWert {
    fn from(wert: String) -> Self {
        Self::Text(wert)
    }
}

impl From<Vec<String>> for ConfigWert {
    fn from(wert: Vec<String>) -> Self {
        Self::Liste(wert)
    }
}

fn als_toml(text: &str) -> Option<Table> {
    text.parse::<Table>().ok()
}

/// Leerraum und Kommentar hinter dem Wert einer vollständigen Zuweisung (sonst leer).
fn kommentar(zuweisung: &str) -> String {
    let zuweisung = zuweisung.trim_end_matches(['\r', '\n']);
    let ganz = als_toml(zuweisung);
    for (pos, _) in zuweisung.char_indices().filter(|(_, c)| *c == '#') {
        let davor = &zuweisung[..pos];
        if als_toml(davor) == ganz {
            // dieses # steht nicht im Wert
            return zuweisung[davor.trim_end().len()..].to_string();
        }
    }
    String::new()
}

/// `text` mit `schluessel = wert` im Abschnitt; alle anderen Zeilen bleiben unverändert.
fn ersetzt(text: &str, abschnitt: &str, schluessel: &str, wert: &str) -> String {
    let ende_zeichen = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut zeilen: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    if zeilen.is_empty() {
        // split_inclusive liefert für den leeren Text nichts; Python ebenfalls []
    }
    let name = regex::escape(schluessel);
    let zuweisung = format!("{schluessel} = {wert}");
    let kopf_re = regex::Regex::new(r"^\s*(\[\[?)\s*([^\[\]=]+?)\s*\]\]?\s*(#.*)?$").unwrap();
    let zuweisung_re =
        regex::Regex::new(&format!(r#"^(\s*(?:{name}|"{name}"|'{name}')\s*=\s*)"#)).unwrap();

    let mut im_abschnitt = false;
    let mut einfuegen: Option<usize> = None;
    let mut i = 0;
    while i < zeilen.len() {
        let ohne_ende = zeilen[i].trim_end_matches(['\r', '\n']);
        if let Some(kopf) = kopf_re.captures(ohne_ende) {
            im_abschnitt = &kopf[1] == "[" && &kopf[2] == abschnitt;
            i += 1;
            if im_abschnitt {
                einfuegen = Some(i);
            }
            continue;
        }
        if !zeilen[i].contains('=') || zeilen[i].trim_start().starts_with('#') {
            i += 1;
            continue;
        }
        // ein Wert kann über mehrere Zeilen gehen (Listen, mehrzeilige Zeichenketten)
        let mut ende = i + 1;
        while ende < zeilen.len() && als_toml(&zeilen[i..ende].concat()).is_none() {
            ende += 1;
        }
        if im_abschnitt {
            if let Some(treffer) = zuweisung_re.captures(&zeilen[i]) {
                let alt = zeilen[i..ende].concat();
                let zeilenende = alt[alt.trim_end_matches(['\r', '\n']).len()..].to_string();
                zeilen.splice(
                    i..ende,
                    [format!(
                        "{}{}{}{}",
                        &treffer[1],
                        wert,
                        kommentar(&alt),
                        zeilenende
                    )],
                );
                return zeilen.concat();
            }
            einfuegen = Some(ende);
        }
        i = ende;
    }

    match einfuegen {
        None => {
            let mut text = text.to_string();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str(ende_zeichen);
            }
            if !text.is_empty() {
                text.push_str(ende_zeichen);
            }
            format!("{text}[{abschnitt}]{ende_zeichen}{zuweisung}{ende_zeichen}")
        }
        Some(pos) => {
            if !zeilen[pos - 1].ends_with('\n') {
                zeilen[pos - 1].push_str(ende_zeichen);
            }
            zeilen.insert(pos, format!("{zuweisung}{ende_zeichen}"));
            zeilen.concat()
        }
    }
}

/// Einrichtungsaufträge laufen in Threads und schreiben gleichzeitig.
static SCHREIBSPERRE: Mutex<()> = Mutex::new(());

/// Einen Wert in `config.toml` schreiben (atomar), Kommentare und andere Zeilen bleiben bytegleich.
pub fn wert_setzen(abschnitt: &str, schluessel: &str, wert: impl Into<ConfigWert>) -> Result<()> {
    let _sperre = SCHREIBSPERRE.lock().unwrap_or_else(|e| e.into_inner());
    wert_setzen_ohne_sperre(abschnitt, schluessel, &wert.into())
}

fn wert_setzen_ohne_sperre(abschnitt: &str, schluessel: &str, wert: &ConfigWert) -> Result<()> {
    // ein Symlink bleibt erhalten
    let pfad = config_pfad();
    let pfad = if pfad.exists() {
        pfad.canonicalize().unwrap_or(pfad)
    } else {
        pfad
    };
    let text = match fs::read(&pfad) {
        Ok(inhalt) => String::from_utf8(inhalt).context("config.toml ist nicht UTF-8")?,
        Err(fehler) if fehler.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(fehler) => return Err(fehler.into()),
    };
    let neu = ersetzt(&text, abschnitt, schluessel, &wert_toml(wert));
    // Schreibweisen wie `modell = { … }` kann ersetzt() nicht ändern: dann lieber nichts schreiben.
    let gelesen = als_toml(&neu)
        .and_then(|tabelle| tabelle.get(abschnitt).cloned())
        .and_then(|abschnitt| abschnitt.get(schluessel).cloned());
    if gelesen.as_ref() != Some(&wert.als_toml()) {
        return Err(anyhow!(
            "[{abschnitt}] {schluessel} lässt sich in {} nicht automatisch ändern",
            pfad.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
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
    tmp.write_all(neu.as_bytes())?;
    if let Ok(meta) = fs::metadata(&pfad) {
        tmp.as_file().set_permissions(meta.permissions())?;
    }
    tmp.persist(&pfad)
        .map_err(|fehler| fehler.error)
        .context("config.toml ersetzen")?;
    Ok(())
}

/// Fehlende KIs hinten an `[modell] auswahl` anhängen (vorher `config.toml.bak`).
/// Liefert die ergänzten.
pub fn auswahl_ergaenzen() -> Result<Vec<String>> {
    let cfg = laden();
    let auswahl: Vec<String> = cfg
        .get("modell")
        .and_then(|m| m.get("auswahl"))
        .and_then(Value::as_array)
        .map(|liste| {
            liste
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let fehlend: Vec<String> = ["claude_code", "gemini", "ollama"]
        .into_iter()
        .filter(|ki| !auswahl.iter().any(|a| a == ki))
        .map(str::to_string)
        .collect();
    if !fehlend.is_empty() {
        let pfad = config_pfad();
        if pfad.exists() {
            fs::copy(
                &pfad,
                pfad.with_file_name(format!(
                    "{}.bak",
                    pfad.file_name().unwrap_or_default().to_string_lossy()
                )),
            )?;
        }
        let mut neu = auswahl;
        neu.extend(fehlend.iter().cloned());
        wert_setzen("modell", "auswahl", neu)?;
    }
    Ok(fehlend)
}

/// Nur für Tests und die Einrichtung: Abschnitt/Wert direkt lesen.
pub fn abschnitt<'a>(cfg: &'a Table, name: &str) -> Option<&'a Table> {
    cfg.get(name).and_then(Value::as_table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    const VORLAGE: &str = r#"# Kopfkommentar
[server]
host = "127.0.0.1"   # nur lokal erreichbar
port = 8765

[modell]
standard = "claude_code"   # Kommentar bleibt
auswahl = ["claude_code", "gemini"]   # KIs im Schalter

[claude_code]
befehl = "claude"
modell = ""           # leer = Standard

# Kommentar vor ollama
[ollama]
modell = "gemma3:4b"
"#;

    // Umgebungsvariablen sind prozessweit: Tests, die sie ändern, laufen nacheinander.
    static UMGEBUNG: StdMutex<()> = StdMutex::new(());

    struct Sandkasten {
        _sperre: std::sync::MutexGuard<'static, ()>,
        ordner: tempfile::TempDir,
        alt_config: Option<std::ffi::OsString>,
    }

    impl Sandkasten {
        fn neu() -> Self {
            let sperre = UMGEBUNG.lock().unwrap_or_else(|e| e.into_inner());
            let ordner = tempfile::tempdir().unwrap();
            let alt_config = env::var_os("GENUT_CONFIG");
            env::set_var("GENUT_CONFIG", ordner.path().join("config.toml"));
            Self {
                _sperre: sperre,
                ordner,
                alt_config,
            }
        }

        fn cfg(&self) -> PathBuf {
            self.ordner.path().join("config.toml")
        }

        fn schreiben(&self, text: &str) {
            fs::write(self.cfg(), text.as_bytes()).unwrap();
        }

        fn lesen(&self) -> String {
            fs::read_to_string(self.cfg()).unwrap()
        }
    }

    impl Drop for Sandkasten {
        fn drop(&mut self) {
            match self.alt_config.take() {
                Some(wert) => env::set_var("GENUT_CONFIG", wert),
                None => env::remove_var("GENUT_CONFIG"),
            }
        }
    }

    #[test]
    fn zeile_ersetzen_alles_andere_bytegleich() {
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        assert_eq!(laden()["ollama"]["modell"].as_str(), Some("gemma3:4b"));
        wert_setzen("ollama", "modell", "qwen3-vl:8b").unwrap();
        assert_eq!(
            s.lesen(),
            VORLAGE.replace("modell = \"gemma3:4b\"", "modell = \"qwen3-vl:8b\"")
        );
        assert_eq!(laden()["ollama"]["modell"].as_str(), Some("qwen3-vl:8b"));
    }

    #[test]
    fn kommentar_hinter_dem_wert_bleibt() {
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        wert_setzen("modell", "standard", "gemini").unwrap();
        assert_eq!(
            s.lesen(),
            VORLAGE.replace("standard = \"claude_code\"", "standard = \"gemini\"")
        );
    }

    #[test]
    fn raute_und_anfuehrungszeichen_im_wert() {
        let s = Sandkasten::neu();
        s.schreiben("[claude_code]\nbefehl = \"a # b\"  # echt\n");
        let wert = "C:\\x\\\"claude\" # 1";
        wert_setzen("claude_code", "befehl", wert).unwrap();
        assert!(s.lesen().ends_with("  # echt\n"));
        assert_eq!(laden()["claude_code"]["befehl"].as_str(), Some(wert));
    }

    #[test]
    fn zeile_am_ende_des_abschnitts_anlegen() {
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        wert_setzen("claude_code", "neu", "x").unwrap();
        assert_eq!(
            s.lesen(),
            VORLAGE.replace("# leer = Standard\n", "# leer = Standard\nneu = \"x\"\n")
        );
    }

    #[test]
    fn abschnitt_am_dateiende_anlegen() {
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        wert_setzen("gemini", "modell", "g").unwrap();
        assert_eq!(s.lesen(), format!("{VORLAGE}\n[gemini]\nmodell = \"g\"\n"));
    }

    #[test]
    fn ohne_zeilenende_und_ohne_datei() {
        let s = Sandkasten::neu();
        wert_setzen("modell", "standard", "gemini").unwrap();
        assert_eq!(s.lesen(), "[modell]\nstandard = \"gemini\"\n");
        s.schreiben("[modell]");
        wert_setzen("modell", "standard", "ollama").unwrap();
        assert_eq!(s.lesen(), "[modell]\nstandard = \"ollama\"\n");
    }

    #[test]
    fn windows_zeilenenden_bleiben() {
        let s = Sandkasten::neu();
        let text = VORLAGE.replace('\n', "\r\n");
        s.schreiben(&text);
        wert_setzen("modell", "standard", "gemini").unwrap();
        wert_setzen("gemini", "modell", "g").unwrap();
        assert_eq!(
            s.lesen(),
            format!(
                "{}\r\n[gemini]\r\nmodell = \"g\"\r\n",
                text.replace("standard = \"claude_code\"", "standard = \"gemini\"")
            )
        );
    }

    #[test]
    fn liste_schreiben_auch_mehrzeilig() {
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        wert_setzen(
            "modell",
            "auswahl",
            vec!["ollama".to_string(), "gemini".to_string()],
        )
        .unwrap();
        assert_eq!(
            s.lesen(),
            VORLAGE.replace("[\"claude_code\", \"gemini\"]", "[\"ollama\", \"gemini\"]")
        );
        s.schreiben(
            "[modell]\nauswahl = [\n  \"gemini\",  # [x]\n]  # Ende\nstandard = \"gemini\"\n",
        );
        wert_setzen(
            "modell",
            "auswahl",
            vec!["gemini".to_string(), "ollama".to_string()],
        )
        .unwrap();
        assert_eq!(
            s.lesen(),
            "[modell]\nauswahl = [\"gemini\", \"ollama\"]  # Ende\nstandard = \"gemini\"\n"
        );
    }

    #[test]
    fn ungueltiges_ergebnis_wird_nicht_geschrieben() {
        let s = Sandkasten::neu();
        let text = "modell = { standard = \"gemini\" }\n";
        s.schreiben(text);
        assert!(wert_setzen("modell", "standard", "ollama").is_err());
        assert_eq!(s.lesen(), text);
    }

    #[cfg(unix)]
    #[test]
    fn atomar_ohne_reste_und_rechte_bleiben() {
        use std::os::unix::fs::PermissionsExt;
        let s = Sandkasten::neu();
        s.schreiben(VORLAGE);
        fs::set_permissions(s.cfg(), fs::Permissions::from_mode(0o644)).unwrap();
        wert_setzen("modell", "standard", "gemini").unwrap();
        assert_eq!(
            fs::metadata(s.cfg()).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let namen: Vec<String> = fs::read_dir(s.ordner.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(namen, ["config.toml"]);
    }

    fn auswahl_ergaenzen_fall(alt: &str, erwartet: &[&str]) {
        let s = Sandkasten::neu();
        s.schreiben(alt);
        let standard = alt.parse::<Table>().unwrap()["modell"]["standard"]
            .as_str()
            .unwrap()
            .to_string();
        let sicherung = s.cfg().with_file_name("config.toml.bak");
        assert_eq!(auswahl_ergaenzen().unwrap(), erwartet[2..]);
        let modell = laden()["modell"].clone();
        assert_eq!(modell["standard"].as_str(), Some(standard.as_str()));
        let auswahl: Vec<&str> = modell["auswahl"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(auswahl, erwartet);
        assert_eq!(fs::read_to_string(&sicherung).unwrap(), alt);

        let neu = s.lesen();
        fs::remove_file(&sicherung).unwrap();
        assert!(auswahl_ergaenzen().unwrap().is_empty());
        assert_eq!(s.lesen(), neu);
        assert!(!sicherung.exists());
    }

    #[test]
    fn auswahl_ergaenzen_alte_versionen() {
        auswahl_ergaenzen_fall(
            "# gen_Ut – Version: Claude\n[server]\nport = 8765\n\n[modell]\nstandard = \"claude_code\"\nauswahl = [\"claude_code\", \"gemini\"]   # KIs im Schalter oben rechts\n\n[gemini]\nmodell = \"\"\n# Schlüssel NICHT hier, sondern in der Datei .env:  GEMINI_API_KEY=…\n\n[funktionen]\nlernplan = true   # ausschalten: lernplan = false\npruefung = true   # braucht die Claude-CLI\n",
            &["claude_code", "gemini", "ollama"],
        );
        auswahl_ergaenzen_fall(
            "# gen_Ut – Version: Gemini\n[modell]\nstandard = \"gemini\"\nauswahl = [\"gemini\", \"claude_code\"]   # KIs im Schalter oben rechts\n\n[ollama]\nurl = \"http://localhost:11434\"\nmodell = \"gemma3:4b\"  # ~4B-Vision-Modell\n",
            &["gemini", "claude_code", "ollama"],
        );
        auswahl_ergaenzen_fall(
            "# gen_Ut – Version: Lokal (Ollama) – EXPERIMENTELL\n[modell]\nstandard = \"ollama\"\nauswahl = [\"ollama\", \"gemini\"]   # KIs im Schalter oben rechts\n\n[pages]\naktiv = false\n",
            &["ollama", "gemini", "claude_code"],
        );
    }

    #[test]
    fn auswahl_ergaenzen_behaelt_fremde_ki() {
        let s = Sandkasten::neu();
        s.schreiben("[modell]\nauswahl = [\"openai_kompatibel\"]\n");
        auswahl_ergaenzen().unwrap();
        let auswahl: Vec<String> = laden()["modell"]["auswahl"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert_eq!(
            auswahl,
            ["openai_kompatibel", "claude_code", "gemini", "ollama"]
        );
    }

    #[test]
    fn standard_und_eigene_abschnitte_werden_gemischt() {
        let s = Sandkasten::neu();
        s.schreiben("[server]\nport = 9000\n[neu]\nx = 1\n");
        let cfg = laden();
        assert_eq!(cfg["server"]["host"].as_str(), Some("127.0.0.1"));
        assert_eq!(cfg["server"]["port"].as_integer(), Some(9000));
        assert_eq!(cfg["neu"]["x"].as_integer(), Some(1));
        assert_eq!(cfg["funktionen"]["pruefung"].as_str(), Some("auto"));
    }
}
