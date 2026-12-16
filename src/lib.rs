pub mod chemie;
pub mod config;
pub mod einheiten;
pub mod error;
pub mod faecher;
pub mod gruppen;
pub mod mathe;
pub mod patch;
pub mod projekt;
pub mod projektliste;
pub mod pruefer;
pub mod schema;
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
