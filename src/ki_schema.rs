//! JSON-Schema für KI-Antworten: aus den Rust-Typen erzeugt, Server-Felder entfernt und
//! auf die Blocktypen/Check-Arten des Fach-Profils gefiltert.

use crate::faecher::{erlaubte_bloecke, profil};
use crate::schema::*;
use schemars::schema_for;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KiTyp {
    Patch,
    Korrektur,
    NeuBlock,
    NeuAufgabe,
    NeuKarte,
    NeuFrage,
}

/// Schlüsselwörter, die Structured-Output-Modi oft ablehnen.
const WEG: [&str; 14] = [
    "discriminator",
    "title",
    "default",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "format",
    "$schema",
];

fn bereinigen(knoten: Value) -> Value {
    match knoten {
        Value::Object(map) => {
            let mut neu = serde_json::Map::new();
            for (k, v) in map {
                if WEG.contains(&k.as_str()) && !(k == "title" && v.is_object()) {
                    continue;
                }
                if k == "properties" {
                    let props = v
                        .as_object()
                        .map(|o| {
                            o.iter()
                                .map(|(n, s)| (n.clone(), bereinigen(s.clone())))
                                .collect()
                        })
                        .unwrap_or_default();
                    neu.insert(k, Value::Object(props));
                    continue;
                }
                let (k, v) = if k == "oneOf" {
                    ("anyOf".to_string(), bereinigen(v))
                } else {
                    (k, bereinigen(v))
                };
                neu.insert(k, v);
            }
            if neu.get("type") == Some(&Value::String("object".into()))
                && neu.contains_key("properties")
            {
                neu.insert("additionalProperties".into(), Value::Bool(false));
            }
            Value::Object(neu)
        }
        Value::Array(liste) => Value::Array(liste.into_iter().map(bereinigen).collect()),
        anderes => anderes,
    }
}

fn konst(defn: &Value, feld: &str) -> Option<String> {
    let p = defn.get("properties")?.get(feld)?;
    p.get("const")
        .and_then(Value::as_str)
        .or_else(|| {
            p.get("enum")
                .and_then(Value::as_array)
                .and_then(|e| e.first())
                .and_then(Value::as_str)
        })
        .map(str::to_string)
}

fn filtern(schema: Value, bloecke: &HashSet<&str>, checks: &HashSet<&str>) -> Value {
    let mut schema = schema;
    let defs: serde_json::Map<String, Value> = schema
        .get("$defs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut weg: HashSet<String> = HashSet::new();
    for (name, d) in &defs {
        if name.ends_with("Block") {
            if let Some(t) = konst(d, "typ") {
                if !bloecke.contains(t.as_str()) {
                    weg.insert(name.clone());
                }
            }
        }
        if name.starts_with("Check") {
            if let Some(a) = konst(d, "art") {
                if !checks.contains(a.as_str()) {
                    weg.insert(name.clone());
                }
            }
        }
    }
    gehen(&mut schema, &weg, bloecke, checks);
    if let Some(defs) = schema.get_mut("$defs").and_then(Value::as_object_mut) {
        for n in &weg {
            defs.remove(n);
        }
    }
    leere_unions_entfernen(&mut schema);
    // nicht mehr referenzierte Definitionen entfernen
    loop {
        let defs = schema
            .get("$defs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if defs.is_empty() {
            break;
        }
        let mut ohne = schema.clone();
        if let Some(obj) = ohne.as_object_mut() {
            obj.remove("$defs");
        }
        let text = serde_json::to_string(&ohne).unwrap_or_default()
            + &serde_json::to_string(&defs).unwrap_or_default();
        let unbenutzt: Vec<String> = defs
            .keys()
            .filter(|n| !text.contains(&format!("\"#/$defs/{n}\"")))
            .cloned()
            .collect();
        if unbenutzt.is_empty() {
            break;
        }
        if let Some(d) = schema.get_mut("$defs").and_then(Value::as_object_mut) {
            for n in unbenutzt {
                d.remove(&n);
            }
        }
    }
    schema
}

fn gehen(k: &mut Value, weg: &HashSet<String>, bloecke: &HashSet<&str>, checks: &HashSet<&str>) {
    match k {
        Value::Object(map) => {
            for schl in ["anyOf", "oneOf"] {
                if let Some(Value::Array(liste)) = map.get_mut(schl) {
                    liste.retain(|e| {
                        if let Some(r) = e.get("$ref").and_then(Value::as_str) {
                            if let Some(name) = r.split('/').next_back() {
                                return !weg.contains(name);
                            }
                        }
                        if let Some(t) = e
                            .get("properties")
                            .and_then(|p| p.get("typ"))
                            .and_then(|t| t.get("const"))
                            .and_then(Value::as_str)
                        {
                            return bloecke.contains(t);
                        }
                        if let Some(a) = e
                            .get("properties")
                            .and_then(|p| p.get("art"))
                            .and_then(|t| t.get("const"))
                            .and_then(Value::as_str)
                        {
                            return checks.contains(a);
                        }
                        true
                    });
                }
            }
            for v in map.values_mut() {
                gehen(v, weg, bloecke, checks);
            }
        }
        Value::Array(liste) => {
            for v in liste {
                gehen(v, weg, bloecke, checks);
            }
        }
        _ => {}
    }
}

fn ist_leer(k: &Value) -> bool {
    k.as_object()
        .map(|o| {
            ["anyOf", "oneOf"]
                .iter()
                .any(|x| o.get(*x) == Some(&Value::Array(Vec::new())))
        })
        .unwrap_or(false)
}

/// Nach dem Filtern: Union-Zweige ohne Alternative entfernen.
fn leere_unions_entfernen(k: &mut Value) {
    match k {
        Value::Array(liste) => {
            for x in liste {
                leere_unions_entfernen(x);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                leere_unions_entfernen(v);
            }
            for schl in ["anyOf", "oneOf"] {
                if let Some(Value::Array(liste)) = map.get_mut(schl) {
                    liste.retain(|x| !ist_leer(x));
                }
            }
            let mut leer = Vec::new();
            if let Some(Value::Object(props)) = map.get_mut("properties") {
                leer = props
                    .iter()
                    .filter(|(_, v)| ist_leer(v))
                    .map(|(n, _)| n.clone())
                    .collect();
                for n in &leer {
                    props.remove(n);
                }
            }
            if !leer.is_empty() {
                if let Some(Value::Array(req)) = map.get_mut("required") {
                    req.retain(|r| {
                        r.as_str()
                            .map(|s| !leer.iter().any(|l| l == s))
                            .unwrap_or(true)
                    });
                }
            }
            if let Some(items) = map.get_mut("items") {
                if ist_leer(items) {
                    *items = serde_json::json!({"oneOf": []});
                }
            }
        }
        _ => {}
    }
}

/// JSON-Schema ohne Server-Felder und ohne Schlüsselwörter, die Structured-Output-Modi
/// oft ablehnen. Mit `fach`: nur die Blocktypen und Check-Arten des Fach-Profils.
pub fn ki_schema(typ: KiTyp, fach: Option<&str>) -> Value {
    let schema = match typ {
        KiTyp::Patch => serde_json::to_value(schema_for!(Patch)),
        KiTyp::Korrektur => serde_json::to_value(schema_for!(Korrektur)),
        KiTyp::NeuBlock => serde_json::to_value(schema_for!(NeuBlock)),
        KiTyp::NeuAufgabe => serde_json::to_value(schema_for!(NeuAufgabe)),
        KiTyp::NeuKarte => serde_json::to_value(schema_for!(NeuKarte)),
        KiTyp::NeuFrage => serde_json::to_value(schema_for!(NeuFrage)),
    }
    .unwrap_or(Value::Null);
    let schema = match fach {
        Some(fach) => {
            let bloecke: HashSet<&str> = erlaubte_bloecke(fach).into_iter().collect();
            let checks: HashSet<&str> = profil(fach).checks.iter().copied().collect();
            filtern(schema, &bloecke, &checks)
        }
        None => schema,
    };
    bereinigen(schema)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(schema: &Value) -> String {
        serde_json::to_string(schema).unwrap()
    }

    #[test]
    fn keine_serverfelder() {
        let s = text(&ki_schema(KiTyp::Patch, None));
        for feld in [
            "\"id\"",
            "\"pruefung\"",
            "\"gesperrt\"",
            "\"ausdruck_js\"",
            "\"discriminator\"",
            "\"oneOf\"",
        ] {
            assert!(!s.contains(feld), "{feld} ist noch im Schema");
        }
        assert!(s.contains("\"thema_id\""), "NeuerBlock braucht thema_id");
    }

    #[test]
    fn objekte_sind_geschlossen() {
        let schema = ki_schema(KiTyp::Korrektur, None);
        fn pruefen(k: &Value) {
            if let Some(o) = k.as_object() {
                if o.get("type") == Some(&Value::String("object".into()))
                    && o.contains_key("properties")
                {
                    assert_eq!(o.get("additionalProperties"), Some(&Value::Bool(false)));
                }
                for v in o.values() {
                    pruefen(v);
                }
            } else if let Some(l) = k.as_array() {
                for v in l {
                    pruefen(v);
                }
            }
        }
        pruefen(&schema);
    }

    #[test]
    fn fach_filtert_blocktypen() {
        let s = text(&ki_schema(KiTyp::Patch, Some("pos")));
        assert!(s.contains("\"const\":\"code\""));
        assert!(s.contains("\"const\":\"befehl\""));
        assert!(!s.contains("\"const\":\"formel\""));
        assert!(!s.contains("\"const\":\"klimadiagramm\""));
        let s = text(&ki_schema(KiTyp::Patch, Some("mathe")));
        assert!(s.contains("\"const\":\"formel\""));
        assert!(!s.contains("\"const\":\"struktur\""));
        let s = text(&ki_schema(KiTyp::Patch, Some("chemie")));
        assert!(s.contains("\"const\":\"struktur\""));
    }

    #[test]
    fn fach_filtert_checks() {
        // Sprachen haben keine Check-Arten: die Union fällt weg.
        let s = text(&ki_schema(KiTyp::Patch, Some("englisch")));
        assert!(!s.contains("\"const\":\"gleich\""));
        let s = text(&ki_schema(KiTyp::Patch, Some("mathe")));
        assert!(s.contains("\"const\":\"gleich\""));
        assert!(s.contains("\"const\":\"numerisch\""));
        // Datenbanken: nur SQL
        let s = text(&ki_schema(KiTyp::Patch, Some("dbi")));
        assert!(s.contains("\"const\":\"sql\""));
        assert!(!s.contains("\"const\":\"gleich\""));
    }

    #[test]
    fn alle_typen_erzeugen_schema() {
        for typ in [
            KiTyp::Patch,
            KiTyp::Korrektur,
            KiTyp::NeuBlock,
            KiTyp::NeuAufgabe,
            KiTyp::NeuKarte,
            KiTyp::NeuFrage,
        ] {
            let s = ki_schema(typ, Some("mathe"));
            assert!(s.is_object(), "{typ:?}");
            assert!(
                s.get("anyOf").is_some()
                    || s.get("properties").is_some()
                    || s.get("$ref").is_some()
            );
        }
    }
}
