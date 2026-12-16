//! Textnormalisierung für Sortierung und Namensvergleiche.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Sortier-/Vergleichsschlüssel: ohne Groß-/Kleinschreibung, Umlaute und Akzente nach
/// Grundbuchstabe, ß = ss. Entspricht `NFKD(casefold(text))` ohne kombinierende Zeichen.
pub fn falten(text: &str) -> String {
    text.to_lowercase()
        .replace('ß', "ss")
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umlaute_und_eszett() {
        assert_eq!(falten("Äpfel"), "apfel");
        assert_eq!(falten("Straße"), "strasse");
        assert_eq!(falten("Ökonomie"), "okonomie");
        assert_eq!(falten("Café"), "cafe");
        assert_eq!(falten("MATHE"), "mathe");
    }
}
