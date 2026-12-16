//! Lokaler Server: Web-UI + API (axum-Port von `server.py`).

use crate::config::{self, laden, wert_setzen, ConfigWert};
use crate::error::{AppError, Result};
use crate::export;
use crate::faecher;
use crate::gruppen;
use crate::modelle;
use crate::patch;
use crate::pipeline::{self, Pipeline, PipelineFehler};
use crate::projekt::Projekt;
use crate::projektliste;
use crate::pruefer;
use crate::render;
use crate::schema::{Dokument, Einstellungen, Fach, FotoArt, FotoStatus, Modell};
use crate::text::falten;
use axum::{
    body::Bytes,
    extract::{multipart::Multipart, Path as AxumPath, Query, State},
    http::{header, HeaderMap},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Redirect, Response,
    },
    routing::{get, patch, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tokio_stream::{wrappers::ReceiverStream, Stream};

pub const UI_STAND: u32 = 3;

// ---------------------------------------------------------------- Zustand

#[derive(Clone)]
pub struct Zustand {
    pub jobs: Arc<Jobs>,
    pub port: u16,
}

impl Zustand {
    pub fn neu(port: u16) -> Self {
        Self {
            jobs: Arc::new(Jobs::neu()),
            port,
        }
    }
}

pub struct Job {
    pub id: String,
    pub slug: String,
    pub art: String,
    pub events: Mutex<Vec<Value>>,
    pub fertig: AtomicBool,
    pub abgebrochen: AtomicBool,
    pub notify: tokio::sync::Notify,
}

impl Job {
    pub fn neu(slug: &str, art: &str) -> Self {
        let uuid = uuid::Uuid::new_v4().simple().to_string();
        Self {
            id: uuid[..12].to_string(),
            slug: slug.to_string(),
            art: art.to_string(),
            events: Mutex::new(Vec::new()),
            fertig: AtomicBool::new(false),
            abgebrochen: AtomicBool::new(false),
            notify: tokio::sync::Notify::new(),
        }
    }

    pub fn emit(&self, wert: Value) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(wert);
        self.notify.notify_one();
    }

    /// Markiert den Auftrag als abgebrochen. `fertig` wird sofort gesetzt, damit für das Projekt
    /// wieder ein neuer Auftrag gestartet werden kann.
    pub fn abbrechen(&self) -> bool {
        if self.fertig.load(Ordering::Acquire) {
            return false;
        }
        self.abgebrochen.store(true, Ordering::Release);
        self.fertig.store(true, Ordering::Release);
        self.emit(json!({"typ": "abgebrochen", "text": "Auftrag abgebrochen"}));
        true
    }

    pub fn ist_abgebrochen(&self) -> bool {
        self.abgebrochen.load(Ordering::Acquire)
    }
}

pub struct Jobs {
    pub jobs: Mutex<HashMap<String, Arc<Job>>>,
}

impl Jobs {
    pub fn neu() -> Self {
        Self {
            jobs: Mutex::new(HashMap::new()),
        }
    }

    pub fn laufend(&self, slug: &str) -> Option<String> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|j| j.slug == slug && !j.fertig.load(Ordering::Acquire))
            .map(|j| j.id.clone())
    }

    pub fn starten(
        &self,
        slug: &str,
        art: &str,
        aufgabe: Box<dyn FnOnce(Arc<Job>) -> std::result::Result<Value, PipelineFehler> + Send>,
    ) -> Result<Arc<Job>> {
        let job = Arc::new(Job::neu(slug, art));
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if jobs
                .values()
                .any(|j| j.slug == slug && !j.fertig.load(Ordering::Acquire))
            {
                return Err(AppError::conflict(
                    "Für dieses Projekt läuft bereits ein Auftrag",
                ));
            }
            jobs.insert(job.id.clone(), job.clone());
        }
        let job_lauf = job.clone();
        tokio::spawn(async move {
            let j = job_lauf.clone();
            let ergebnis = tokio::task::spawn_blocking(move || aufgabe(j)).await;
            match ergebnis {
                Ok(Ok(wert)) => {
                    if !job_lauf.ist_abgebrochen() {
                        job_lauf.emit(json!({"typ": "fertig", "ergebnis": wert, "text": "Fertig"}));
                    }
                }
                Ok(Err(PipelineFehler::Abbruch)) => {
                    job_lauf.abbrechen();
                }
                Ok(Err(fehler)) => {
                    if !job_lauf.ist_abgebrochen() {
                        job_lauf.emit(json!({"typ": "fehler", "text": fehler.to_string()}));
                    }
                }
                Err(join) => {
                    job_lauf.emit(
                        json!({"typ": "fehler", "text": format!("Auftrag abgestürzt: {join}")}),
                    );
                }
            }
            job_lauf.fertig.store(true, Ordering::Release);
            job_lauf.notify.notify_one();
        });
        Ok(job)
    }

    pub fn abbrechen(&self, id: &str) -> bool {
        let job = self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned();
        job.map(|j| j.abbrechen()).unwrap_or(false)
    }
}

// ---------------------------------------------------------------- Router

pub fn router(zustand: Zustand) -> Router {
    Router::new()
        .route("/", get(start))
        .route("/ui", get(ui_index))
        .route("/ui/", get(ui_index))
        .route("/ui/{*pfad}", get(ui_datei))
        .route("/mermaid.js", get(mermaid_js))
        .route("/mathjax.js", get(mathjax_js))
        // Projekte
        .route("/api/projekte", get(projekte).post(projekt_neu))
        .route("/api/projektliste", get(projektliste_abfrage))
        .route(
            "/api/projekte/{slug}",
            get(projekt_lesen)
                .patch(projekt_aendern)
                .delete(projekt_loeschen),
        )
        .route("/api/projekte/{slug}/themen", get(projekt_themen))
        .route("/api/projekte/{slug}/neu_bauen", post(neu_bauen))
        // Formelsammlung
        .route("/api/projekte/{slug}/formeln", get(formeln_liste))
        .route(
            "/api/projekte/{slug}/formelauswahl",
            put(formelauswahl_speichern),
        )
        .route(
            "/api/projekte/{slug}/formelsammlung",
            post(formelsammlung_erstellen),
        )
        .route(
            "/api/projekte/{slug}/formelsammlung.pdf",
            get(formelsammlung_pdf),
        )
        .route("/api/projekte/{slug}/diagramme/offen", get(diagramme_offen))
        .route(
            "/api/projekte/{slug}/diagramme/{h}",
            put(diagramm_speichern),
        )
        // Gruppen
        .route("/api/gruppen", get(gruppen_liste).post(gruppe_neu))
        .route(
            "/api/gruppen/{id}",
            patch(gruppe_aendern).delete(gruppe_loeschen),
        )
        // Fotos
        .route(
            "/api/projekte/{slug}/fotos",
            post(fotos_hoch).patch(fotos_sortieren),
        )
        .route(
            "/api/projekte/{slug}/fotos/{datei}",
            get(foto).delete(foto_loeschen),
        )
        // Transkripte
        .route(
            "/api/projekte/{slug}/transkripte/{datei}",
            get(transkript).put(transkript_speichern),
        )
        .route(
            "/api/projekte/{slug}/dokumente/{datei}/neu_einlesen",
            post(dokument_neu_einlesen),
        )
        // Aufträge
        .route("/api/projekte/{slug}/jobs", post(job_starten))
        .route("/api/jobs/{job_id}/events", get(job_events))
        .route("/api/jobs/{job_id}/abbrechen", post(job_abbrechen))
        // Inhalt
        .route(
            "/api/projekte/{slug}/inhalt",
            get(inhalt).put(inhalt_speichern),
        )
        .route(
            "/api/projekte/{slug}/elemente/{id}",
            get(element).delete(element_loeschen),
        )
        // Seite / Export
        .route("/api/projekte/{slug}/seite", get(seite))
        .route("/api/projekte/{slug}/download", get(download))
        .route(
            "/api/projekte/{slug}/pages",
            get(pages_info).post(pages_veroeffentlichen),
        )
        // Einstellungen
        .route("/api/faecher", get(faecher_liste))
        .route("/api/einstellungen", get(einstellungen))
        .route("/api/ki", get(ki_status_route).put(ki_setzen))
        .route("/api/modelle/{name}/test", post(modell_test))
        .with_state(zustand)
}

// ---------------------------------------------------------------- Hilfen

fn projekt(slug: &str) -> Result<Projekt> {
    Projekt::laden(slug).map_err(AppError::from)
}

fn uebersicht(p: &Projekt, jobs: &Jobs) -> Result<Value> {
    Ok(p.uebersicht(jobs.laufend(&p.slug()).as_deref())?)
}

fn inhaltstyp(pfad: &Path) -> &'static str {
    match pfad
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn datei_antwort(pfad: &Path, cache: Option<&str>) -> Result<Response> {
    let bytes = std::fs::read(pfad)?;
    let mut antwort = (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static(inhaltstyp(pfad)),
        )],
        bytes,
    )
        .into_response();
    if let Some(cache) = cache {
        antwort.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_str(cache).unwrap(),
        );
    }
    Ok(antwort)
}

fn anhang_antwort(pfad: &Path, dateiname: &str, typ: &str) -> Result<Response> {
    let bytes = std::fs::read(pfad)?;
    let mut antwort = (
        [
            (header::CONTENT_TYPE, typ.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{dateiname}\""),
            ),
        ],
        bytes,
    )
        .into_response();
    antwort.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(antwort)
}

fn schreibschutz(headers: &HeaderMap, port: u16) -> Result<()> {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_lowercase);
    let kopf = headers.get("x-genut").and_then(|v| v.to_str().ok());
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if kopf != Some("1")
        || !hosts.contains(&host)
        || origin.is_some_and(|o| o != format!("http://{host}"))
    {
        return Err(AppError::forbidden(
            "Anfrage abgelehnt: Sie kommt nicht aus der gen_Ut-Oberfläche",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- UI

async fn start() -> Redirect {
    Redirect::temporary(&format!("/ui/?v={UI_STAND}"))
}

async fn ui_index() -> Result<Response> {
    ui_datei(AxumPath("index.html".to_string())).await
}

async fn ui_datei(AxumPath(pfad): AxumPath<String>) -> Result<Response> {
    let basis = config::wurzel().join("ui");
    let mut ziel = basis.join(pfad.trim_start_matches('/'));
    if ziel.is_dir() {
        ziel = ziel.join("index.html");
    }
    let kanonisch = ziel.canonicalize().unwrap_or_else(|_| ziel.clone());
    let basis_kanonisch = basis.canonicalize().unwrap_or_else(|_| basis.clone());
    if !kanonisch.starts_with(&basis_kanonisch) || !kanonisch.is_file() {
        return Err(AppError::not_found("Datei nicht gefunden"));
    }
    datei_antwort(&kanonisch, Some("no-cache"))
}

async fn mermaid_js() -> Result<Response> {
    let pfad = config::wurzel()
        .join("node_modules")
        .join("mermaid")
        .join("dist")
        .join("mermaid.min.js");
    if !pfad.exists() {
        return Err(AppError::not_found("npm install fehlt (mermaid)"));
    }
    datei_antwort(&pfad, None)
}

async fn mathjax_js() -> Result<Response> {
    let pfad = config::wurzel()
        .join("node_modules")
        .join("mathjax-full")
        .join("es5")
        .join("tex-svg-full.js");
    if !pfad.exists() {
        return Err(AppError::not_found("npm install fehlt"));
    }
    datei_antwort(&pfad, None)
}

// ---------------------------------------------------------------- Themen / Diagramme

async fn projekt_themen(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if !p.hat_inhalt() {
        return Ok(Json(json!([])));
    }
    let doc = p.inhalt()?;
    let liste: Vec<Value> = doc
        .themen
        .iter()
        .map(|t| {
            json!({"id": t.id, "titel": t.titel, "kurz": t.kurz,
                   "umfang": crate::themen::last(t, &doc)})
        })
        .collect();
    Ok(Json(json!(liste)))
}

fn diagramme(doc: &Dokument) -> Map<String, Value> {
    let mut out = Map::new();
    for b in doc.alle_bloecke() {
        if let crate::schema::Block::Diagramm(d) = b {
            out.insert(render::diagramm_hash(&d.mermaid), json!(d.mermaid));
        }
    }
    out
}

async fn diagramme_offen(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let ordner = p.ordner().join("diagramme");
    let doc = p.inhalt()?;
    let offen: Vec<Value> = diagramme(&doc)
        .into_iter()
        .filter(|(h, _)| {
            !ordner.join(format!("{h}-hell.svg")).exists()
                && !ordner.join(format!("{h}.fehler")).exists()
        })
        .map(|(h, q)| json!({"hash": h, "quelle": q}))
        .collect();
    Ok(Json(json!(offen)))
}

#[derive(Debug, Default, Deserialize)]
struct DiagrammSvg {
    #[serde(default)]
    hell: Option<String>,
    #[serde(default)]
    dunkel: Option<String>,
    #[serde(default)]
    fehler: Option<String>,
}

fn svg_bereinigen(svg: &str) -> Result<String> {
    let svg = svg.trim();
    if !svg.starts_with("<svg") || !svg.ends_with("</svg>") || svg.len() > 2_000_000 {
        return Err(AppError::bad_request("kein gültiges SVG"));
    }
    let re = regex::Regex::new(
        r#"(?is)<script\b.*?</script\s*>|\son\w+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)|javascript:"#,
    )
    .unwrap();
    Ok(re.replace_all(svg, "").into_owned())
}

async fn diagramm_speichern(
    State(_z): State<Zustand>,
    AxumPath((slug, h)): AxumPath<(String, String)>,
    Json(daten): Json<DiagrammSvg>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let doc = p.inhalt()?;
    if !diagramme(&doc).contains_key(&h) {
        return Err(AppError::not_found(
            "Diagramm gibt es in diesem Projekt nicht",
        ));
    }
    let ordner = p.ordner().join("diagramme");
    std::fs::create_dir_all(&ordner)?;
    if let Some(fehler) = daten.fehler {
        let kurz: String = fehler.chars().take(2000).collect();
        std::fs::write(ordner.join(format!("{h}.fehler")), kurz)?;
        return Ok(Json(json!({"ok": true})));
    }
    let hell = daten
        .hell
        .ok_or_else(|| AppError::bad_request("hell fehlt"))?;
    std::fs::write(ordner.join(format!("{h}-hell.svg")), svg_bereinigen(&hell)?)?;
    if let Some(dunkel) = daten.dunkel {
        std::fs::write(
            ordner.join(format!("{h}-dunkel.svg")),
            svg_bereinigen(&dunkel)?,
        )?;
    }
    Ok(Json(json!({"ok": true})))
}

async fn neu_bauen(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if !p.inhalt_pfad().exists() {
        return Err(AppError::bad_request("Noch kein Inhalt"));
    }
    let mut pl = Pipeline::neu(&p);
    Ok(Json(pl.bauen(None)?))
}

// ---------------------------------------------------------------- Formelsammlung

fn formel_fehler(fehler: crate::formelsammlung::FormelFehler) -> AppError {
    use crate::formelsammlung::FormelFehler;
    match fehler {
        FormelFehler::UnbekannteFormel(id) => AppError::bad_request(format!(
            "Unbekannte Formel: {id}. Es gibt keinen Formel-Block mit dieser Kennung."
        )),
        FormelFehler::KeineFormelGewaehlt => {
            AppError::bad_request("Keine Formel gewählt. Wähle mindestens eine Formel aus.")
        }
        FormelFehler::ErstellungLaeuft => {
            AppError::conflict("Die Formelsammlung wird für dieses Projekt gerade erstellt.")
        }
        FormelFehler::PdfFehler(text) => {
            AppError::internal(format!("PDF konnte nicht erstellt werden: {text}"))
        }
        anderer => AppError::internal(anderer.to_string()),
    }
}

async fn formeln_liste(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if !p.hat_inhalt() {
        return Ok(Json(json!({"themen": [], "auswahl": [], "pdf": null})));
    }
    let doc = p.inhalt()?;
    let alle = crate::formelsammlung::formeln(&doc);
    let vorhanden: HashSet<String> = alle.iter().map(|f| f.id.clone()).collect();
    let mut themen: Vec<(String, Value)> = Vec::new();
    for f in &alle {
        let pos = themen.iter().position(|(k, _)| k == &f.thema_id);
        let i = match pos {
            Some(i) => i,
            None => {
                themen.push((
                    f.thema_id.clone(),
                    json!({"id": f.thema_id, "titel": f.thema, "formeln": []}),
                ));
                themen.len() - 1
            }
        };
        let eintrag = json!({
            "id": f.id, "titel": f.titel, "tex": f.tex, "variablen": f.variablen,
            "hat_erklaerung": !f.erklaerung_md.as_deref().unwrap_or("").trim().is_empty(),
            "erklaerung_md": f.erklaerung_md, "spick": f.spick, "pruefung": f.pruefung,
        });
        if let Some(liste) = themen[i].1.get_mut("formeln").and_then(Value::as_array_mut) {
            liste.push(eintrag);
        }
    }
    let a = crate::formelsammlung::auswahl_laden(&p).map_err(formel_fehler)?;
    let auswahl: Vec<Value> = a
        .eintraege
        .iter()
        .filter(|e| vorhanden.contains(&e.block_id))
        .map(|e| serde_json::to_value(e).unwrap_or_default())
        .collect();
    let themen: Vec<Value> = themen.into_iter().map(|(_, v)| v).collect();
    Ok(Json(json!({"themen": themen, "auswahl": auswahl,
                  "pdf": crate::formelsammlung::pdf_info(&p).map_err(formel_fehler)?})))
}

async fn formelauswahl_speichern(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    Json(daten): Json<Value>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if !p.hat_inhalt() {
        return Err(AppError::bad_request("Noch kein Inhalt"));
    }
    let eintraege: Vec<crate::formelsammlung::AuswahlEintrag> = match daten.get("eintraege") {
        Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
        _ => Vec::new(),
    };
    let a = crate::formelsammlung::auswahl_speichern(&p, &eintraege).map_err(formel_fehler)?;
    Ok(Json(json!({"ok": true, "gespeichert": a.eintraege.len()})))
}

async fn formelsammlung_erstellen(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    daten: Option<Json<Value>>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if !p.hat_inhalt() {
        return Err(AppError::bad_request("Noch kein Inhalt"));
    }
    let eintraege: Option<Vec<crate::formelsammlung::AuswahlEintrag>> = match daten {
        Some(Json(v)) => Some(match v.get("eintraege") {
            Some(x) if !x.is_null() => serde_json::from_value(x.clone())?,
            _ => Vec::new(),
        }),
        None => None,
    };
    let ergebnis = tokio::task::spawn_blocking(move || {
        crate::formelsammlung::erzeugen(&p, eintraege.as_deref())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .map_err(formel_fehler)?;
    Ok(Json(ergebnis))
}

async fn formelsammlung_pdf(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Response> {
    let p = projekt(&slug)?;
    let pfad = crate::formelsammlung::pdf_pfad(&p);
    if !pfad.exists() {
        return Err(AppError::not_found(
            "Die Formelsammlung wurde noch nicht erstellt",
        ));
    }
    anhang_antwort(
        &pfad,
        &format!("formelsammlung-{slug}.pdf"),
        "application/pdf",
    )
}

// ---------------------------------------------------------------- Gruppen

fn gruppe_antwort(g: &gruppen::Gruppe) -> Value {
    let anzahl = Projekt::alle()
        .iter()
        .filter(|p| {
            p.meta()
                .map(|m| m.gruppe.as_deref() == Some(g.id.as_str()))
                .unwrap_or(false)
        })
        .count();
    json!({"id": g.id, "name": g.name, "anzahl": anzahl})
}

async fn gruppen_liste(State(_z): State<Zustand>) -> Result<Json<Value>> {
    let mut liste = gruppen::laden();
    liste.sort_by_key(|g| (falten(&g.name), g.id.clone()));
    Ok(Json(json!(liste
        .iter()
        .map(gruppe_antwort)
        .collect::<Vec<_>>())))
}

#[derive(Debug, Deserialize)]
struct GruppeDaten {
    name: String,
}

async fn gruppe_neu(
    State(_z): State<Zustand>,
    Json(daten): Json<GruppeDaten>,
) -> Result<Json<Value>> {
    let g = gruppen::anlegen(&daten.name)?;
    Ok(Json(gruppe_antwort(&g)))
}

async fn gruppe_aendern(
    State(_z): State<Zustand>,
    AxumPath(id): AxumPath<String>,
    Json(daten): Json<GruppeDaten>,
) -> Result<Json<Value>> {
    let g = gruppen::umbenennen(&id, &daten.name)?;
    Ok(Json(gruppe_antwort(&g)))
}

async fn gruppe_loeschen(
    State(_z): State<Zustand>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>> {
    let verschoben = gruppen::loeschen(&id)?;
    Ok(Json(json!({"ok": true, "verschoben": verschoben})))
}

// ---------------------------------------------------------------- Projekte

async fn projekte(State(z): State<Zustand>) -> Result<Json<Value>> {
    let mut liste = Vec::new();
    for p in Projekt::alle() {
        liste.push(uebersicht(&p, &z.jobs)?);
    }
    Ok(Json(json!(liste)))
}

#[derive(Debug, Deserialize, Default)]
struct ListeQuery {
    modus: Option<String>,
    sortierung: Option<String>,
}

async fn projektliste_abfrage(
    State(z): State<Zustand>,
    Query(query): Query<ListeQuery>,
) -> Result<Json<Value>> {
    let mut uebersichten = Vec::new();
    for p in Projekt::alle() {
        uebersichten.push(uebersicht(&p, &z.jobs)?);
    }
    let modus = query.modus.unwrap_or_else(|| "gruppen".into());
    let sortierung = query.sortierung.unwrap_or_else(|| "gebaut".into());
    let abschnitte = projektliste::abschnitte(&uebersichten, &modus, &sortierung)
        .map_err(|_| AppError::bad_request("Ungültiger Modus oder ungültige Sortierung"))?;
    Ok(Json(json!({"abschnitte": abschnitte})))
}

async fn projekt_lesen(
    State(z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    Ok(Json(uebersicht(&p, &z.jobs)?))
}

async fn projekt_neu(State(z): State<Zustand>, Json(daten): Json<Value>) -> Result<Json<Value>> {
    let name = daten
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Name fehlt"));
    }
    let fach = daten.get("fach").and_then(Value::as_str).unwrap_or("mathe");
    if !faecher::FAECHER.contains_key(fach) {
        return Err(AppError::bad_request(format!("Unbekanntes Fach {fach:?}")));
    }
    let cfg = laden();
    let standard = cfg
        .get("modell")
        .and_then(|m| m.get("standard"))
        .and_then(|v| v.as_str())
        .unwrap_or("claude_code");
    let modell_text = daten
        .get("modell")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .unwrap_or(standard);
    let modell = Modell::aus_schluessel(modell_text)
        .ok_or_else(|| AppError::bad_request(format!("Unbekanntes Modell {modell_text:?}")))?;
    let einstellungen: Einstellungen = match daten.get("einstellungen") {
        Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
        _ => Einstellungen::default(),
    };
    let fach_wert = Fach::aus_schluessel(fach).expect("vorher geprüft");
    let p = Projekt::anlegen_mit(name, |m| {
        m.fach = fach_wert;
        m.modell = modell;
        m.einstellungen = einstellungen;
    })?;
    Ok(Json(uebersicht(&p, &z.jobs)?))
}

async fn projekt_aendern(
    State(z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    Json(daten): Json<Value>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut m = p.meta()?;
    if let Some(name) = daten.get("name").and_then(Value::as_str) {
        m.name = name.to_string();
    }
    if let Some(v) = daten.get("modell") {
        if !v.is_null() {
            let text = v
                .as_str()
                .ok_or_else(|| AppError::bad_request("modell muss ein Text sein"))?;
            m.modell = Modell::aus_schluessel(text)
                .ok_or_else(|| AppError::bad_request(format!("Unbekanntes Modell {text:?}")))?;
        }
    }
    if let Some(v) = daten.get("einstellungen") {
        if !v.is_null() {
            m.einstellungen = serde_json::from_value(v.clone())?;
        }
    }
    if let Some(v) = daten.get("gruppe") {
        if let Some(text) = v.as_str() {
            if text.is_empty() {
                m.gruppe = None;
            } else if gruppen::existiert(text) {
                m.gruppe = Some(text.to_string());
            } else {
                return Err(AppError::bad_request("Unbekannte Gruppe"));
            }
        }
    }
    p.meta_speichern(&m)?;
    Ok(Json(uebersicht(&p, &z.jobs)?))
}

async fn projekt_loeschen(
    State(z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if z.jobs.laufend(&slug).is_some() {
        return Err(AppError::conflict("Auftrag läuft noch"));
    }
    p.loeschen()?;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------- Fotos

async fn fotos_hoch(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    mut multipart: Multipart,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut dateien: Vec<(String, Vec<u8>)> = Vec::new();
    while let Some(feld) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(e.to_string()))?
    {
        if feld.name() == Some("dateien") {
            let name = feld.file_name().unwrap_or("foto.jpg").to_string();
            let daten = feld
                .bytes()
                .await
                .map_err(|e| AppError::bad_request(e.to_string()))?;
            dateien.push((name, daten.to_vec()));
        }
    }
    let p2 = p.clone();
    let neu = tokio::task::spawn_blocking(move || pipeline::fotos_hinzufuegen(&p2, &dateien))
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
        .map_err(AppError::bad_request)?;
    Ok(Json(json!({
        "neu": neu,
        "projekt": uebersicht(&p, &_z.jobs)?,
    })))
}

async fn fotos_sortieren(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    Json(daten): Json<Value>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut m = p.meta()?;
    let reihenfolge: Vec<String> = daten
        .get("reihenfolge")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(str::to_string)
                .collect()
        })
        .ok_or_else(|| AppError::bad_request("reihenfolge fehlt"))?;
    let nach_name: HashMap<String, crate::schema::FotoEintrag> = m
        .fotos
        .iter()
        .map(|f| (f.datei.clone(), f.clone()))
        .collect();
    let mut sortiert_ist = reihenfolge.clone();
    sortiert_ist.sort();
    let mut sortiert_soll: Vec<String> = nach_name.keys().cloned().collect();
    sortiert_soll.sort();
    if sortiert_ist != sortiert_soll {
        return Err(AppError::bad_request(
            "Reihenfolge muss alle Fotos genau einmal enthalten",
        ));
    }
    m.fotos = reihenfolge.iter().map(|d| nach_name[d].clone()).collect();
    p.meta_speichern(&m)?;
    Ok(Json(uebersicht(&p, &_z.jobs)?))
}

async fn foto_loeschen(
    State(_z): State<Zustand>,
    AxumPath((slug, datei)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut m = p.meta()?;
    let Some(f) = m.fotos.iter().find(|f| f.datei == datei).cloned() else {
        return Err(AppError::not_found("Foto nicht gefunden"));
    };
    if f.status == FotoStatus::Verarbeitet {
        return Err(AppError::bad_request(
            "Verarbeitete Fotos können nicht mehr gelöscht werden",
        ));
    }
    m.fotos.retain(|x| x.datei != datei);
    p.meta_speichern(&m)?;
    let _ = std::fs::remove_file(p.fotos().join(&datei));
    let _ = std::fs::remove_file(p.transkript_pfad(&datei));
    if f.art == FotoArt::Dokument {
        let _ = std::fs::remove_file(p.fotos().join("original").join(&datei));
        let stamm = Path::new(&datei)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Ok(eintraege) = std::fs::read_dir(p.fotos()) {
            for e in eintraege.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with(&format!("{stamm}-b")) && name.ends_with(".jpg") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    Ok(Json(uebersicht(&p, &_z.jobs)?))
}

async fn foto(
    State(_z): State<Zustand>,
    AxumPath((slug, datei)): AxumPath<(String, String)>,
) -> Result<Response> {
    let p = projekt(&slug)?;
    let basis = p.fotos();
    let basis_kanonisch = basis.canonicalize().unwrap_or(basis.clone());
    let pfad = basis.join(&datei);
    let kanonisch = pfad.canonicalize().unwrap_or(pfad);
    if kanonisch.parent() != Some(basis_kanonisch.as_path()) || !kanonisch.exists() {
        return Err(AppError::not_found("Foto nicht gefunden"));
    }
    datei_antwort(&kanonisch, None)
}

// ---------------------------------------------------------------- Transkripte

async fn transkript(
    State(_z): State<Zustand>,
    AxumPath((slug, datei)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let m = p.meta()?;
    let Some(f) = m.fotos.iter().find(|f| f.datei == datei) else {
        return Err(AppError::not_found("Foto nicht gefunden"));
    };
    let md = p.transkript(&datei);
    let mut bilder: Vec<String> = Vec::new();
    if f.art == FotoArt::Dokument {
        let stamm = Path::new(&datei)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Ok(eintraege) = std::fs::read_dir(p.fotos()) {
            bilder = eintraege
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(&format!("{stamm}-b")) && n.ends_with(".jpg"))
                .collect();
            bilder.sort();
        }
    }
    Ok(Json(json!({
        "md": md,
        "status": f.status,
        "art": f.art,
        "original": f.original,
        "ausgeschlossen": f.ausgeschlossen,
        "hinweise": f.hinweise,
        "ueberschriften": crate::einlesen::ueberschriften(&md),
        "bilder": bilder,
    })))
}

async fn dokument_neu_einlesen(
    State(_z): State<Zustand>,
    AxumPath((slug, datei)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut m = p.meta()?;
    let Some(f) = m
        .fotos
        .iter_mut()
        .find(|f| f.datei == datei && f.art == FotoArt::Dokument)
    else {
        return Err(AppError::not_found("Dokument nicht gefunden"));
    };
    if f.status == FotoStatus::Verarbeitet {
        return Err(AppError::bad_request("Schon verarbeitet"));
    }
    let original = p.fotos().join("original").join(&datei);
    let daten = std::fs::read(&original).map_err(|e| AppError::bad_request(e.to_string()))?;
    let original_name = f.original.clone();
    let e = crate::einlesen::einlesen(&original_name, &daten)
        .map_err(|e| AppError::bad_request(e.0))?;
    let stamm = Path::new(&datei)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let Ok(eintraege) = std::fs::read_dir(p.fotos()) {
        for eintrag in eintraege.flatten() {
            let name = eintrag.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{stamm}-b")) && name.ends_with(".jpg") {
                let _ = std::fs::remove_file(eintrag.path());
            }
        }
    }
    let nr: u32 = stamm.parse().unwrap_or(0);
    let md = pipeline::dokument_transkript(nr, &e, &p.fotos()).map_err(AppError::bad_request)?;
    p.transkript_speichern(&datei, &md)?;
    f.status = FotoStatus::Transkribiert;
    f.ausgeschlossen = Vec::new();
    f.hinweise = e.hinweise;
    p.meta_speichern(&m)?;
    Ok(Json(json!({"ok": true})))
}

async fn transkript_speichern(
    State(_z): State<Zustand>,
    AxumPath((slug, datei)): AxumPath<(String, String)>,
    Json(daten): Json<Value>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let mut m = p.meta()?;
    let Some(f) = m.fotos.iter_mut().find(|f| f.datei == datei) else {
        return Err(AppError::not_found("Foto nicht gefunden"));
    };
    if f.status == FotoStatus::Verarbeitet {
        return Err(AppError::bad_request(
            "Foto ist schon verarbeitet; Änderungen wirken nicht mehr",
        ));
    }
    let md = daten
        .get("md")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("md fehlt"))?;
    let kontrolliert = daten
        .get("kontrolliert")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    p.transkript_speichern(&datei, md)?;
    f.status = if kontrolliert {
        FotoStatus::Kontrolliert
    } else {
        FotoStatus::Transkribiert
    };
    if let Some(aus) = daten.get("ausgeschlossen") {
        if !aus.is_null() {
            f.ausgeschlossen = serde_json::from_value(aus.clone())?;
        }
    }
    let status = f.status;
    p.meta_speichern(&m)?;
    Ok(Json(json!({"ok": true, "status": status})))
}

// ---------------------------------------------------------------- Aufträge

async fn job_starten(
    State(z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    Json(auftrag): Json<Value>,
) -> Result<Json<Value>> {
    let _p = projekt(&slug)?;
    let art = auftrag
        .get("art")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("art fehlt"))?
        .to_string();
    let dateien: Option<Vec<String>> = auftrag.get("dateien").and_then(|v| v.as_array()).map(|a| {
        a.iter()
            .filter_map(|v| v.as_str())
            .map(str::to_string)
            .collect()
    });
    let id = auftrag
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let hinweis = auftrag
        .get("hinweis")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if art == "block_neu" && id.is_none() {
        return Err(AppError::bad_request("id fehlt"));
    }
    if art == "ergaenzen" && hinweis.trim().is_empty() {
        return Err(AppError::bad_request("Bitte beschreiben, was fehlt"));
    }
    if ![
        "transkribieren",
        "generieren",
        "block_neu",
        "pruefen_bauen",
        "ergaenzen",
    ]
    .contains(&art.as_str())
    {
        return Err(AppError::bad_request(format!(
            "unbekannte Auftragsart {art}"
        )));
    }
    let slug2 = slug.clone();
    let art2 = art.clone();
    let aufgabe = move |job: Arc<Job>| -> std::result::Result<Value, PipelineFehler> {
        let p = Projekt::laden(&slug2).map_err(PipelineFehler::Projekt)?;
        let log_job = job.clone();
        let abbruch_job = job.clone();
        let mut pl = Pipeline::neu(&p)
            .mit_log(Arc::new(move |e| log_job.emit(e)))
            .mit_abbruch(Arc::new(move || abbruch_job.ist_abgebrochen()));
        match art2.as_str() {
            "transkribieren" => {
                Ok(json!({"dateien": pl.transkribieren(false, dateien.as_deref())?}))
            }
            "generieren" => pl.generieren(),
            "block_neu" => pl.element_neu(id.as_deref().unwrap_or(""), &hinweis),
            "pruefen_bauen" => pl.pruefen_bauen(None),
            _ => pl.ergaenzen(&hinweis),
        }
    };
    let job = z.jobs.starten(&slug, &art, Box::new(aufgabe))?;
    Ok(Json(json!({"job_id": job.id})))
}

async fn job_abbrechen(
    State(z): State<Zustand>,
    headers: HeaderMap,
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<Value>> {
    schreibschutz(&headers, z.port)?;
    if !z.jobs.abbrechen(&job_id) {
        return Err(AppError::not_found(
            "Auftrag nicht gefunden oder schon beendet",
        ));
    }
    Ok(Json(json!({"ok": true, "abgebrochen": true})))
}

async fn job_events(
    State(z): State<Zustand>,
    AxumPath(job_id): AxumPath<String>,
) -> Result<Sse<impl Stream<Item = std::result::Result<Event, Infallible>>>> {
    let job = z
        .jobs
        .jobs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&job_id)
        .cloned()
        .ok_or_else(|| AppError::not_found("Auftrag nicht gefunden"))?;
    let (tx, rx) = tokio::sync::mpsc::channel::<std::result::Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let mut i = 0usize;
        loop {
            let benachrichtigung = job.notify.notified();
            let (neu, fertig) = {
                let events = job.events.lock().unwrap_or_else(|e| e.into_inner());
                (events[i..].to_vec(), job.fertig.load(Ordering::Acquire))
            };
            if neu.is_empty() {
                if fertig {
                    break;
                }
                benachrichtigung.await;
                continue;
            }
            for e in neu {
                i += 1;
                if tx
                    .send(Ok(Event::default().data(e.to_string())))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if fertig && i >= job.events.lock().unwrap_or_else(|e| e.into_inner()).len() {
                break;
            }
        }
    });
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    ))
}

// ---------------------------------------------------------------- Inhalt

async fn inhalt(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    Ok(Json(serde_json::to_value(p.inhalt()?)?))
}

async fn inhalt_speichern(
    State(z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    body: Bytes,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if z.jobs.laufend(&slug).is_some() {
        return Err(AppError::conflict("Auftrag läuft noch"));
    }
    let roh: Value = serde_json::from_slice(&body).map_err(|e| {
        AppError::bad_request_json(json!({"fehler": [format!("Kein gültiges JSON: {e}")]}))
    })?;
    let mut neu: Dokument = serde_json::from_value(roh)
        .map_err(|e| AppError::bad_request_json(json!({"fehler": [e.to_string()]})))?;
    let ergebnis = tokio::task::spawn_blocking(move || -> Result<Value> {
        let alt: HashMap<String, crate::pruefer::ElementKopie> =
            pruefer::elemente(&p.inhalt()?).into_iter().collect();
        patch::ids_vergeben(&mut neu);
        let mut geaendert: HashSet<String> = HashSet::new();
        for (id, el) in pruefer::elemente(&neu) {
            let vorher = alt.get(&id).map(|x| x.signatur());
            if vorher.as_deref() != Some(el.signatur().as_str()) {
                geaendert.insert(id);
            }
        }
        for id in &geaendert {
            patch::set_gesperrt(&mut neu, id, true);
        }
        p.inhalt_speichern(&neu)?;
        let mut pl = Pipeline::neu(&p);
        let mut z = pl.pruefen_bauen(Some(geaendert.clone()))?;
        // Vom Nutzer geänderte Elemente bleiben gesperrt, auch wenn sie nicht „ok“ sind.
        let mut doc = p.inhalt()?;
        for id in &geaendert {
            patch::set_gesperrt(&mut doc, id, true);
        }
        p.inhalt_speichern(&doc)?;
        let mut ids: Vec<String> = geaendert.into_iter().collect();
        ids.sort();
        if let Some(obj) = z.as_object_mut() {
            obj.insert("geaendert".into(), json!(ids));
        }
        Ok(z)
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    Ok(Json(ergebnis))
}

async fn element(
    State(_z): State<Zustand>,
    AxumPath((slug, id)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    let doc = p.inhalt()?;
    let (art, wert) = patch::element_json(&doc, &id)
        .ok_or_else(|| AppError::not_found("Element nicht gefunden"))?;
    Ok(Json(json!({"art": art.as_str(), "element": wert})))
}

async fn element_loeschen(
    State(z): State<Zustand>,
    AxumPath((slug, id)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let p = projekt(&slug)?;
    if z.jobs.laufend(&slug).is_some() {
        return Err(AppError::conflict("Auftrag läuft noch"));
    }
    let mut doc = p.inhalt()?;
    patch::loeschen(&mut doc, &id).map_err(|_| AppError::not_found("Element nicht gefunden"))?;
    p.inhalt_speichern(&doc)?;
    let mut pl = Pipeline::neu(&p);
    pl.bauen(Some(&doc))?;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------- Seite / Export

async fn seite(State(_z): State<Zustand>, AxumPath(slug): AxumPath<String>) -> Result<Response> {
    let p = projekt(&slug)?;
    if !p.ausgabe().exists() {
        return Ok((
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            "<p style='font:16px system-ui;padding:20px'>Noch keine Seite gebaut.</p>",
        )
            .into_response());
    }
    let bytes = std::fs::read(p.ausgabe())?;
    let mut antwort = ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], bytes).into_response();
    antwort.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(antwort)
}

async fn download(State(_z): State<Zustand>, AxumPath(slug): AxumPath<String>) -> Result<Response> {
    let p = projekt(&slug)?;
    if !p.ausgabe().exists() {
        return Err(AppError::not_found("Noch keine Seite gebaut"));
    }
    anhang_antwort(&p.ausgabe(), &format!("{}.html", p.slug()), "text/html")
}

fn pages_aktiv() -> Result<()> {
    let cfg = laden();
    let aktiv = cfg
        .get("pages")
        .and_then(|p| p.get("aktiv"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !aktiv {
        return Err(AppError::not_found(
            "GitHub-Pages-Export ist in dieser Version nicht aktiv ([pages] aktiv = true)",
        ));
    }
    Ok(())
}

async fn pages_info(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Value>> {
    pages_aktiv()?;
    let p = projekt(&slug)?;
    let status = serde_json::to_value(p.meta()?.pages)?;
    match export::vorschau(&p) {
        Ok(mut vorschau) => {
            if let Some(obj) = vorschau.as_object_mut() {
                obj.insert("ok".into(), json!(true));
                obj.insert("status".into(), status);
            }
            Ok(Json(vorschau))
        }
        Err(e) => Ok(Json(
            json!({"ok": false, "fehler": e.to_string(), "status": status}),
        )),
    }
}

async fn pages_veroeffentlichen(
    State(_z): State<Zustand>,
    AxumPath(slug): AxumPath<String>,
    Json(auftrag): Json<Value>,
) -> Result<Json<Value>> {
    pages_aktiv()?;
    let p = projekt(&slug)?;
    let bestaetigt = auftrag
        .get("bestaetigt")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !bestaetigt {
        return Err(AppError::bad_request(
            "Veröffentlichen muss ausdrücklich bestätigt werden",
        ));
    }
    let url = export::veroeffentlichen(&p, None, None)
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(Json(json!({"url": url})))
}

// ---------------------------------------------------------------- Einstellungen

async fn faecher_liste(State(_z): State<Zustand>) -> Json<Value> {
    Json(json!(faecher::liste()))
}

async fn einstellungen(State(_z): State<Zustand>) -> Result<Json<Value>> {
    let cfg = laden();
    Ok(Json(
        json!({"config": cfg, "pfad": config::config_pfad().to_string_lossy()}),
    ))
}

fn aktive_module(cfg: &toml::Table) -> Vec<&'static str> {
    let f = cfg.get("funktionen").and_then(|v| v.as_table());
    let wert = |name: &str, standard: toml::Value| -> toml::Value {
        f.and_then(|f| f.get(name)).cloned().unwrap_or(standard)
    };
    let an = |v: &toml::Value| v.as_bool().unwrap_or(false);
    let mut module = Vec::new();
    if an(&wert("austausch", toml::Value::Boolean(true))) {
        module.push("austausch");
    }
    if an(&wert("ki_einrichtung", toml::Value::Boolean(true))) {
        module.push("ki_einrichtung");
    }
    if an(&wert("lernplan", toml::Value::Boolean(true))) {
        module.push("lernplan");
    }
    let pruefung = wert("pruefung", toml::Value::Boolean(false));
    if pruefung.as_bool() == Some(true) || pruefung.as_str() == Some("auto") {
        module.push("pruefung");
    }
    module
}

fn ki_status() -> Value {
    let cfg = laden();
    let modell = cfg.get("modell").and_then(|m| m.as_table());
    let standard = modell
        .and_then(|m| m.get("standard"))
        .and_then(|v| v.as_str())
        .unwrap_or("claude_code");
    let mut auswahl: Vec<String> = modell
        .and_then(|m| m.get("auswahl"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if auswahl.is_empty() {
        auswahl.push(standard.to_string());
    }
    let pages = cfg
        .get("pages")
        .and_then(|p| p.get("aktiv"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let funktionen = cfg
        .get("funktionen")
        .cloned()
        .unwrap_or(toml::Value::Table(toml::Table::new()));
    json!({
        "standard": standard,
        "auswahl": auswahl,
        "gemini_schluessel": modelle::gemini_schluessel().is_some(),
        "pages": pages,
        "funktionen": funktionen,
        "module": aktive_module(&cfg),
    })
}

async fn ki_status_route(State(_z): State<Zustand>) -> Json<Value> {
    Json(ki_status())
}

async fn ki_setzen(State(_z): State<Zustand>, Json(daten): Json<Value>) -> Result<Json<Value>> {
    let standard = daten
        .get("standard")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("standard fehlt"))?;
    let namen = ["claude_code", "gemini", "ollama"];
    if !namen.contains(&standard) {
        return Err(AppError::bad_request(format!(
            "unbekanntes Modell {standard:?}"
        )));
    }
    wert_setzen("modell", "standard", ConfigWert::Text(standard.to_string()))
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Json(ki_status()))
}

async fn modell_test(State(_z): State<Zustand>, AxumPath(name): AxumPath<String>) -> Json<Value> {
    let ergebnis = tokio::task::spawn_blocking(move || -> std::result::Result<Value, String> {
        let modell = modelle::waehlen(&name).map_err(|e| e.to_string())?;
        let antwort = modell
            .text("Antworte nur mit dem Wort OK.", &[])
            .map_err(|e| e.to_string())?;
        Ok(json!({"ok": true, "antwort": antwort.chars().take(200).collect::<String>()}))
    })
    .await;
    match ergebnis {
        Ok(Ok(wert)) => Json(wert),
        Ok(Err(fehler)) => Json(json!({"ok": false, "fehler": fehler})),
        Err(join) => Json(json!({"ok": false, "fehler": join.to_string()})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::util::ServiceExt;

    #[test]
    fn schreibschutz_header() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8765".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_err(), "X-Genut fehlt");
        h.insert("x-genut", "1".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_ok());
        h.insert(header::ORIGIN, "http://127.0.0.1:8765".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_ok());
        h.insert(header::ORIGIN, "http://boese.example".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_err());
        h.insert(header::ORIGIN, "http://127.0.0.1:8765".parse().unwrap());
        h.insert(header::HOST, "localhost:9999".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_err(), "falscher Port");
        h.insert(header::HOST, "localhost:8765".parse().unwrap());
        assert!(
            schreibschutz(&h, 8765).is_err(),
            "Origin passt nicht zum Host"
        );
        h.insert(header::ORIGIN, "http://localhost:8765".parse().unwrap());
        assert!(schreibschutz(&h, 8765).is_ok());
    }

    #[test]
    fn svg_saeubern() {
        assert!(svg_bereinigen("<svg></svg>").is_ok());
        assert!(svg_bereinigen("<div></div>").is_err());
        assert!(svg_bereinigen("<svg></div>").is_err());
        let bose =
            r#"<svg onload="alert(1)"><script>alert(2)</script><a href="javascript:x">x</a></svg>"#;
        let sauber = svg_bereinigen(bose).unwrap();
        assert!(!sauber.contains("onload"));
        assert!(!sauber.contains("<script"));
        assert!(!sauber.contains("javascript:"));
        assert!(sauber.starts_with("<svg") && sauber.ends_with("</svg>"));
    }

    #[test]
    fn inhaltstypen() {
        assert_eq!(inhaltstyp(Path::new("a.html")), "text/html; charset=utf-8");
        assert_eq!(
            inhaltstyp(Path::new("a.JS")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(inhaltstyp(Path::new("a.jpg")), "image/jpeg");
        assert_eq!(inhaltstyp(Path::new("ohne")), "application/octet-stream");
    }

    #[tokio::test]
    async fn weiterleitung_und_faecher_route() {
        let app = router(Zustand::neu(8765));
        let antwort = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(antwort.status(), axum::http::StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(antwort.headers()[header::LOCATION], "/ui/?v=3");

        let antwort = app
            .oneshot(
                Request::builder()
                    .uri("/api/faecher")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(antwort.status(), axum::http::StatusCode::OK);
        let bytes = axum::body::to_bytes(antwort.into_body(), usize::MAX)
            .await
            .unwrap();
        let liste: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(liste[0]["key"], "mathe");
        assert_eq!(liste[1]["key"], "physik");
    }

    #[tokio::test]
    async fn unbekannte_api_ist_404_und_falsches_projekt_404() {
        let app = router(Zustand::neu(8765));
        let antwort = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/gibt-es-nicht")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(antwort.status(), axum::http::StatusCode::NOT_FOUND);

        let antwort = app
            .oneshot(
                Request::builder()
                    .uri("/api/projekte/../etc")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(antwort.status(), axum::http::StatusCode::NOT_FOUND);
    }
}
