//! KI-Modelle: Claude Code (CLI), Gemini (API) und Ollama (lokal).
//!
//! [`Modell::text`] liefert Transkripte, [`Modell::json`] strukturierte Inhalte.

use crate::config::{laden, wurzel};
use crate::prozess::ausfuehren;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

pub const PLATZHALTER: &str = "{{bild_hinweis}}";

#[derive(Debug, thiserror::Error)]
pub enum ModellFehler {
    #[error("{0}")]
    Text(String),
}

pub type Ergebnis<T> = Result<T, ModellFehler>;

pub fn fehler(text: impl Into<String>) -> ModellFehler {
    ModellFehler::Text(text.into())
}

pub trait Modell: Send + Sync {
    fn name(&self) -> &'static str;

    fn text(&self, prompt: &str, bilder: &[PathBuf]) -> Ergebnis<String>;

    fn json(&self, prompt: &str, schema: &Value, bilder: &[PathBuf]) -> Ergebnis<Value>;

    /// Kleines Modell: Beispiel-Patch im Prompt hilft beim Format.
    fn beispiele(&self) -> bool {
        false
    }

    /// Abweichendes bbox-Format, z. B. Gemini `box_2d`.
    fn bbox_format(&self) -> Option<&'static str> {
        None
    }
}

pub fn bild_hinweis_einsetzen(prompt: &str, hinweis: &str) -> String {
    if prompt.contains(PLATZHALTER) {
        prompt.replace(PLATZHALTER, hinweis)
    } else if hinweis.is_empty() {
        prompt.to_string()
    } else {
        format!("{hinweis}\n\n{prompt}")
    }
}

pub fn anhang_hinweis(bilder: &[PathBuf]) -> String {
    if bilder.is_empty() {
        return String::new();
    }
    let namen = bilder
        .iter()
        .map(|b| {
            b.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("Die Fotos sind in dieser Reihenfolge angehängt: {namen}.")
}

pub fn b64(pfad: &Path) -> Ergebnis<String> {
    let bytes =
        std::fs::read(pfad).map_err(|e| fehler(format!("{} nicht lesbar: {e}", pfad.display())))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn mime(pfad: &Path) -> &'static str {
    match pfad
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "png" => "image/png",
        "webp" => "image/webp",
        "heic" | "heif" => "image/heic",
        "pdf" => "application/pdf",
        "gif" => "image/gif",
        _ => "image/jpeg",
    }
}

/// JSON aus einer Textantwort holen (auch aus ```json-Blöcken).
pub fn json_aus_text(text: &str) -> Ergebnis<Value> {
    static BLOCK: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?s)```(?:json)?\s*(\{.*\})\s*```").unwrap());
    let mut text = text.trim().to_string();
    if let Some(m) = BLOCK.captures(&text) {
        text = m[1].to_string();
    } else if let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) {
        if b > a {
            text = text[a..=b].to_string();
        }
    }
    serde_json::from_str(&text).map_err(|e| fehler(format!("Antwort ist kein gültiges JSON: {e}")))
}

fn cfg_text(cfg: &toml::Table, abschnitt: &str, schluessel: &str) -> Option<String> {
    cfg.get(abschnitt)?
        .get(schluessel)?
        .as_str()
        .map(str::to_string)
}

pub fn waehlen(name: &str) -> Ergebnis<Box<dyn Modell>> {
    let cfg = laden();
    match name {
        "claude_code" => Ok(Box::new(ClaudeCode::neu(
            cfg_text(&cfg, "claude_code", "befehl").unwrap_or_else(|| "claude".into()),
            cfg_text(&cfg, "claude_code", "modell").unwrap_or_default(),
        ))),
        "gemini" => Ok(Box::new(Gemini::neu(
            cfg_text(&cfg, "gemini", "modell").unwrap_or_default(),
            cfg_text(&cfg, "gemini", "basis_url").unwrap_or_default(),
        ))),
        "ollama" => Ok(Box::new(Ollama::neu(
            cfg_text(&cfg, "ollama", "url").unwrap_or_default(),
            cfg_text(&cfg, "ollama", "modell").unwrap_or_default(),
        ))),
        _ => Err(fehler(format!("unbekanntes Modell {name:?}"))),
    }
}

// ---------------------------------------------------------------- Claude Code

pub const CLAUDE_TIMEOUT: u64 = 900;

fn in_path(name: &str) -> Option<PathBuf> {
    let pfad = std::env::var_os("PATH")?;
    for ordner in std::env::split_paths(&pfad) {
        let kandidat = ordner.join(name);
        if kandidat.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = std::fs::metadata(&kandidat) {
                    if meta.permissions().mode() & 0o111 == 0 {
                        continue;
                    }
                }
            }
            return Some(kandidat);
        }
    }
    None
}

pub struct ClaudeCode {
    pub befehl: String,
    pub modell: String,
}

impl ClaudeCode {
    pub fn neu(befehl: String, modell: String) -> Self {
        let befehl = Self::befehl_finden(&befehl);
        Self { befehl, modell }
    }

    fn befehl_finden(befehl: &str) -> String {
        if in_path(befehl).is_some() {
            return befehl.to_string();
        }
        if befehl != "claude" && in_path("claude").is_some() {
            return "claude".to_string();
        }
        let name = if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        };
        let lokal = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".local/bin")
            .join(name);
        if lokal.is_file() {
            lokal.to_string_lossy().into_owned()
        } else {
            befehl.to_string()
        }
    }

    fn hinweis(&self, bilder: &[PathBuf]) -> String {
        if bilder.is_empty() {
            return String::new();
        }
        let zeilen = bilder
            .iter()
            .map(|b| format!("- {}", b.resolve_display().display()))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Lies zuerst diese Fotos (in dieser Reihenfolge) mit dem Read-Tool. \
             Benutze sonst keine Werkzeuge.\n{zeilen}"
        )
    }

    fn aufruf(&self, prompt: &str, bilder: &[PathBuf], schema: Option<&Value>) -> Ergebnis<Value> {
        let prompt = bild_hinweis_einsetzen(prompt, &self.hinweis(bilder));
        let mut cmd = std::process::Command::new(&self.befehl);
        cmd.arg("-p")
            .arg(&prompt)
            .arg("--output-format")
            .arg("json")
            // Fotos sind fremde Daten: keine schreibenden oder ausführenden Werkzeuge
            .arg("--disallowedTools")
            .arg("Bash,Edit,Write,NotebookEdit,WebFetch,WebSearch,Agent");
        if !bilder.is_empty() {
            cmd.arg("--allowedTools").arg("Read");
            let mut ordner: Vec<PathBuf> = bilder
                .iter()
                .map(|b| {
                    b.resolve_display()
                        .parent()
                        .unwrap_or(Path::new("."))
                        .to_path_buf()
                })
                .collect();
            ordner.sort();
            ordner.dedup();
            for d in ordner {
                cmd.arg("--add-dir").arg(d);
            }
        }
        if let Some(schema) = schema {
            cmd.arg("--json-schema")
                .arg(serde_json::to_string(schema).unwrap_or_else(|_| "{}".to_string()));
        }
        if !self.modell.is_empty() {
            cmd.arg("--model").arg(&self.modell);
        }
        if let Some(erstes) = bilder.first() {
            cmd.current_dir(erstes.resolve_display().parent().unwrap_or(Path::new(".")));
        }
        let ausgabe =
            ausfuehren(&mut cmd, None, Duration::from_secs(CLAUDE_TIMEOUT)).map_err(|e| match e
                .kind()
            {
                std::io::ErrorKind::NotFound => {
                    fehler(format!("Claude-Code-CLI nicht gefunden ({})", self.befehl))
                }
                std::io::ErrorKind::TimedOut => fehler(format!(
                    "Claude Code hat nach {CLAUDE_TIMEOUT} s nicht geantwortet"
                )),
                _ => fehler(format!("Claude Code: {e}")),
            })?;
        let stdout = ausgabe.stdout_text();
        let daten: Value = serde_json::from_str(&stdout).map_err(|_| {
            let text = if ausgabe.stderr.is_empty() {
                stdout
            } else {
                ausgabe.stderr_text()
            };
            let text: String = text
                .chars()
                .rev()
                .take(800)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            fehler(format!("Claude Code (Exit {}): {text}", ausgabe.status))
        })?;
        if !ausgabe.status.success() || daten.get("is_error").and_then(Value::as_bool) == Some(true)
        {
            let text = daten
                .get("result")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| ausgabe.stderr_text());
            let text: String = text
                .chars()
                .rev()
                .take(800)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            return Err(fehler(format!("Claude Code meldet Fehler: {text}")));
        }
        Ok(daten)
    }
}

impl Modell for ClaudeCode {
    fn name(&self) -> &'static str {
        "claude_code"
    }

    fn text(&self, prompt: &str, bilder: &[PathBuf]) -> Ergebnis<String> {
        Ok(self
            .aufruf(prompt, bilder, None)?
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string())
    }

    fn json(&self, prompt: &str, schema: &Value, bilder: &[PathBuf]) -> Ergebnis<Value> {
        let daten = self.aufruf(prompt, bilder, Some(schema))?;
        if let Some(wert) = daten.get("structured_output") {
            if wert.is_object() {
                return Ok(wert.clone());
            }
        }
        json_aus_text(daten.get("result").and_then(Value::as_str).unwrap_or(""))
    }
}

trait PfadAnzeige {
    fn resolve_display(&self) -> PathBuf;
}

impl PfadAnzeige for PathBuf {
    fn resolve_display(&self) -> PathBuf {
        self.canonicalize().unwrap_or_else(|_| self.clone())
    }
}

// ---------------------------------------------------------------- Gemini

pub const GEMINI_TIMEOUT: u64 = 600;
pub const GEMINI_BASIS: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const GEMINI_VERSUCHE: usize = 5;

static ZU_KOMPLEX: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Schlüssel aus Umgebung oder `.env` im Projektordner.
pub fn gemini_schluessel() -> Option<String> {
    for name in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
        if let Ok(wert) = std::env::var(name) {
            if !wert.trim().is_empty() {
                return Some(wert.trim().to_string());
            }
        }
    }
    let env = wurzel().join(".env");
    let text = std::fs::read_to_string(env).ok()?;
    let re = regex::Regex::new(
        r#"\s*(?:export\s+)?(GEMINI_API_KEY|GOOGLE_API_KEY)\s*=\s*['"]?([^'"\s#]+)"#,
    )
    .unwrap();
    re.captures(&text).map(|m| m[2].to_string())
}

fn version(name: &str) -> Vec<u32> {
    let letzter = name.split('/').next_back().unwrap_or(name);
    regex::Regex::new(r"\d+")
        .unwrap()
        .find_iter(letzter)
        .take(3)
        .map(|m| m.as_str().parse().unwrap_or(0))
        .collect()
}

fn konfig(modell: &str, mut basis: serde_json::Map<String, Value>) -> Value {
    let v = version(modell);
    if v.first().copied().unwrap_or(0) < 3 && !v.is_empty() {
        basis.insert("temperature".into(), json!(0.2));
    }
    Value::Object(basis)
}

fn http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

#[derive(Default)]
struct GeminiZustand {
    nr: usize,
    liste: Option<Vec<String>>,
    gruende: HashMap<String, u16>,
}

pub struct Gemini {
    pub modell: String,
    pub basis: String,
    zustand: Mutex<GeminiZustand>,
}

impl Gemini {
    pub fn neu(modell: String, basis: String) -> Self {
        Self {
            modell,
            basis: if basis.is_empty() {
                GEMINI_BASIS.to_string()
            } else {
                basis.trim_end_matches('/').to_string()
            },
            zustand: Mutex::new(GeminiZustand::default()),
        }
    }

    fn key(&self) -> Ergebnis<String> {
        gemini_schluessel().ok_or_else(|| {
            fehler(
                "Kein Gemini-Schlüssel: GEMINI_API_KEY in .env oder als Umgebungsvariable setzen \
                 (gratis unter https://aistudio.google.com/apikey)",
            )
        })
    }

    fn kandidaten(&self) -> Ergebnis<Vec<String>> {
        if !self.modell.is_empty() {
            return Ok(vec![self.modell.clone()]);
        }
        {
            let z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(liste) = &z.liste {
                return Ok(liste.clone());
            }
        }
        let key = self.key()?;
        let agent = http_agent(Duration::from_secs(30));
        let mut antwort = agent
            .get(&format!("{}/models?pageSize=200", self.basis))
            .header("x-goog-api-key", key)
            .call()
            .map_err(|e| fehler(format!("Gemini-Modellliste nicht abrufbar: {e}")))?;
        let text = antwort
            .body_mut()
            .read_to_string()
            .map_err(|e| fehler(format!("Gemini-Modellliste nicht abrufbar: {e}")))?;
        if !antwort.status().is_success() {
            return Err(fehler(format!(
                "Gemini-Modellliste nicht abrufbar: HTTP {}",
                antwort.status()
            )));
        }
        let daten: Value = serde_json::from_str(&text)
            .map_err(|e| fehler(format!("Gemini-Modellliste nicht lesbar: {e}")))?;
        let re = regex::Regex::new(r"gemini-[\d.]+-flash(-preview|-lite)?$").unwrap();
        let mut namen: Vec<String> = daten
            .get("models")
            .and_then(Value::as_array)
            .map(|modelle| {
                modelle
                    .iter()
                    .filter(|m| {
                        m.get("supportedGenerationMethods")
                            .and_then(Value::as_array)
                            .is_some_and(|methoden| {
                                methoden
                                    .iter()
                                    .any(|x| x.as_str() == Some("generateContent"))
                            })
                    })
                    .filter_map(|m| m.get("name").and_then(Value::as_str))
                    .filter(|n| re.is_match(n) && !n.contains("gemini-2."))
                    .map(|n| n.split('/').next_back().unwrap_or(n).to_string())
                    .collect()
            })
            .unwrap_or_default();
        if namen.is_empty() {
            return Err(fehler(
                "Kein passendes Gemini-Flash-Modell gefunden – in config.toml [gemini] modell eintragen",
            ));
        }
        namen.sort_by_key(|n| (!n.contains("lite"), version(n), !n.contains("preview")));
        namen.reverse();
        let mut z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
        z.liste = Some(namen.clone());
        Ok(namen)
    }

    fn aktuelles_modell(&self) -> Ergebnis<String> {
        let liste = self.kandidaten()?;
        let z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
        Ok(liste.get(z.nr).cloned().unwrap_or_else(|| liste[0].clone()))
    }

    fn weiter_zum_naechsten(&self) -> Ergebnis<bool> {
        let anzahl = self.kandidaten()?.len();
        let mut z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
        if z.nr + 1 < anzahl {
            z.nr += 1;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn aufruf(
        &self,
        prompt: &str,
        bilder: &[PathBuf],
        schema: Option<&Value>,
        schema_im_prompt: bool,
    ) -> Ergebnis<String> {
        let mut teile =
            vec![json!({"text": bild_hinweis_einsetzen(prompt, &anhang_hinweis(bilder))})];
        for b in bilder {
            teile.push(json!({"inline_data": {"mime_type": mime(b), "data": b64(b)?}}));
        }
        let mut konfig_basis = serde_json::Map::new();
        if let Some(schema) = schema {
            konfig_basis.insert("responseMimeType".into(), json!("application/json"));
            if !schema_im_prompt {
                konfig_basis.insert("responseJsonSchema".into(), schema.clone());
            }
        }
        let key = self.key()?;
        let agent = http_agent(Duration::from_secs(GEMINI_TIMEOUT));
        let mut warten = 10.0f64;
        let mut ueberlastet = 0;
        let mut letzte: Option<(u16, String)> = None;
        for versuch in 0..GEMINI_VERSUCHE * 2 {
            let modell = self.aktuelles_modell()?;
            let url = format!("{}/models/{modell}:generateContent", self.basis);
            let body = json!({
                "contents": [{"role": "user", "parts": teile}],
                "generationConfig": konfig(&modell, konfig_basis.clone()),
            });
            let antwort = agent
                .post(&url)
                .header("x-goog-api-key", &key)
                .send_json(&body);
            let (status, text) = match antwort {
                Ok(mut r) => {
                    let status = r.status().as_u16();
                    let text = r.body_mut().read_to_string().unwrap_or_default();
                    (status, text)
                }
                Err(e) => {
                    if versuch == GEMINI_VERSUCHE * 2 - 1 {
                        return Err(fehler(format!("Gemini nicht erreichbar: {e}")));
                    }
                    std::thread::sleep(Duration::from_secs_f64(warten));
                    warten = (warten * 2.0).min(120.0);
                    continue;
                }
            };
            if status >= 400 {
                let mut z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
                z.gruende.insert(modell.clone(), status);
            }
            letzte = Some((status, text.clone()));
            if [500, 502, 503, 504].contains(&status) {
                ueberlastet += 1;
                if ueberlastet >= 2 && self.weiter_zum_naechsten()? {
                    ueberlastet = 0;
                    continue;
                }
                if versuch < GEMINI_VERSUCHE * 2 - 1 {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            }
            if status == 404 && self.weiter_zum_naechsten()? {
                continue;
            }
            if status == 429 && text.contains("PerDay") && self.weiter_zum_naechsten()? {
                continue;
            }
            if status == 429 && versuch < GEMINI_VERSUCHE * 2 - 1 {
                let retry = regex::Regex::new(r#""retryDelay":\s*"(\d+)"#)
                    .unwrap()
                    .captures(&text)
                    .map(|m| m[1].parse::<f64>().unwrap_or(0.0))
                    .unwrap_or(0.0);
                std::thread::sleep(Duration::from_secs_f64(warten.max(retry + 1.0)));
                warten = (warten * 2.0).min(120.0);
                continue;
            }
            break;
        }
        let (status, text) = letzte.ok_or_else(|| fehler("Gemini: keine Antwort"))?;
        if status == 429 && text.contains("PerDay") {
            return Err(fehler(
                "Gemini: Tageslimit des Gratis-Kontingents bei allen Flash-Modellen erreicht – \
                 morgen wieder oder in der Kopfzeile auf Claude umschalten",
            ));
        }
        if status >= 500 {
            return Err(fehler(format!(
                "Gemini ist gerade überlastet (alle Flash-Modelle) – in ein paar Minuten nochmal \
                 versuchen oder auf Claude umschalten. HTTP {status}"
            )));
        }
        if status >= 400 {
            let gruende = {
                let z = self.zustand.lock().unwrap_or_else(|e| e.into_inner());
                format!("{:?}", z.gruende)
            };
            let text: String = text.chars().take(600).collect();
            return Err(fehler(format!(
                "Gemini HTTP {status} (Modelle: {gruende}): {text}"
            )));
        }
        let daten: Value = serde_json::from_str(&text)
            .map_err(|e| fehler(format!("Gemini-Antwort nicht lesbar: {e}")))?;
        let kandidat = daten
            .get("candidates")
            .and_then(|c| c.get(0))
            .ok_or_else(|| {
                let grund = daten
                    .get("promptFeedback")
                    .cloned()
                    .or_else(|| {
                        daten
                            .get("candidates")
                            .and_then(|c| c.get(0))
                            .and_then(|k| k.get("finishReason"))
                            .cloned()
                    })
                    .unwrap_or(Value::Null);
                let text: String = serde_json::to_string(&daten)
                    .unwrap_or_default()
                    .chars()
                    .take(400)
                    .collect();
                fehler(format!("Gemini lieferte keinen Text ({grund}): {text}"))
            })?;
        let text: String = kandidat
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
            .map(|teile| {
                teile
                    .iter()
                    .filter(|t| t.get("thought").and_then(Value::as_bool) != Some(true))
                    .filter_map(|t| t.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default();
        if kandidat.get("finishReason").and_then(Value::as_str) == Some("MAX_TOKENS") {
            return Err(fehler(
                "Gemini-Antwort abgeschnitten (MAX_TOKENS) – weniger Themen auf einmal generieren",
            ));
        }
        Ok(text)
    }
}

impl Modell for Gemini {
    fn name(&self) -> &'static str {
        "gemini"
    }

    fn beispiele(&self) -> bool {
        true
    }

    fn bbox_format(&self) -> Option<&'static str> {
        Some("box_2d")
    }

    fn text(&self, prompt: &str, bilder: &[PathBuf]) -> Ergebnis<String> {
        Ok(self.aufruf(prompt, bilder, None, false)?.trim().to_string())
    }

    fn json(&self, prompt: &str, schema: &Value, bilder: &[PathBuf]) -> Ergebnis<Value> {
        let roh = serde_json::to_string(schema).unwrap_or_default();
        let komplex = ZU_KOMPLEX
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&roh);
        if !komplex {
            match self.aufruf(prompt, bilder, Some(schema), false) {
                Ok(text) => return json_aus_text(&text),
                Err(e) => {
                    if !(e.to_string().contains("HTTP 400")
                        && e.to_string().contains("INVALID_ARGUMENT"))
                    {
                        return Err(e);
                    }
                    ZU_KOMPLEX
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(roh.clone());
                }
            }
        }
        let p = format!(
            "{prompt}\n\n## Antwortformat\n\nAntworte ausschließlich mit einem JSON-Objekt, das genau diesem \
             JSON-Schema entspricht (Felder, Pflichtfelder, erlaubte Werte bei `const`/`enum`):\n\n{roh}"
        );
        json_aus_text(&self.aufruf(&p, bilder, Some(schema), true)?)
    }
}

// ---------------------------------------------------------------- Ollama

pub const OLLAMA_TIMEOUT: u64 = 1800;

pub struct Ollama {
    pub url: String,
    pub modell: String,
}

impl Ollama {
    pub fn neu(url: String, modell: String) -> Self {
        let url = if url.is_empty() {
            "http://localhost:11434".to_string()
        } else {
            url
        };
        Self {
            url: format!("{}/api/chat", url.trim_end_matches('/')),
            modell: if modell.is_empty() {
                "gemma3:4b".to_string()
            } else {
                modell
            },
        }
    }

    fn aufruf(&self, prompt: &str, bilder: &[PathBuf], schema: Option<&Value>) -> Ergebnis<String> {
        let mut msg = json!({
            "role": "user",
            "content": bild_hinweis_einsetzen(prompt, &anhang_hinweis(bilder)),
        });
        if !bilder.is_empty() {
            let bilder: Ergebnis<Vec<String>> = bilder.iter().map(|b| b64(b)).collect();
            msg["images"] = json!(bilder?);
        }
        let mut body = json!({
            "model": self.modell,
            "stream": false,
            "messages": [msg],
            "options": {"temperature": 0.2, "num_ctx": 16384},
        });
        if let Some(schema) = schema {
            body["format"] = schema.clone();
        }
        let agent = http_agent(Duration::from_secs(OLLAMA_TIMEOUT));
        let mut antwort = agent
            .post(&self.url)
            .send_json(&body)
            .map_err(|e| fehler(format!("Ollama nicht erreichbar ({}): {e}", self.url)))?;
        let status = antwort.status();
        let text = antwort.body_mut().read_to_string().unwrap_or_default();
        if status.as_u16() >= 400 {
            let text: String = text.chars().take(600).collect();
            return Err(fehler(format!("Ollama HTTP {status}: {text}")));
        }
        let daten: Value = serde_json::from_str(&text)
            .map_err(|e| fehler(format!("Ollama-Antwort nicht lesbar: {e}")))?;
        Ok(daten
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }
}

impl Modell for Ollama {
    fn name(&self) -> &'static str {
        "ollama"
    }

    fn beispiele(&self) -> bool {
        true
    }

    fn text(&self, prompt: &str, bilder: &[PathBuf]) -> Ergebnis<String> {
        Ok(self.aufruf(prompt, bilder, None)?.trim().to_string())
    }

    fn json(&self, prompt: &str, schema: &Value, bilder: &[PathBuf]) -> Ergebnis<Value> {
        json_aus_text(&self.aufruf(prompt, bilder, Some(schema))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_aus_text_varianten() {
        assert_eq!(json_aus_text(r#"{"a": 1}"#).unwrap(), json!({"a": 1}));
        assert_eq!(
            json_aus_text("Hier:\n```json\n{\"a\": 2}\n```\nEnde").unwrap(),
            json!({"a": 2})
        );
        assert_eq!(
            json_aus_text("Text {\"a\": 3} mehr").unwrap(),
            json!({"a": 3})
        );
        assert!(json_aus_text("kein json").is_err());
    }

    #[test]
    fn hinweise() {
        assert_eq!(bild_hinweis_einsetzen("A {{bild_hinweis}} B", "H"), "A H B");
        assert_eq!(bild_hinweis_einsetzen("A", "H"), "H\n\nA");
        assert_eq!(bild_hinweis_einsetzen("A", ""), "A");
        assert_eq!(
            anhang_hinweis(&[PathBuf::from("/x/001.jpg"), PathBuf::from("/x/002.jpg")]),
            "Die Fotos sind in dieser Reihenfolge angehängt: 001.jpg, 002.jpg."
        );
        assert_eq!(anhang_hinweis(&[]), "");
    }

    #[test]
    fn version_und_konfig() {
        assert_eq!(version("models/gemini-2.5-flash"), vec![2, 5]);
        let basis = serde_json::Map::new();
        assert_eq!(
            konfig("gemini-2.5-flash", basis.clone())["temperature"],
            0.2
        );
        assert!(konfig("gemini-3-flash", basis.clone())
            .get("temperature")
            .is_none());
        assert!(konfig("gemini-flash-latest", basis)
            .get("temperature")
            .is_none());
    }
}
