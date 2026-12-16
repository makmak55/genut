//! Kleiner Ausdrucksrechner als Ersatz für SymPy.
//!
//! Unterstützt die Schulmathematik: Grundrechenarten, Potenzen, Funktionen, `diff`,
//! bestimmte Integrale (numerisch), Summen und Gleichungssystem-Lösungen zur Prüfung.
//! Kein `eval`: Namen werden nur als Variablen oder bekannte Funktionen erkannt.

use crate::schema::Graph;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Zahl(f64),
    Var(String),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Fun(String, Vec<Expr>),
    Tuple(Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

// ---------------------------------------------------------------- Einlesen

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Zahl(f64),
    Name(String),
    Op(char),
    Auf,
    Zu,
    Komma,
}

fn tokenisieren(text: &str) -> Result<Vec<Tok>, String> {
    if text.chars().count() > 500 {
        return Err("Ausdruck länger als 500 Zeichen".to_string());
    }
    let z: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < z.len() {
        let ch = z[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit()
            || (ch == '.' && z.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            while i < z.len() && z[i].is_ascii_digit() {
                i += 1;
            }
            if i < z.len() && z[i] == '.' {
                i += 1;
                while i < z.len() && z[i].is_ascii_digit() {
                    i += 1;
                }
            }
            // Exponent 1e-3, aber nicht das Symbol e
            if i < z.len() && (z[i] == 'e' || z[i] == 'E') {
                let mut j = i + 1;
                if j < z.len() && (z[j] == '+' || z[j] == '-') {
                    j += 1;
                }
                if j < z.len() && z[j].is_ascii_digit() {
                    i = j;
                    while i < z.len() && z[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text: String = z[start..i].iter().collect();
            tokens.push(Tok::Zahl(
                text.parse()
                    .map_err(|_| format!("ungültige Zahl {text:?}"))?,
            ));
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < z.len() && (z[i].is_alphanumeric() || z[i] == '_') {
                i += 1;
            }
            tokens.push(Tok::Name(z[start..i].iter().collect()));
        } else if ch == '*' && z.get(i + 1) == Some(&'*') {
            tokens.push(Tok::Op('^'));
            i += 2;
        } else if "+-*/^".contains(ch) {
            tokens.push(Tok::Op(ch));
            i += 1;
        } else if ch == '(' {
            tokens.push(Tok::Auf);
            i += 1;
        } else if ch == ')' {
            tokens.push(Tok::Zu);
            i += 1;
        } else if ch == ',' {
            tokens.push(Tok::Komma);
            i += 1;
        } else {
            return Err(format!("unzulässige Zeichen in {text:?}"));
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn neu(text: &str) -> Result<Self, String> {
        Ok(Self {
            tokens: tokenisieren(text)?,
            pos: 0,
        })
    }

    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn weiter(&mut self) -> Option<Tok> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn ausdruck(&mut self) -> Result<Expr, String> {
        let mut links = self.produkt()?;
        while let Some(t) = self.peek() {
            match t {
                Tok::Op('+') => {
                    self.weiter();
                    links = Expr::Bin(Op::Add, Box::new(links), Box::new(self.produkt()?));
                }
                Tok::Op('-') => {
                    self.weiter();
                    links = Expr::Bin(Op::Sub, Box::new(links), Box::new(self.produkt()?));
                }
                _ => break,
            }
        }
        Ok(links)
    }

    fn produkt(&mut self) -> Result<Expr, String> {
        let mut links = self.vorzeichen()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.weiter();
                    links = Expr::Bin(Op::Mul, Box::new(links), Box::new(self.vorzeichen()?));
                }
                Some(Tok::Op('/')) => {
                    self.weiter();
                    links = Expr::Bin(Op::Div, Box::new(links), Box::new(self.vorzeichen()?));
                }
                // Implizite Multiplikation: 2x, 3(x+1), x y
                Some(Tok::Zahl(_)) | Some(Tok::Name(_)) | Some(Tok::Auf) => {
                    links = Expr::Bin(Op::Mul, Box::new(links), Box::new(self.vorzeichen()?));
                }
                _ => break,
            }
        }
        Ok(links)
    }

    fn vorzeichen(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.weiter();
                Ok(Expr::Neg(Box::new(self.vorzeichen()?)))
            }
            Some(Tok::Op('+')) => {
                self.weiter();
                self.vorzeichen()
            }
            _ => self.hoch(),
        }
    }

    fn hoch(&mut self) -> Result<Expr, String> {
        let basis = self.atom()?;
        if matches!(self.peek(), Some(Tok::Op('^'))) {
            self.weiter();
            let exponent = self.vorzeichen()?;
            return Ok(Expr::Bin(Op::Pow, Box::new(basis), Box::new(exponent)));
        }
        Ok(basis)
    }

    fn atom(&mut self) -> Result<Expr, String> {
        match self.weiter() {
            Some(Tok::Zahl(z)) => Ok(Expr::Zahl(z)),
            Some(Tok::Name(name)) => {
                if matches!(self.peek(), Some(Tok::Auf)) {
                    self.weiter();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::Zu)) {
                        loop {
                            args.push(self.ausdruck()?);
                            match self.peek() {
                                Some(Tok::Komma) => {
                                    self.weiter();
                                }
                                _ => break,
                            }
                        }
                    }
                    match self.weiter() {
                        Some(Tok::Zu) => Ok(Expr::Fun(name, args)),
                        _ => Err("Klammer nicht geschlossen".to_string()),
                    }
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Some(Tok::Auf) => {
                let erstes = self.ausdruck()?;
                if matches!(self.peek(), Some(Tok::Komma)) {
                    let mut teile = vec![erstes];
                    while matches!(self.peek(), Some(Tok::Komma)) {
                        self.weiter();
                        teile.push(self.ausdruck()?);
                    }
                    match self.weiter() {
                        Some(Tok::Zu) => Ok(Expr::Tuple(teile)),
                        _ => Err("Klammer nicht geschlossen".to_string()),
                    }
                } else {
                    match self.weiter() {
                        Some(Tok::Zu) => Ok(erstes),
                        _ => Err("Klammer nicht geschlossen".to_string()),
                    }
                }
            }
            Some(t) => Err(format!("unerwartetes Token {t:?}")),
            None => Err("Ausdruck endet zu früh".to_string()),
        }
    }
}

pub fn parsen(text: &str) -> Result<Expr, String> {
    let mut p = Parser::neu(text)?;
    let expr = p.ausdruck()?;
    if p.pos != p.tokens.len() {
        return Err(format!("unerwarteter Rest in {text:?}"));
    }
    Ok(expr)
}

// ---------------------------------------------------------------- Auswerten

pub fn freie_variablen(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Var(name) => {
            if !matches!(name.as_str(), "pi" | "E" | "oo") {
                out.insert(name.clone());
            }
        }
        Expr::Zahl(_) => {}
        Expr::Neg(e) => freie_variablen(e, out),
        Expr::Bin(_, a, b) => {
            freie_variablen(a, out);
            freie_variablen(b, out);
        }
        Expr::Fun(_, args) | Expr::Tuple(args) => {
            for a in args {
                freie_variablen(a, out);
            }
        }
    }
}

fn variable(werte: &HashMap<String, f64>, name: &str) -> Option<f64> {
    if let Some(v) = werte.get(name) {
        return Some(*v);
    }
    match name {
        "pi" => Some(std::f64::consts::PI),
        "E" => Some(std::f64::consts::E),
        "oo" => Some(f64::INFINITY),
        _ => None,
    }
}

pub fn auswerten(expr: &Expr, werte: &HashMap<String, f64>) -> Result<f64, String> {
    match expr {
        Expr::Zahl(z) => Ok(*z),
        Expr::Var(name) => {
            variable(werte, name).ok_or_else(|| format!("unbekannter Name {name:?}"))
        }
        Expr::Neg(e) => Ok(-auswerten(e, werte)?),
        Expr::Bin(op, a, b) => {
            let a = auswerten(a, werte)?;
            let b = auswerten(b, werte)?;
            Ok(match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => a / b,
                Op::Pow => a.powf(b),
            })
        }
        Expr::Tuple(_) => Err("Tupel ist kein Wert".to_string()),
        Expr::Fun(name, args) => funktion(name, args, werte),
    }
}

fn funktion(name: &str, args: &[Expr], werte: &HashMap<String, f64>) -> Result<f64, String> {
    let zahl = |i: usize| -> Result<f64, String> {
        args.get(i)
            .ok_or_else(|| format!("{name} braucht mehr Argumente"))
            .and_then(|a| auswerten(a, werte))
    };
    match name {
        "sin" => Ok(zahl(0)?.sin()),
        "cos" => Ok(zahl(0)?.cos()),
        "tan" => Ok(zahl(0)?.tan()),
        "asin" => Ok(zahl(0)?.asin()),
        "acos" => Ok(zahl(0)?.acos()),
        "atan" => Ok(zahl(0)?.atan()),
        "sinh" => Ok(zahl(0)?.sinh()),
        "cosh" => Ok(zahl(0)?.cosh()),
        "tanh" => Ok(zahl(0)?.tanh()),
        "exp" => Ok(zahl(0)?.exp()),
        "ln" => Ok(zahl(0)?.ln()),
        "log" => {
            if args.len() > 1 {
                Ok(zahl(0)?.log(zahl(1)?))
            } else {
                Ok(zahl(0)?.ln())
            }
        }
        "sqrt" => Ok(zahl(0)?.sqrt()),
        "Abs" => Ok(zahl(0)?.abs()),
        "floor" => Ok(zahl(0)?.floor()),
        "ceiling" => Ok(zahl(0)?.ceil()),
        "Min" => args.iter().try_fold(f64::INFINITY, |m, a| {
            Ok::<_, String>(m.min(auswerten(a, werte)?))
        }),
        "Max" => args.iter().try_fold(f64::NEG_INFINITY, |m, a| {
            Ok::<_, String>(m.max(auswerten(a, werte)?))
        }),
        "factorial" => {
            let n = zahl(0)?;
            if n < 0.0 || n.fract() != 0.0 || n > 170.0 {
                return Err("factorial braucht eine ganze Zahl 0…170".to_string());
            }
            Ok((1..=(n as u64)).fold(1.0, |a, b| a * b as f64))
        }
        "binomial" => {
            let n = zahl(0)?;
            let k = zahl(1)?;
            if n < 0.0 || k < 0.0 || n.fract() != 0.0 || k.fract() != 0.0 || k > n {
                return Err("binomial braucht 0 ≤ k ≤ n".to_string());
            }
            let mut r = 1.0;
            let mut k = k;
            let mut n = n;
            while k > 0.0 {
                r = r * n / k;
                n -= 1.0;
                k -= 1.0;
            }
            Ok(r)
        }
        "Rational" => Ok(zahl(0)? / zahl(1)?),
        // Für die Lösungsprüfung: Eq(links, rechts) = links − rechts
        "Eq" => Ok(zahl(0)? - zahl(1)?),
        "diff" => {
            let variable = match args.get(1) {
                Some(Expr::Var(v)) => v.clone(),
                _ => return Err("diff braucht eine Variable".to_string()),
            };
            let mut e = args[0].clone();
            let n = if args.len() > 2 { zahl(2)? as usize } else { 1 };
            for _ in 0..n {
                e = ableiten(&e, &variable)?;
            }
            auswerten(&e, werte)
        }
        "integrate" => {
            let (var, von, bis) =
                match args.get(1) {
                    Some(Expr::Tuple(t)) if t.len() == 3 => (
                        match &t[0] {
                            Expr::Var(v) => v.clone(),
                            _ => {
                                return Err(
                                    "integrate: erste Angabe muss eine Variable sein".to_string()
                                )
                            }
                        },
                        auswerten(&t[1], werte)?,
                        auswerten(&t[2], werte)?,
                    ),
                    _ => return Err(
                        "integrate: nur bestimmte Integrale integrate(f, (x, a, b)) werden geprüft"
                            .to_string(),
                    ),
                };
            let ausdruck = args[0].clone();
            let basis = werte.clone();
            simpson(
                |x| {
                    let mut basis = basis.clone();
                    basis.insert(var.clone(), x);
                    auswerten(&ausdruck, &basis)
                },
                von,
                bis,
            )
        }
        "Sum" => {
            let (var, von, bis) = match args.get(1) {
                Some(Expr::Tuple(t)) if t.len() == 3 => (
                    match &t[0] {
                        Expr::Var(v) => v.clone(),
                        _ => return Err("Sum: erste Angabe muss eine Variable sein".to_string()),
                    },
                    auswerten(&t[1], werte)? as i64,
                    auswerten(&t[2], werte)? as i64,
                ),
                _ => return Err("Sum braucht Sum(ausdruck, (i, a, b))".to_string()),
            };
            let mut basis = werte.clone();
            let mut summe = 0.0;
            for i in von..=bis {
                basis.insert(var.clone(), i as f64);
                summe += auswerten(&args[0], &basis)?;
            }
            Ok(summe)
        }
        "limit" => {
            // Nur einfach: Wert an der Stelle einsetzen
            let punkt = args
                .get(1)
                .and_then(|a| match a {
                    Expr::Tuple(t) if t.len() == 2 => Some(t[1].clone()),
                    _ => None,
                })
                .ok_or_else(|| "limit braucht limit(f, (x, a))".to_string())?;
            let mut basis = werte.clone();
            if let Some(Expr::Tuple(t)) = args.get(1) {
                if let Expr::Var(v) = &t[0] {
                    basis.insert(v.clone(), auswerten(&punkt, werte)?);
                }
            }
            auswerten(&args[0], &basis)
        }
        "solve" => Err(
            "solve wird nicht ausgewertet – erwartete Lösungen werden einzeln geprüft".to_string(),
        ),
        _ => Err(format!("unbekannte Funktion {name:?}")),
    }
}

fn simpson<F: Fn(f64) -> Result<f64, String>>(f: F, a: f64, b: f64) -> Result<f64, String> {
    if !a.is_finite() || !b.is_finite() {
        return Err("Integrationsgrenzen müssen Zahlen sein".to_string());
    }
    if a == b {
        return Ok(0.0);
    }
    let (a, b, vorzeichen) = if a < b { (a, b, 1.0) } else { (b, a, -1.0) };
    fn teil<F: Fn(f64) -> Result<f64, String>>(
        f: &F,
        a: f64,
        b: f64,
        fa: f64,
        fb: f64,
        fm: f64,
        ganz: f64,
        tiefe: usize,
    ) -> Result<f64, String> {
        let m = (a + b) / 2.0;
        let lm = (a + m) / 2.0;
        let rm = (m + b) / 2.0;
        let flm = f(lm)?;
        let frm = f(rm)?;
        let links = (m - a) / 6.0 * (fa + 4.0 * flm + fm);
        let rechts = (b - m) / 6.0 * (fm + 4.0 * frm + fb);
        if tiefe == 0 || ((links + rechts) - ganz).abs() < 1e-10 {
            return Ok(links + rechts + (links + rechts - ganz) / 15.0);
        }
        Ok(teil(f, a, m, fa, fm, flm, links, tiefe - 1)?
            + teil(f, m, b, fm, fb, frm, rechts, tiefe - 1)?)
    }
    let fa = f(a)?;
    let fb = f(b)?;
    let fm = f((a + b) / 2.0)?;
    let ganz = (b - a) / 6.0 * (fa + 4.0 * fm + fb);
    Ok(vorzeichen * teil(&f, a, b, fa, fb, fm, ganz, 40)?)
}

/// Symbolische Ableitung.
pub fn ableiten(expr: &Expr, x: &str) -> Result<Expr, String> {
    Ok(match expr {
        Expr::Zahl(_) => Expr::Zahl(0.0),
        Expr::Var(v) => Expr::Zahl(if v == x { 1.0 } else { 0.0 }),
        Expr::Neg(e) => Expr::Neg(Box::new(ableiten(e, x)?)),
        Expr::Bin(op, a, b) => match op {
            Op::Add => Expr::Bin(
                Op::Add,
                Box::new(ableiten(a, x)?),
                Box::new(ableiten(b, x)?),
            ),
            Op::Sub => Expr::Bin(
                Op::Sub,
                Box::new(ableiten(a, x)?),
                Box::new(ableiten(b, x)?),
            ),
            Op::Mul => Expr::Bin(
                Op::Add,
                Box::new(Expr::Bin(Op::Mul, Box::new(ableiten(a, x)?), b.clone())),
                Box::new(Expr::Bin(Op::Mul, a.clone(), Box::new(ableiten(b, x)?))),
            ),
            Op::Div => Expr::Bin(
                Op::Div,
                Box::new(Expr::Bin(
                    Op::Sub,
                    Box::new(Expr::Bin(Op::Mul, Box::new(ableiten(a, x)?), b.clone())),
                    Box::new(Expr::Bin(Op::Mul, a.clone(), Box::new(ableiten(b, x)?))),
                )),
                Box::new(Expr::Bin(Op::Pow, b.clone(), Box::new(Expr::Zahl(2.0)))),
            ),
            Op::Pow => {
                let da = ableiten(a, x)?;
                let db = ableiten(b, x)?;
                // a^b * (b' * ln(a) + b * a'/a)
                Expr::Bin(
                    Op::Mul,
                    Box::new(Expr::Bin(Op::Pow, a.clone(), b.clone())),
                    Box::new(Expr::Bin(
                        Op::Add,
                        Box::new(Expr::Bin(
                            Op::Mul,
                            Box::new(db),
                            Box::new(Expr::Fun("ln".into(), vec![*a.clone()])),
                        )),
                        Box::new(Expr::Bin(
                            Op::Mul,
                            b.clone(),
                            Box::new(Expr::Bin(Op::Div, Box::new(da), a.clone())),
                        )),
                    )),
                )
            }
        },
        Expr::Fun(name, args) => {
            let inner = args.first().ok_or("Funktion ohne Argument")?;
            let d = ableiten(inner, x)?;
            let aeusser = match name.as_str() {
                "sin" => Expr::Fun("cos".into(), vec![inner.clone()]),
                "cos" => Expr::Neg(Box::new(Expr::Fun("sin".into(), vec![inner.clone()]))),
                "exp" => Expr::Fun("exp".into(), vec![inner.clone()]),
                "ln" => Expr::Bin(Op::Div, Box::new(Expr::Zahl(1.0)), Box::new(inner.clone())),
                "sqrt" => Expr::Bin(
                    Op::Div,
                    Box::new(Expr::Zahl(1.0)),
                    Box::new(Expr::Bin(
                        Op::Mul,
                        Box::new(Expr::Zahl(2.0)),
                        Box::new(Expr::Fun("sqrt".into(), vec![inner.clone()])),
                    )),
                ),
                _ => return Err(format!("Ableitung von {name:?} nicht unterstützt")),
            };
            Expr::Bin(Op::Mul, Box::new(aeusser), Box::new(d))
        }
        Expr::Tuple(_) => return Err("Tupel ableiten geht nicht".to_string()),
    })
}

// ---------------------------------------------------------------- Vergleichen

fn num_gleich(a: f64, b: f64) -> bool {
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    (a - b).abs() <= 1e-9 * 1.0f64.max(a.abs()).max(b.abs())
}

/// Deterministischer Zufall wie `random.Random(42)`-Ersatz.
struct Lcg(u64);

impl Lcg {
    fn uniform(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = (self.0 >> 11) as f64 / (1u64 << 53) as f64;
        x * 6.0 - 3.0
    }
}

pub fn gleich(a: &Expr, b: &Expr) -> bool {
    let mut frei = BTreeSet::new();
    freie_variablen(a, &mut frei);
    freie_variablen(b, &mut frei);
    if frei.is_empty() {
        return match (auswerten(a, &HashMap::new()), auswerten(b, &HashMap::new())) {
            (Ok(x), Ok(y)) => num_gleich(x, y),
            _ => false,
        };
    }
    let mut rng = Lcg(42);
    let mut getroffen = 0;
    for _ in 0..20 {
        let mut belegung = HashMap::new();
        for name in &frei {
            belegung.insert(name.clone(), rng.uniform());
        }
        let (Ok(va), Ok(vb)) = (auswerten(a, &belegung), auswerten(b, &belegung)) else {
            continue;
        };
        if !va.is_finite() || !vb.is_finite() {
            continue;
        }
        if !num_gleich(va, vb) {
            return false;
        }
        getroffen += 1;
        if getroffen >= 5 {
            return true;
        }
    }
    false
}

fn kurz(expr: &Expr) -> String {
    let text = format!("{expr:?}");
    if text.chars().count() < 120 {
        text
    } else {
        let mut s: String = text.chars().take(117).collect();
        s.push('…');
        s
    }
}

pub fn check_gleich(ausdruck: &str, erwartet: &str) -> (bool, String) {
    let a = match parsen(ausdruck) {
        Ok(a) => a,
        Err(e) => return (false, format!("check nicht auswertbar: {e}")),
    };
    let b = match parsen(erwartet) {
        Ok(b) => b,
        Err(e) => return (false, format!("check nicht auswertbar: {e}")),
    };
    if gleich(&a, &b) {
        return (true, String::new());
    }
    let berechnet = auswerten(&a, &HashMap::new())
        .map(|v| format!("{v}"))
        .unwrap_or_else(|_| kurz(&a));
    (
        false,
        format!("angegeben {erwartet}, berechnet {berechnet} für {ausdruck}"),
    )
}

pub fn check_numerisch(ausdruck: &str, erwartet: f64, toleranz: f64) -> (bool, String) {
    let a = match parsen(ausdruck) {
        Ok(a) => a,
        Err(e) => return (false, format!("check nicht auswertbar: {e}")),
    };
    let wert = match auswerten(&a, &HashMap::new()) {
        Ok(w) if w.is_finite() => w,
        _ => {
            return (
                false,
                format!("{ausdruck} ergibt keine reelle Zahl ({})", kurz(&a)),
            )
        }
    };
    if (wert - erwartet).abs() <= toleranz {
        (true, String::new())
    } else {
        (
            false,
            format!(
                "angegeben {erwartet}, berechnet {wert:.6} für {ausdruck} (Toleranz {toleranz})"
            ),
        )
    }
}

fn variable_name_ok(name: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^[A-Za-z](_?\d+)?$").unwrap());
    RE.is_match(name)
}

/// Prüft, ob die erwarteten Lösungen die Gleichungen erfüllen.
///
/// Zusätzliche Lösungen werden nicht erkannt (dafür bräuchte es einen symbolischen Löser).
pub fn check_loesungen(
    gleichungen: &[String],
    variablen: &[String],
    erwartet: &[std::collections::BTreeMap<String, String>],
) -> (bool, String) {
    for v in variablen {
        if !variable_name_ok(v) {
            return (false, format!("ungültiger Variablenname {v:?}"));
        }
    }
    for loesung in erwartet {
        let mut werte = HashMap::new();
        for (name, wert) in loesung {
            if !variablen.contains(name) {
                continue;
            }
            let expr = match parsen(wert) {
                Ok(e) => e,
                Err(e) => return (false, format!("Lösung {name} = {wert:?} nicht lesbar: {e}")),
            };
            match auswerten(&expr, &HashMap::new()) {
                Ok(v) => {
                    werte.insert(name.clone(), v);
                }
                Err(e) => {
                    return (
                        false,
                        format!("Lösung {name} = {wert:?} nicht auswertbar: {e}"),
                    )
                }
            }
        }
        for gleichung in gleichungen {
            let expr = match parsen(gleichung) {
                Ok(e) => e,
                Err(e) => return (false, format!("check nicht auswertbar: {e}")),
            };
            match auswerten(&expr, &werte) {
                Ok(wert)
                    if wert.abs()
                        <= 1e-6 * 1.0f64.max(werte.values().fold(0.0, |m, v| m.max(v.abs()))) => {}
                Ok(wert) => {
                    let text = loesung
                        .iter()
                        .map(|(k, v)| format!("{k} = {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    return (
                        false,
                        format!("erwartete Lösung {{{text}}} ist keine Lösung (Gleichung ergibt {wert:.6})"),
                    );
                }
                Err(e) => return (false, format!("check nicht auswertbar: {e}")),
            }
        }
    }
    (true, String::new())
}

// ---------------------------------------------------------------- Graphen

pub fn graph_pruefen(graph: &Graph) -> (Vec<String>, Vec<Option<String>>) {
    let mut fehler = Vec::new();
    let params = &graph.parameter;
    let mut pnamen = Vec::new();
    let param_re = regex::Regex::new(r"^([a-wyzA-Z]|[a-zA-Z]_[0-9])$").unwrap();
    for p in params {
        let n = p.name.as_str();
        if !param_re.is_match(n) || n == "e" {
            fehler.push(format!(
                "Parametername {n:?} unzulässig (ein Buchstabe außer x/e oder Buchstabe_Ziffer)"
            ));
            continue;
        }
        if !(p.min < p.max) {
            fehler.push(format!("Parameter {n}: min muss kleiner als max sein"));
        }
        if !(p.min <= p.start && p.start <= p.max) {
            fehler.push(format!(
                "Parameter {n}: start liegt nicht zwischen min und max"
            ));
        }
        if p.schritt <= 0.0 || (p.max - p.min) / p.schritt > 1000.0 {
            fehler.push(format!(
                "Parameter {n}: schritt muss > 0 sein und höchstens 1000 Stufen ergeben"
            ));
        }
        pnamen.push(n.to_string());
    }
    let (x0, x1) = (graph.x_min, graph.x_max);
    if !(x0 < x1) {
        fehler.push("x_min muss kleiner als x_max sein".to_string());
        return (fehler, vec![None; graph.funktionen.len()]);
    }
    if graph.funktionen.is_empty() {
        fehler.push("Graph ohne Funktion".to_string());
    }
    let mut js = Vec::new();
    let mut benutzt: BTreeSet<String> = BTreeSet::new();
    let mut alle_geparst = true;
    for (i, f) in graph.funktionen.iter().enumerate() {
        let expr = match parsen(&f.ausdruck) {
            Ok(e) => e,
            Err(e) => {
                fehler.push(format!("Funktion {} ({}): {e}", i + 1, f.ausdruck));
                js.push(None);
                alle_geparst = false;
                continue;
            }
        };
        let mut frei = BTreeSet::new();
        freie_variablen(&expr, &mut frei);
        let erlaubt: BTreeSet<String> = std::iter::once("x".to_string())
            .chain(pnamen.iter().cloned())
            .collect();
        if let Some(unbekannt) = frei.difference(&erlaubt).next() {
            fehler.push(format!(
                "Funktion {} ({}): unbekannter Name {unbekannt:?}",
                i + 1,
                f.ausdruck
            ));
            js.push(None);
            alle_geparst = false;
            continue;
        }
        benutzt.extend(frei);
        let mut varianten = vec![params.iter().map(|p| p.start).collect::<Vec<_>>()];
        if !params.is_empty() {
            varianten.push(params.iter().map(|p| p.min).collect());
            varianten.push(params.iter().map(|p| p.max).collect());
        }
        let mut schlecht: Option<String> = None;
        for werte in &varianten {
            let mut gut = 0;
            let gesamt = 400;
            for k in 0..gesamt {
                let x = x0 + (x1 - x0) * k as f64 / (gesamt - 1) as f64;
                let mut belegung = HashMap::new();
                belegung.insert("x".to_string(), x);
                for (n, w) in pnamen.iter().zip(werte.iter()) {
                    belegung.insert(n.clone(), *w);
                }
                if auswerten(&expr, &belegung)
                    .map(|v| v.is_finite())
                    .unwrap_or(false)
                {
                    gut += 1;
                }
            }
            let anteil = gut as f64 / gesamt as f64;
            if anteil < 0.8 {
                let bel = pnamen
                    .iter()
                    .zip(werte.iter())
                    .map(|(n, w)| format!("{n}={w}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                schlecht = Some(format!(
                    "im Bereich [{x0}, {x1}]{} zu {} % undefiniert – x_min/x_max oder Parameterbereich anpassen",
                    if bel.is_empty() { String::new() } else { format!(" bei {bel}") },
                    ((1.0 - anteil) * 100.0).round()
                ));
                break;
            }
        }
        match schlecht {
            Some(m) => {
                fehler.push(format!("Funktion {} ({}) {m}", i + 1, f.ausdruck));
                js.push(None);
            }
            None => match js_code(&expr) {
                Ok(code) => js.push(Some(code)),
                Err(e) => {
                    fehler.push(format!("Funktion {} ({}): {e}", i + 1, f.ausdruck));
                    js.push(None);
                }
            },
        }
    }
    if alle_geparst {
        for n in &pnamen {
            if !benutzt.contains(n) {
                fehler.push(format!(
                    "Parameter {n} kommt in keiner Funktion vor – der Schieberegler hätte keine Wirkung. Parameter in einen Ausdruck einbauen oder entfernen."
                ));
            }
        }
    }
    if let Some(fl) = &graph.flaeche {
        if !(0 <= fl.funktion && (fl.funktion as usize) < graph.funktionen.len() && fl.von < fl.bis)
        {
            fehler.push("flaeche: ungültiger Funktionsindex oder von >= bis".to_string());
        }
    }
    (fehler, js)
}

/// Ausdruck als JavaScript (für die interaktiven Graphen der Lernseite).
pub fn js_code(expr: &Expr) -> Result<String, String> {
    Ok(match expr {
        Expr::Zahl(z) => {
            if z.fract() == 0.0 && z.is_finite() {
                format!("{}", *z as i64)
            } else {
                format!("{z:?}")
            }
        }
        Expr::Var(name) => match name.as_str() {
            "pi" => "Math.PI".to_string(),
            "E" => "Math.E".to_string(),
            _ => name.clone(),
        },
        Expr::Neg(e) => format!("(-({}))", js_code(e)?),
        Expr::Bin(op, a, b) => {
            let a = js_code(a)?;
            let b = js_code(b)?;
            match op {
                Op::Add => format!("({a} + {b})"),
                Op::Sub => format!("({a} - {b})"),
                Op::Mul => format!("({a} * {b})"),
                Op::Div => format!("({a} / {b})"),
                Op::Pow => format!("Math.pow({a}, {b})"),
            }
        }
        Expr::Fun(name, args) => {
            let args: Result<Vec<String>, String> = args.iter().map(js_code).collect();
            let args = args?;
            let name = match name.as_str() {
                "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
                | "exp" | "sqrt" => format!("Math.{name}"),
                "abs" | "Abs" => "Math.abs".to_string(),
                "floor" => "Math.floor".to_string(),
                "ceiling" => "Math.ceil".to_string(),
                "ln" | "log" => "Math.log".to_string(),
                "Min" => "Math.min".to_string(),
                "Max" => "Math.max".to_string(),
                _ => {
                    return Err(format!(
                        "Funktion {name:?} lässt sich nicht als JS ausgeben"
                    ))
                }
            };
            format!("{name}({})", args.join(", "))
        }
        Expr::Tuple(_) => return Err("Tupel lässt sich nicht als JS ausgeben".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsen_und_rechnen() {
        let e = parsen("2x + 3(x+1)").unwrap();
        let mut w = HashMap::new();
        w.insert("x".to_string(), 2.0);
        assert_eq!(auswerten(&e, &w).unwrap(), 13.0);
        assert_eq!(
            auswerten(&parsen("2^3^2").unwrap(), &HashMap::new()).unwrap(),
            512.0
        );
        assert_eq!(auswerten(&parsen("-x^2").unwrap(), &w).unwrap(), -4.0);
        assert_eq!(
            auswerten(&parsen("sqrt(16) + sin(pi/2)").unwrap(), &HashMap::new()).unwrap(),
            5.0
        );
    }

    #[test]
    fn gleich_mit_variablen() {
        assert!(gleich(
            &parsen("(x+1)^2").unwrap(),
            &parsen("x^2 + 2x + 1").unwrap()
        ));
        assert!(!gleich(
            &parsen("(x+1)^2").unwrap(),
            &parsen("x^2 + 1").unwrap()
        ));
        assert!(gleich(
            &parsen("sin(x)^2 + cos(x)^2").unwrap(),
            &parsen("1").unwrap()
        ));
        assert!(gleich(
            &parsen("pi").unwrap(),
            &parsen("3.141592653589793").unwrap()
        ));
    }

    #[test]
    fn check_gleich_meldungen() {
        assert_eq!(
            check_gleich("integrate(x**2, (x, 0, 2))", "8/3"),
            (true, String::new())
        );
        assert_eq!(
            check_gleich("Rational(1, 3)", "0.3333333333333333"),
            (true, String::new())
        );
        let (ok, m) = check_gleich("2+2", "5");
        assert!(!ok);
        assert!(m.contains("angegeben 5"));
        assert!(!check_gleich("2+", "4").0);
    }

    #[test]
    fn numerisch() {
        assert_eq!(
            check_numerisch("sqrt(2)", 1.414, 0.01),
            (true, String::new())
        );
        assert!(!check_numerisch("sqrt(2)", 1.5, 0.01).0);
        assert!(!check_numerisch("sqrt(-1)", 0.0, 0.01).0);
    }

    #[test]
    fn loesungen_pruefen() {
        let erwartet: Vec<std::collections::BTreeMap<String, String>> =
            serde_json::from_str(r#"[{"x":"-2"},{"x":"2"}]"#).unwrap();
        assert_eq!(
            check_loesungen(&["x**2 - 4".to_string()], &["x".to_string()], &erwartet),
            (true, String::new())
        );
        let falsch: Vec<std::collections::BTreeMap<String, String>> =
            serde_json::from_str(r#"[{"x":"3"}]"#).unwrap();
        let (ok, m) = check_loesungen(&["x**2 - 4".to_string()], &["x".to_string()], &falsch);
        assert!(!ok);
        assert!(m.contains("keine Lösung"));
    }

    #[test]
    fn ableiten_und_summe() {
        let d = ableiten(&parsen("x^3 + 2x").unwrap(), "x").unwrap();
        let mut w = HashMap::new();
        w.insert("x".to_string(), 2.0);
        assert_eq!(auswerten(&d, &w).unwrap(), 14.0);
        assert_eq!(
            auswerten(&parsen("Sum(i, (i, 1, 10))").unwrap(), &HashMap::new()).unwrap(),
            55.0
        );
        assert_eq!(
            auswerten(&parsen("diff(x^2, x)").unwrap(), &{
                let mut w = HashMap::new();
                w.insert("x".to_string(), 3.0);
                w
            })
            .unwrap(),
            6.0
        );
    }

    #[test]
    fn js_ausgabe() {
        assert_eq!(
            js_code(&parsen("x^2 + sin(x)").unwrap()).unwrap(),
            "(Math.pow(x, 2) + Math.sin(x))"
        );
        assert!(js_code(&parsen("(x, 1)").unwrap()).is_err());
    }

    fn graph(json: &str) -> Graph {
        let block: crate::schema::Block = serde_json::from_str(json).unwrap();
        match block {
            crate::schema::Block::Graph(b) => b.graph,
            _ => panic!("kein Graph"),
        }
    }

    #[test]
    fn graph_ok_und_parameter() {
        let g = graph(
            r#"{"typ":"graph","quelle":"ki","graph":{"x_min":-5,"x_max":5,
                "funktionen":[{"ausdruck":"a*x^2"}],
                "parameter":[{"name":"a","min":-2,"max":2,"schritt":0.1,"start":1}]}}"#,
        );
        let (fehler, js) = graph_pruefen(&g);
        assert!(fehler.is_empty(), "{fehler:?}");
        assert_eq!(js, [Some("(a * Math.pow(x, 2))".to_string())]);
    }

    #[test]
    fn graph_fehler() {
        let g = graph(
            r#"{"typ":"graph","quelle":"ki","graph":{"x_min":5,"x_max":-5,
                "funktionen":[{"ausdruck":"sqrt(x)"}],
                "parameter":[{"name":"e","min":1,"max":2,"schritt":0.1,"start":1}]}}"#,
        );
        let (fehler, _) = graph_pruefen(&g);
        assert!(fehler.iter().any(|f| f.contains("x_min")));
        assert!(fehler.iter().any(|f| f.contains("Parametername")));
    }

    #[test]
    fn graph_unbenutzter_parameter() {
        let g = graph(
            r#"{"typ":"graph","quelle":"ki","graph":{"x_min":-1,"x_max":1,
                "funktionen":[{"ausdruck":"x"}],
                "parameter":[{"name":"a","min":-2,"max":2,"schritt":0.1,"start":1}]}}"#,
        );
        let (fehler, _) = graph_pruefen(&g);
        assert!(fehler
            .iter()
            .any(|f| f.contains("kommt in keiner Funktion vor")));
    }
}
