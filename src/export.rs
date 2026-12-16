//! Veröffentlichen auf GitHub Pages. Niemals `--force`.

use crate::config::laden;
use crate::projekt::{atomar_schreiben, Projekt};
use crate::prozess::ausfuehren;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ExportFehler(pub String);

pub type Ergebnis<T> = Result<T, ExportFehler>;

fn git(repo: &Path, args: &[&str]) -> Ergebnis<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args).current_dir(repo);
    let ausgabe = ausfuehren(&mut cmd, None, Duration::from_secs(120))
        .map_err(|e| ExportFehler(format!("git {}: {e}", args.join(" "))))?;
    if !ausgabe.status.success() {
        let text = if ausgabe.stderr.is_empty() {
            ausgabe.stdout_text()
        } else {
            ausgabe.stderr_text()
        };
        let text: String = text
            .trim()
            .chars()
            .rev()
            .take(600)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(ExportFehler(format!("git {}: {text}", args.join(" "))));
    }
    Ok(ausgabe.stdout_text())
}

pub fn pages_ziel() -> Ergebnis<(PathBuf, String)> {
    let cfg = laden();
    let pages = cfg.get("pages").and_then(|p| p.as_table());
    let repo_pfad = pages
        .and_then(|p| p.get("repo_pfad"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if repo_pfad.is_empty() {
        return Err(ExportFehler(
            "In config.toml ist [pages] repo_pfad nicht gesetzt (siehe README)".into(),
        ));
    }
    let repo = expanduser(repo_pfad);
    let mut basis = pages
        .and_then(|p| p.get("basis_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !basis.is_empty() && !basis.ends_with('/') {
        basis.push('/');
    }
    Ok((repo, basis))
}

fn expanduser(pfad: &str) -> PathBuf {
    if let Some(rest) = pfad.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(pfad)
}

pub fn vorschau(p: &Projekt) -> Ergebnis<Value> {
    let (repo, basis) = pages_ziel()?;
    Ok(serde_json::json!({
        "repo": repo.to_string_lossy(),
        "url": format!("{}{}/", basis, p.slug()),
        "dateien": [format!("{}/index.html", p.slug()), "seiten.json", "index.html"],
    }))
}

pub fn veroeffentlichen(p: &Projekt, repo: Option<&Path>, basis: Option<&str>) -> Ergebnis<String> {
    let (repo, basis) = match repo {
        Some(repo) => (repo.to_path_buf(), basis.unwrap_or("").to_string()),
        None => pages_ziel()?,
    };
    if !p.ausgabe().exists() {
        return Err(ExportFehler("Die Seite wurde noch nicht gebaut".into()));
    }
    if !repo.join(".git").exists() {
        return Err(ExportFehler(format!(
            "{} ist kein git-Repository",
            repo.display()
        )));
    }
    if !git(&repo, &["status", "--porcelain"])?.trim().is_empty() {
        return Err(ExportFehler(format!(
            "Arbeitsbaum in {} ist nicht sauber – bitte erst committen oder aufräumen",
            repo.display()
        )));
    }
    let hat_remote = !git(&repo, &["remote"])?.trim().is_empty();
    let hat_commit = std::process::Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(&repo)
        .output()
        .map(|a| a.status.success())
        .unwrap_or(false);
    if hat_remote && hat_commit {
        git(&repo, &["pull", "--ff-only"])?;
    }

    let ziel = repo.join(p.slug()).join("index.html");
    if let Some(eltern) = ziel.parent() {
        std::fs::create_dir_all(eltern).map_err(|e| ExportFehler(e.to_string()))?;
    }
    std::fs::copy(p.ausgabe(), &ziel).map_err(|e| ExportFehler(e.to_string()))?;

    let doc = p.inhalt().map_err(|e| ExportFehler(e.to_string()))?;
    let manifest_pfad = repo.join("seiten.json");
    let mut seiten: Vec<Value> = match std::fs::read_to_string(&manifest_pfad) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    seiten.retain(|s| s.get("slug").and_then(Value::as_str) != Some(p.slug()));
    let jetzt = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    seiten.push(serde_json::json!({
        "slug": p.slug(),
        "titel": doc.projekt.titel,
        "untertitel": doc.projekt.untertitel,
        "fach": doc.projekt.fach.as_str(),
        "aktualisiert": jetzt,
    }));
    seiten.sort_by(|a, b| {
        let schluessel = |v: &Value| {
            v.get("aktualisiert")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        schluessel(b).cmp(&schluessel(a))
    });
    atomar_schreiben(
        &manifest_pfad,
        &serde_json::to_string_pretty(&seiten).unwrap_or_default(),
    )
    .map_err(|e| ExportFehler(e.to_string()))?;
    atomar_schreiben(&repo.join("index.html"), &index_html(&seiten))
        .map_err(|e| ExportFehler(e.to_string()))?;

    git(
        &repo,
        &[
            "add",
            &format!("{}/index.html", p.slug()),
            "seiten.json",
            "index.html",
        ],
    )?;
    git(
        &repo,
        &[
            "commit",
            "-m",
            &format!("Lernseite {} aktualisiert", doc.projekt.titel),
        ],
    )?;
    if hat_remote {
        git(&repo, &["push"])?;
    }

    let url = format!("{}{}/", basis, p.slug());
    let mut m = p.meta().map_err(|e| ExportFehler(e.to_string()))?;
    m.pages.veroeffentlicht = true;
    m.pages.zuletzt = Some(jetzt);
    m.pages.url = Some(url.clone());
    p.meta_speichern(&m)
        .map_err(|e| ExportFehler(e.to_string()))?;
    Ok(url)
}

/// Übersichtsseite für das GitHub-Pages-Repo, im selben Design wie die Lernseiten.
pub fn index_html(seiten: &[Value]) -> String {
    let fach = |key: &str| match key {
        "mathe" => "Mathematik",
        "netzwerk" => "Netzwerktechnik",
        "englisch" => "Englisch",
        "deutsch" => "Deutsch",
        _ => "Lernseite",
    };
    let mut kacheln = Vec::new();
    for s in seiten {
        let slug = s.get("slug").and_then(Value::as_str).unwrap_or("");
        let titel = s.get("titel").and_then(Value::as_str).unwrap_or(slug);
        let fachname = fach(s.get("fach").and_then(Value::as_str).unwrap_or(""));
        let untertitel = s.get("untertitel").and_then(Value::as_str).unwrap_or("");
        let datum: String = s
            .get("aktualisiert")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(10)
            .collect();
        let mut zusatz = String::new();
        if !untertitel.is_empty() {
            zusatz.push_str(" · ");
            zusatz.push_str(&crate::render::esc(untertitel));
        }
        kacheln.push(format!(
            r#"<a class="tile" href="{}/"><span class="tile-b"><b>{}</b><span>{}{} · aktualisiert {}</span></span></a>"#,
            crate::render::esc_attr(slug),
            crate::render::esc(titel),
            fachname,
            zusatz,
            crate::render::esc(&datum)
        ));
    }
    let liste = if kacheln.is_empty() {
        r#"<p class="leer">Noch keine Seiten.</p>"#.to_string()
    } else {
        kacheln.join("\n")
    };
    format!(
        r#"<!doctype html>
<html lang="de"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Lernseiten</title><style>{}</style></head>
<body style="padding-bottom:40px"><main>
<div class="hero"><div class="eyebrow">Übersicht</div><h1>Lernseiten</h1>
<p class="lead">Aus Heftfotos gebaut – zum Lernen am Handy oder Laptop.</p></div>
<div class="tiles">{liste}</div>
</main></body></html>
"#,
        crate::render::SEITE_CSS
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leere_uebersicht() {
        let html = index_html(&[]);
        assert!(html.contains("Noch keine Seiten."));
        assert!(html.contains("<title>Lernseiten</title>"));
    }

    #[test]
    fn kacheln_werden_escaped() {
        let seiten = vec![serde_json::json!({
            "slug": "meine-seite", "titel": "Mathe <b>", "untertitel": "SA 1", "fach": "mathe",
            "aktualisiert": "2026-12-16T10:00:00"
        })];
        let html = index_html(&seiten);
        assert!(html.contains(r#"href="meine-seite/""#));
        assert!(html.contains("Mathe &lt;b&gt;"));
        assert!(html.contains("Mathematik · SA 1 · aktualisiert 2026-12-16"));
    }
}
