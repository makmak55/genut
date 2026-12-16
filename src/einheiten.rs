//! Einheiten-Prüfung (Physik): Ausdrücke wie `12*m/s * 3*s` gegen `36*m`.
//!
//! Ersatz für SymPy-Einheiten: Dimensionen in SI-Basiseinheiten plus Umrechnungsfaktor.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Dimensionen: Meter, Kilogramm, Sekunde, Ampere, Kelvin, Mol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Menge {
    pub dims: [f64; 6],
    pub faktor: f64,
}

impl Menge {
    fn neu(dims: [f64; 6], faktor: f64) -> Self {
        Self { dims, faktor }
    }

    fn zahl(n: f64) -> Self {
        Self::neu([0.0; 6], n)
    }

    fn mul(self, other: Self) -> Self {
        let mut dims = self.dims;
        for (d, o) in dims.iter_mut().zip(other.dims.iter()) {
            *d += o;
        }
        Self::neu(dims, self.faktor * other.faktor)
    }

    fn div(self, other: Self) -> Self {
        let mut dims = self.dims;
        for (d, o) in dims.iter_mut().zip(other.dims.iter()) {
            *d -= o;
        }
        Self::neu(dims, self.faktor / other.faktor)
    }

    fn powi(self, exponent: f64) -> Self {
        let mut dims = self.dims;
        for d in &mut dims {
            *d *= exponent;
        }
        Self::neu(dims, self.faktor.powf(exponent))
    }

    fn add(self, other: Self) -> Result<Self, String> {
        if self.dims != other.dims {
            return Err("Summanden haben verschiedene Einheiten".to_string());
        }
        Ok(Self::neu(self.dims, self.faktor + other.faktor))
    }

    fn si_text(self) -> String {
        let namen = ["m", "kg", "s", "A", "K", "mol"];
        let mut teile = Vec::new();
        for (name, hoch) in namen.iter().zip(self.dims.iter()) {
            if *hoch == 0.0 {
                continue;
            }
            if *hoch == 1.0 {
                teile.push(name.to_string());
            } else {
                teile.push(format!("{name}**{hoch}"));
            }
        }
        if teile.is_empty() {
            "1".to_string()
        } else {
            teile.join("*")
        }
    }
}

pub fn einheiten() -> &'static HashMap<&'static str, Menge> {
    static EINHEITEN: LazyLock<HashMap<&'static str, Menge>> = LazyLock::new(|| {
        let m = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let kg = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let s = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        let a = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let k = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mol = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let n = [1.0, 1.0, -2.0, 0.0, 0.0, 0.0];
        let j = [2.0, 1.0, -2.0, 0.0, 0.0, 0.0];
        let w = [2.0, 1.0, -3.0, 0.0, 0.0, 0.0];
        let pa = [-1.0, 1.0, -2.0, 0.0, 0.0, 0.0];
        let v = [2.0, 1.0, -3.0, -1.0, 0.0, 0.0];
        let ohm = [2.0, 1.0, -3.0, -2.0, 0.0, 0.0];
        let c = [0.0, 0.0, 1.0, 1.0, 0.0, 0.0];
        let hz = [0.0, 0.0, -1.0, 0.0, 0.0, 0.0];
        let m3 = [3.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut e = HashMap::new();
        e.insert("m", Menge::neu(m, 1.0));
        e.insert("cm", Menge::neu(m, 0.01));
        e.insert("mm", Menge::neu(m, 0.001));
        e.insert("km", Menge::neu(m, 1000.0));
        e.insert("s", Menge::neu(s, 1.0));
        e.insert("ms", Menge::neu(s, 0.001));
        e.insert("min", Menge::neu(s, 60.0));
        e.insert("h", Menge::neu(s, 3600.0));
        e.insert("kg", Menge::neu(kg, 1.0));
        e.insert("g", Menge::neu(kg, 0.001));
        e.insert("t", Menge::neu(kg, 1000.0));
        e.insert("N", Menge::neu(n, 1.0));
        e.insert("kN", Menge::neu(n, 1000.0));
        e.insert("J", Menge::neu(j, 1.0));
        e.insert("kJ", Menge::neu(j, 1000.0));
        e.insert("kWh", Menge::neu(j, 3.6e6));
        e.insert("W", Menge::neu(w, 1.0));
        e.insert("kW", Menge::neu(w, 1000.0));
        e.insert("Pa", Menge::neu(pa, 1.0));
        e.insert("hPa", Menge::neu(pa, 100.0));
        e.insert("bar", Menge::neu(pa, 100_000.0));
        e.insert("V", Menge::neu(v, 1.0));
        e.insert("A", Menge::neu(a, 1.0));
        e.insert("mA", Menge::neu(a, 0.001));
        e.insert("Ohm", Menge::neu(ohm, 1.0));
        e.insert("C", Menge::neu(c, 1.0));
        e.insert("Hz", Menge::neu(hz, 1.0));
        e.insert("K", Menge::neu(k, 1.0));
        e.insert("mol", Menge::neu(mol, 1.0));
        e.insert("L", Menge::neu(m3, 0.001));
        e.insert("mL", Menge::neu(m3, 1e-6));
        e.insert("eV", Menge::neu(j, 1.602176634e-19));
        e
    });
    &EINHEITEN
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Zahl(f64),
    Name(String),
    Plus,
    Minus,
    Mal,
    Durch,
    Hoch,
    KlammerAuf,
    KlammerZu,
}

fn tokenisieren(text: &str) -> Result<Vec<Token>, String> {
    let zeichen: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < zeichen.len() {
        let ch = zeichen[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            while i < zeichen.len() && (zeichen[i].is_ascii_digit() || zeichen[i] == '.') {
                i += 1;
            }
            let text: String = zeichen[start..i].iter().collect();
            let zahl: f64 = text
                .parse()
                .map_err(|_| format!("ungültige Zahl {text:?}"))?;
            tokens.push(Token::Zahl(zahl));
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < zeichen.len() && (zeichen[i].is_alphanumeric() || zeichen[i] == '_') {
                i += 1;
            }
            tokens.push(Token::Name(zeichen[start..i].iter().collect()));
        } else {
            let token = match ch {
                '+' => Token::Plus,
                '-' => Token::Minus,
                '*' => {
                    if zeichen.get(i + 1) == Some(&'*') {
                        i += 1;
                        Token::Hoch
                    } else {
                        Token::Mal
                    }
                }
                '/' => Token::Durch,
                '^' => Token::Hoch,
                '(' => Token::KlammerAuf,
                ')' => Token::KlammerZu,
                ',' => {
                    // Argumenttrenner kommt in Einheiten nicht vor
                    return Err(format!("unerwartetes Zeichen {ch:?}"));
                }
                _ => return Err(format!("unerwartetes Zeichen {ch:?}")),
            };
            tokens.push(token);
            i += 1;
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn neu(text: &str) -> Result<Self, String> {
        Ok(Self {
            tokens: tokenisieren(text)?,
            pos: 0,
        })
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn weiter(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn ausdruck(&mut self) -> Result<Menge, String> {
        let mut links = self.produkt()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Plus => {
                    self.weiter();
                    links = links.add(self.produkt()?)?;
                }
                Token::Minus => {
                    self.weiter();
                    let rechts = self.produkt()?;
                    links = links.add(rechts.powi(1.0).mul(Menge::zahl(-1.0)))?;
                }
                _ => break,
            }
        }
        Ok(links)
    }

    fn produkt(&mut self) -> Result<Menge, String> {
        let mut links = self.hoch()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Mal => {
                    self.weiter();
                    links = links.mul(self.hoch()?);
                }
                Token::Durch => {
                    self.weiter();
                    links = links.div(self.hoch()?);
                }
                _ => break,
            }
        }
        Ok(links)
    }

    fn hoch(&mut self) -> Result<Menge, String> {
        let basis = self.vorzeichen()?;
        if matches!(self.peek(), Some(Token::Hoch)) {
            self.weiter();
            let exponent = self.hoch()?;
            if exponent.dims.iter().any(|d| *d != 0.0) {
                return Err("Exponent darf keine Einheit haben".to_string());
            }
            return Ok(basis.powi(exponent.faktor));
        }
        Ok(basis)
    }

    fn vorzeichen(&mut self) -> Result<Menge, String> {
        match self.peek() {
            Some(Token::Minus) => {
                self.weiter();
                Ok(self.vorzeichen()?.mul(Menge::zahl(-1.0)))
            }
            Some(Token::Plus) => {
                self.weiter();
                self.vorzeichen()
            }
            _ => self.atom(),
        }
    }

    fn atom(&mut self) -> Result<Menge, String> {
        match self.weiter() {
            Some(Token::Zahl(z)) => Ok(Menge::zahl(z)),
            Some(Token::Name(name)) => einheiten()
                .get(name.as_str())
                .copied()
                .ok_or_else(|| format!("unbekannte Einheit {name:?}")),
            Some(Token::KlammerAuf) => {
                let innen = self.ausdruck()?;
                match self.weiter() {
                    Some(Token::KlammerZu) => Ok(innen),
                    _ => Err("Klammer nicht geschlossen".to_string()),
                }
            }
            Some(t) => Err(format!("unerwartetes Token {t:?}")),
            None => Err("Ausdruck endet zu früh".to_string()),
        }
    }
}

pub fn parsen(text: &str) -> Result<Menge, String> {
    let mut p = Parser::neu(text)?;
    let menge = p.ausdruck()?;
    if p.pos != p.tokens.len() {
        return Err(format!("unerwarteter Rest in {text:?}"));
    }
    Ok(menge)
}

/// Prüft `ausdruck` gegen `erwartet`. `None` = nicht auswertbar.
pub fn check_einheit(ausdruck: &str, erwartet: &str, toleranz: f64) -> (Option<bool>, String) {
    let a = match parsen(ausdruck) {
        Ok(a) => a,
        Err(e) => return (None, format!("nicht auswertbar: {e}")),
    };
    let b = match parsen(erwartet) {
        Ok(b) => b,
        Err(e) => return (None, format!("nicht auswertbar: {e}")),
    };
    let verh = a.div(b);
    if verh.dims.iter().any(|d| d.abs() > 1e-9) {
        return (
            Some(false),
            format!(
                "Einheit passt nicht: {ausdruck} ergibt {} (SI), angegeben {erwartet} = {} (SI)",
                a.si_text(),
                b.si_text()
            ),
        );
    }
    let r = verh.faktor;
    if (r - 1.0).abs() <= toleranz.max(1e-9) {
        (Some(true), String::new())
    } else {
        (
            Some(false),
            format!(
                "angegeben {erwartet}, berechnet {:.6} (in SI-Basiseinheiten) für {ausdruck} – Abweichung {:.2} %",
                a.faktor,
                (r - 1.0).abs() * 100.0
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn einfache_umrechnung() {
        assert_eq!(check_einheit("12*m/s * 3*s", "36*m", 0.001).0, Some(true));
        assert_eq!(
            check_einheit("90*km/h * 20*min", "30*km", 0.001).0,
            Some(true)
        );
        assert_eq!(check_einheit("2*km", "2000*m", 0.0001).0, Some(true));
        assert_eq!(check_einheit("1*bar", "100000*Pa", 0.0001).0, Some(true));
    }

    #[test]
    fn falsche_einheit() {
        let (ok, meldung) = check_einheit("10*m/s", "10*m", 0.001);
        assert_eq!(ok, Some(false));
        assert!(meldung.contains("Einheit passt nicht"));
        let (ok, meldung) = check_einheit("1*km", "1*m", 0.001);
        assert_eq!(ok, Some(false));
        assert!(meldung.contains("Abweichung"));
    }

    #[test]
    fn nicht_auswertbar() {
        assert_eq!(check_einheit("m+", "m", 0.001).0, None);
        assert_eq!(check_einheit("1*foo", "1*m", 0.001).0, None);
        assert_eq!(check_einheit("sin(m)", "m", 0.001).0, None);
    }

    #[test]
    fn potenzen_und_klammern() {
        assert_eq!(check_einheit("(2*m)^2", "4*m^2", 0.001).0, Some(true));
        assert_eq!(check_einheit("1*N", "1*kg*m/s^2", 0.001).0, Some(true));
        assert_eq!(check_einheit("1*J", "1*N*m", 0.001).0, Some(true));
        assert_eq!(check_einheit("1*W", "1*J/s", 0.001).0, Some(true));
    }
}
