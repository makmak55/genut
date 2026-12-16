//! SQL-Prüfungen in einer leeren In-Memory-Datenbank (SQLite, wie im Original).

use crate::schema::{SqlErgebnis, SqlWert};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::Connection;

pub const MAX_ZEILEN: usize = 200;

fn verbindung() -> rusqlite::Result<Connection> {
    let mut con = Connection::open_in_memory()?;
    // Keine fremden Datenbankdateien öffnen.
    con.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }))?;
    Ok(con)
}

fn leer(fehler: Option<String>) -> SqlErgebnis {
    SqlErgebnis {
        spalten: Vec::new(),
        zeilen: Vec::new(),
        fehler,
    }
}

fn wert(v: ValueRef<'_>) -> SqlWert {
    match v {
        ValueRef::Null => SqlWert::Nichts,
        ValueRef::Integer(n) => SqlWert::Ganz(n),
        ValueRef::Real(f) => SqlWert::Komma(f),
        ValueRef::Text(t) => SqlWert::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => SqlWert::Text(String::from_utf8_lossy(b).into_owned()),
    }
}

/// Führt Beispieldaten + Abfrage in einer leeren In-Memory-Datenbank aus.
pub fn sql_ausfuehren(schema_sql: &str, abfrage: &str) -> SqlErgebnis {
    let con = match verbindung() {
        Ok(con) => con,
        Err(e) => return leer(Some(format!("Datenbank nicht verfügbar: {e}"))),
    };
    if let Err(e) = con.execute_batch(schema_sql) {
        return leer(Some(format!(
            "Fehler in den Beispieldaten (schema_sql): {e}"
        )));
    }
    let mut letzte: Option<SqlErgebnis> = None;
    for st in sql_anweisungen(abfrage) {
        let mut vorbereitet = match con.prepare(&st) {
            Ok(p) => p,
            Err(e) => return leer(Some(format!("Fehler in der Abfrage: {e}"))),
        };
        if vorbereitet.column_count() == 0 {
            if let Err(e) = vorbereitet.execute([]) {
                return leer(Some(format!("Fehler in der Abfrage: {e}")));
            }
            letzte = Some(leer(None));
            continue;
        }
        let spalten: Vec<String> = vorbereitet
            .column_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut zeilen = Vec::new();
        let mut rows = match vorbereitet.query([]) {
            Ok(rows) => rows,
            Err(e) => return leer(Some(format!("Fehler in der Abfrage: {e}"))),
        };
        loop {
            match rows.next() {
                Ok(Some(zeile)) => {
                    if zeilen.len() >= MAX_ZEILEN {
                        break;
                    }
                    let mut werte = Vec::with_capacity(spalten.len());
                    for i in 0..spalten.len() {
                        werte.push(match zeile.get_ref(i) {
                            Ok(v) => wert(v),
                            Err(_) => SqlWert::Nichts,
                        });
                    }
                    zeilen.push(werte);
                }
                Ok(None) => break,
                Err(e) => return leer(Some(format!("Fehler in der Abfrage: {e}"))),
            }
        }
        letzte = Some(SqlErgebnis {
            spalten,
            zeilen,
            fehler: None,
        });
    }
    letzte.unwrap_or_else(|| leer(None))
}

/// Teilt an `;` außerhalb von Zeichenketten (für Abfragen mit mehreren Anweisungen).
pub fn sql_anweisungen(text: &str) -> Vec<String> {
    let mut teile = Vec::new();
    let mut cur = String::new();
    let mut q: Option<char> = None;
    for ch in text.chars() {
        if let Some(quote) = q {
            cur.push(ch);
            if ch == quote {
                q = None;
            }
        } else if ch == '\'' || ch == '"' {
            q = Some(ch);
            cur.push(ch);
        } else if ch == ';' {
            if !cur.trim().is_empty() {
                teile.push(cur.clone());
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if !cur.trim().is_empty() {
        teile.push(cur);
    }
    teile
}

fn sql_wert(v: &SqlWert) -> String {
    match v {
        SqlWert::Nichts => "NULL".to_string(),
        SqlWert::Ganz(n) => n.to_string(),
        SqlWert::Komma(f) => {
            if f.fract() == 0.0 && f.is_finite() {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        SqlWert::Text(t) => t.clone(),
    }
}

fn zelle_gleich(a: &str, b: &str) -> bool {
    if a.trim() == b.trim() {
        return true;
    }
    let zahl = |s: &str| s.trim().replace(',', ".").parse::<f64>();
    if let (Ok(x), Ok(y)) = (zahl(a), zahl(b)) {
        return (x - y).abs() <= 1e-6 * x.abs().max(1.0);
    }
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    a == b && a == "null"
}

/// Prüft das Ergebnis einer Abfrage gegen die erwarteten Zeilen.
pub fn check_sql(
    schema_sql: &str,
    abfrage: &str,
    erwartet: &[Vec<String>],
    reihenfolge: bool,
) -> (bool, String) {
    let r = sql_ausfuehren(schema_sql, abfrage);
    if let Some(fehler) = r.fehler {
        return (false, fehler);
    }
    let ist: Vec<Vec<String>> = r
        .zeilen
        .iter()
        .map(|z| z.iter().map(sql_wert).collect())
        .collect();
    let soll: Vec<Vec<String>> = erwartet
        .iter()
        .map(|z| z.iter().map(ToString::to_string).collect())
        .collect();
    if ist.len() != soll.len() {
        return (
            false,
            format!(
                "Abfrage liefert {} Zeilen, erwartet {}. Erste Zeilen: {:?}",
                ist.len(),
                soll.len(),
                ist.iter().take(5).collect::<Vec<_>>()
            ),
        );
    }
    let (ist, soll) = if reihenfolge {
        (ist, soll)
    } else {
        let mut ist = ist;
        let mut soll = soll;
        ist.sort();
        soll.sort();
        (ist, soll)
    };
    for (zi, zs) in ist.iter().zip(soll.iter()) {
        if zi.len() != zs.len() || !zi.iter().zip(zs.iter()).all(|(a, b)| zelle_gleich(a, b)) {
            return (
                false,
                format!(
                    "Ergebnis weicht ab: Abfrage liefert {zi:?}, erwartet {zs:?} (alle Zeilen: {:?})",
                    ist.iter().take(8).collect::<Vec<_>>()
                ),
            );
        }
    }
    (true, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "CREATE TABLE schueler(id INTEGER, name TEXT, note REAL);\
                          INSERT INTO schueler VALUES (1,'Anna',1.5),(2,'Bo',2.0),(3,NULL,3.25);";

    #[test]
    fn abfrage_mit_spalten_und_zeilen() {
        let r = sql_ausfuehren(SCHEMA, "SELECT id, name FROM schueler ORDER BY id");
        assert_eq!(r.fehler, None);
        assert_eq!(r.spalten, ["id", "name"]);
        assert_eq!(r.zeilen.len(), 3);
        assert_eq!(
            r.zeilen[0],
            [SqlWert::Ganz(1), SqlWert::Text("Anna".into())]
        );
        assert_eq!(r.zeilen[2][1], SqlWert::Nichts);
    }

    #[test]
    fn fehler_in_schema_und_abfrage() {
        let r = sql_ausfuehren("CREATE TABLE kaputt(", "SELECT 1");
        assert!(r.fehler.unwrap().starts_with("Fehler in den Beispieldaten"));
        let r = sql_ausfuehren(SCHEMA, "SELECT gibt_es_nicht FROM schueler");
        assert!(r.fehler.unwrap().starts_with("Fehler in der Abfrage"));
    }

    #[test]
    fn mehrere_anweisungen_letzte_zaehlt() {
        let r = sql_ausfuehren(
            SCHEMA,
            "UPDATE schueler SET note = 1; SELECT count(*) AS n FROM schueler;",
        );
        assert_eq!(r.fehler, None);
        assert_eq!(r.spalten, ["n"]);
        assert_eq!(r.zeilen, [[SqlWert::Ganz(3)]]);
        let r = sql_ausfuehren(SCHEMA, "SELECT 1; UPDATE schueler SET note = 1");
        assert_eq!(r.spalten, Vec::<String>::new());
        assert_eq!(r.fehler, None);
    }

    #[test]
    fn attach_wird_verboten() {
        let r = sql_ausfuehren(SCHEMA, "ATTACH DATABASE '/tmp/boese.db' AS boese");
        assert!(r.fehler.is_some());
    }

    #[test]
    fn anweisungen_trennen() {
        assert_eq!(
            sql_anweisungen("SELECT ';'; SELECT 2"),
            ["SELECT ';'", " SELECT 2"]
        );
        assert_eq!(sql_anweisungen("  ;; "), Vec::<String>::new());
    }

    #[test]
    fn check_vergleicht() {
        assert_eq!(
            check_sql(
                SCHEMA,
                "SELECT name FROM schueler WHERE id = 1",
                &[vec!["Anna".into()]],
                false
            ),
            (true, String::new())
        );
        let (ok, m) = check_sql(
            SCHEMA,
            "SELECT count(*) FROM schueler",
            &[vec!["2".into()]],
            false,
        );
        assert!(!ok);
        assert!(m.contains("erwartet"));
        // Zahlen mit Komma und NULL/None zählen als gleich
        assert!(
            check_sql(
                SCHEMA,
                "SELECT note FROM schueler WHERE id=1",
                &[vec!["1,5".into()]],
                false
            )
            .0
        );
        assert!(
            check_sql(
                SCHEMA,
                "SELECT name FROM schueler WHERE id=3",
                &[vec!["NULL".into()]],
                false
            )
            .0
        );
        assert!(
            check_sql(
                SCHEMA,
                "SELECT id FROM schueler ORDER BY id",
                &[vec!["3".into()], vec!["2".into()], vec!["1".into()]],
                false
            )
            .0
        );
        assert!(
            !check_sql(
                SCHEMA,
                "SELECT id FROM schueler ORDER BY id",
                &[vec!["3".into()], vec!["2".into()], vec!["1".into()]],
                true
            )
            .0
        );
    }
}
