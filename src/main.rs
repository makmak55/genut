//! Kommandozeile.
//!
//! `genut serve`                     Web-UI auf 127.0.0.1:8765
//! `genut render <ordner> [ziel]`    inhalt.json in <ordner> prüfen und rendern (ohne KI)
//! `genut run <slug>`                ganze Pipeline für ein Projekt im Terminal (ohne Kontrolle)
//! `genut neu <name> <fotos…>`       Projekt anlegen und Fotos hinzufügen

use clap::{Parser, Subcommand};
use genut::config::laden;
use genut::projekt::Projekt;
use std::path::{Path, PathBuf};

#[derive(Debug, Parser)]
#[command(name = "genut", version, about = "Lokales Offline-Lernwerkzeug")]
struct Cli {
    #[command(subcommand)]
    befehl: Befehl,
}

#[derive(Debug, Subcommand)]
enum Befehl {
    /// Web-UI und API starten
    Serve {
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        port: Option<u16>,
    },
    /// inhalt.json in <ordner> prüfen und rendern (ohne KI)
    Render {
        ordner: PathBuf,
        ziel: Option<PathBuf>,
    },
    /// ganze Pipeline für ein Projekt im Terminal (ohne Kontrolle)
    Run { slug: String },
    /// Projekt anlegen und Fotos hinzufügen
    Neu { name: String, fotos: Vec<PathBuf> },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    match cli.befehl {
        Befehl::Serve { host, port } => serve(host, port).await,
        Befehl::Render { ordner, ziel } => render(&ordner, ziel.as_deref()),
        Befehl::Run { slug } => run(&slug),
        Befehl::Neu { name, fotos } => neu(&name, &fotos),
    }
}

async fn serve(host: Option<String>, port: Option<u16>) -> anyhow::Result<()> {
    let cfg = laden();
    let server = cfg.get("server").and_then(|s| s.as_table());
    let host = host.unwrap_or_else(|| {
        server
            .and_then(|s| s.get("host"))
            .and_then(|v| v.as_str())
            .unwrap_or("127.0.0.1")
            .to_string()
    });
    let port = port.unwrap_or_else(|| {
        server
            .and_then(|s| s.get("port"))
            .and_then(|v| v.as_integer())
            .unwrap_or(8765) as u16
    });
    if !["127.0.0.1", "localhost", "::1"].contains(&host.as_str()) {
        anyhow::bail!("server.host muss lokal sein (127.0.0.1)");
    }
    let adresse = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&adresse).await?;
    let port = listener.local_addr()?.port();
    let zustand = genut::server::Zustand::neu(port);
    println!("gen_Ut läuft auf http://{host}:{port}/");
    axum::serve(listener, genut::server::router(zustand)).await?;
    Ok(())
}

fn render(ordner: &Path, ziel: Option<&Path>) -> anyhow::Result<()> {
    use genut::pruefer::{elemente, pruefe};
    use genut::schema::Dokument;
    let text = std::fs::read_to_string(ordner.join("inhalt.json"))?;
    let mut doc: Dokument = serde_json::from_str(&text)?;
    let ids: std::collections::HashSet<String> =
        elemente(&doc).into_iter().map(|(id, _)| id).collect();
    let ergebnis = pruefe(&mut doc, &ids, Some(&ordner.join("fotos")), 0)?;
    let mut zaehl: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (id, p) in &ergebnis {
        *zaehl.entry(p.status.as_str()).or_insert(0) += 1;
        if matches!(
            p.status,
            genut::schema::PruefungStatus::Fehler | genut::schema::PruefungStatus::NichtPruefbar
        ) {
            let meldung: String = p.meldungen.join(" | ").chars().take(160).collect();
            println!("  {:15} {id}: {meldung}", p.status.as_str());
        }
    }
    println!("Prüfung: {zaehl:?}");
    let ziel = ziel
        .map(Path::to_path_buf)
        .unwrap_or_else(|| ordner.join("out").join("index.html"));
    let slug = ordner
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "seite".to_string());
    let info = genut::render::seite::rendern(
        &doc,
        Some(&ordner.join("fotos")),
        &slug,
        &ziel,
        Some(&ordner.join("diagramme")),
    )?;
    println!("{} → {}", info.log, ziel.display());
    Ok(())
}

fn run(slug: &str) -> anyhow::Result<()> {
    use genut::pipeline::Pipeline;
    let p = Projekt::laden(slug)?;
    let log: genut::pipeline::LogFn = std::sync::Arc::new(|e: serde_json::Value| {
        println!(
            "[{}] {}",
            e.get("typ").and_then(|v| v.as_str()).unwrap_or(""),
            e.get("text").and_then(|v| v.as_str()).unwrap_or("")
        );
    });
    let mut pl = Pipeline::neu(&p).mit_log(log);
    pl.transkribieren(false, None)?;
    for f in p.meta()?.fotos {
        if f.status == genut::schema::FotoStatus::Transkribiert {
            pl.foto_status(&f.datei, genut::schema::FotoStatus::Kontrolliert)?;
        }
    }
    pl.generieren()?;
    Ok(())
}

fn neu(name: &str, fotos: &[PathBuf]) -> anyhow::Result<()> {
    use genut::pipeline::fotos_hinzufuegen;
    let p = Projekt::anlegen(name)?;
    let dateien: Vec<(String, Vec<u8>)> = fotos
        .iter()
        .map(|f| {
            Ok((
                f.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "foto.jpg".to_string()),
                std::fs::read(f)?,
            ))
        })
        .collect::<std::io::Result<_>>()?;
    fotos_hinzufuegen(&p, &dateien).map_err(|e| anyhow::anyhow!(e))?;
    println!("{}", p.slug());
    Ok(())
}
