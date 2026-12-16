pub mod chemie;
pub mod config;
pub mod einheiten;
pub mod einlesen;
pub mod error;
pub mod export;
pub mod faecher;
pub mod formelsammlung;
pub mod gruppen;
pub mod ki_schema;
pub mod mathe;
pub mod modelle;
pub mod patch;
pub mod pipeline;
pub mod projekt;
pub mod projektliste;
pub mod pruefer;
pub mod prozess;
pub mod render;
pub mod schema;
pub mod server;
pub mod sql;
pub mod subnetz;
pub mod text;
pub mod themen;

/// Gemeinsame Sperre für Tests, die `GENUT_PROJEKTE` ändern (Tests laufen parallel).
#[cfg(test)]
pub(crate) mod test_env {
    pub static PROJEKTE: std::sync::Mutex<()> = std::sync::Mutex::new(());
}

pub use error::{AppError, Result};
