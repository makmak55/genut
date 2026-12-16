# Rust-Port von gen_Ut

Dieser Zweig (`rust-port`) schreibt die Python-Anwendung in Rust neu. Die Web-Oberfläche
(`ui/`) und die Node-Werkzeuge (`node/`, MathJax, Mermaid, sql.js) bleiben unverändert –
sie sind kein Python und werden vom Rust-Server mit ausgeliefert.

## Bauen und starten

```sh
cargo build --release
./target/release/genut serve          # http://127.0.0.1:8765
```

Weitere Befehle entsprechen dem Original:

```sh
genut render <ordner> [ziel]   # inhalt.json prüfen und als Lernseite rendern (ohne KI)
genut run <slug>              # Pipeline im Terminal: transkribieren und generieren
genut neu <name> <fotos…>      # Projekt anlegen und Fotos hinzufügen
```

Voraussetzungen: Rust, Node.js mit `npm install` (für MathJax, Mermaid, SQL.js und
PDF-Erzeugung). Für Dokumente werden `pdftotext`/`pdftoppm` (PDF) und für HEIC
`heif-convert` benötigt.

## Aufbau

| Datei | Aufgabe |
|---|---|
| `src/schema.rs` | Datenmodell von `inhalt.json`, Projekten und KI-Antworten |
| `src/ki_schema.rs` | JSON-Schema für die KI, gefiltert nach Fach-Profil |
| `src/config.rs` | `config.toml` lesen und kommentarerhaltend schreiben |
| `src/projekt.rs` | Projekte auf der Platte, atomare Schreibvorgänge, Verlauf |
| `src/gruppen.rs`, `src/projektliste.rs` | Gruppen und sortierte Projektliste |
| `src/faecher.rs`, `src/themen.rs`, `src/text.rs` | Fach-Profile, Themenumfang, Namenssortierung |
| `src/patch.rs` | IDs vergeben, KI-Patches anwenden, Elemente ersetzen/löschen |
| `src/pruefer.rs` | Prüfung von Blöcken, Aufgaben, Karten, Fragen |
| `src/mathe.rs` | Ausdrucksrechner (Ersatz für SymPy), Graphprüfung, JS-Ausgabe |
| `src/chemie.rs`, `src/einheiten.rs`, `src/sql.rs`, `src/subnetz.rs` | Fachprüfungen |
| `src/einlesen.rs` | Dokumente (md, txt, html, docx, pptx, pdf) ohne KI einlesen |
| `src/modelle.rs` | Claude Code, Gemini, Ollama |
| `src/pipeline.rs` | Fotos → Transkript → Patch → Prüfen/Korrigieren → Rendern |
| `src/render/` | Lernseite als Offline-HTML (Markdown, Klimadiagramm, Blöcke) |
| `src/formelsammlung.rs` | Formelauswahl und PDF-Erzeugung |
| `src/export.rs` | Veröffentlichen auf GitHub Pages |
| `src/server.rs` | HTTP-API mit axum |

## Kompatible Datenablage

Projekte, `config.toml`, `gruppen.json`, `formelsammlung.json` und `inhalt.json` behalten
Format und Pfade des Originals. Ein mit der Python-Version angelegtes Projekt lässt sich
mit dem Rust-Programm weiterverwenden.

- Wurzel: `GENUT_WURZEL`, sonst das aktuelle Arbeitsverzeichnis.
  (Das Original nimmt den Paketordner; für ein eigenständiges Programm ist das
  Arbeitsverzeichnis vorhersagbarer.)
- `GENUT_CONFIG` überschreibt den Pfad von `config.toml`.
- `GENUT_PROJEKTE` überschreibt den Projektordner (Standard `projekte/`).
- `GENUT_NODE` überschreibt den Node-Befehl.

## Bewusste Abweichungen

- **SymPy** gibt es in Rust nicht. `src/mathe.rs` prüft Ausdrücke numerisch (Stichproben),
  unterstützt u. a. `diff`, bestimmte Integrale (numerisch), `Sum`, `Rational` und `Eq`.
  Bei `loesungen` werden die erwarteten Lösungen eingesetzt und geprüft; zusätzliche
  Lösungen werden nicht erkannt.
- **Strukturformeln** werden noch nicht gezeichnet (SMILES wird für die Summenformel-Prüfung
  ausgewertet, aber nicht als SVG gerendert).
- **Optionale Funktionsmodule** (`austausch`, `lernplan`, `pruefung`, `ki_einrichtung`)
  sind noch nicht portiert. Die Kern-API läuft ohne sie; die zugehörigen UI-Bereiche
  antworten mit 404.
- Einzelne Fehlermeldungen (Validierung, TOML-Parser) unterscheiden sich im Wortlaut vom
  Original, weil serde/Rust andere Texte liefern.

## Tests

```sh
cargo test
```

123 Tests decken Schema, Konfiguration, Projekte, Gruppen, Projektliste, Patches,
Prüfer, Rechner, Chemie, Einheiten, SQL, Subnetze, Dokumente, Renderer, Formelsammlung
und Server-Routing ab.
