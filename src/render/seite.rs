//! Die Lernseite: Template-Port von `seite.html.j2` und der Prerender-Schritt.

use super::bloecke::{badges, block, fehlerbox, Kontext};
use super::{esc, esc_attr, font_css, graphen, md, mdi, sqljs, striptags, SEITE_CSS, SEITE_JS};
use crate::config::{node_befehl, wurzel};
use crate::faecher;
use crate::prozess::ausfuehren;
use crate::schema::{AufgabeArt, Block, Dokument, FrageArt, Quelle, Thema};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

const CHEV: &str = r##"<svg class="chev" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 6l6 6-6 6"/></svg>"##;

#[derive(Debug, Clone, Serialize)]
pub struct RenderErgebnis {
    pub datei: String,
    pub bytes: u64,
    pub warnung: bool,
    pub log: String,
}

fn art_text(art: AufgabeArt) -> &'static str {
    match art {
        AufgabeArt::Foto => "foto",
        AufgabeArt::Probe => "probe",
    }
}

fn frage_art_text(art: FrageArt) -> &'static str {
    match art {
        FrageArt::Mc => "mc",
        FrageArt::Wahrfalsch => "wahrfalsch",
    }
}

fn ki_badge(quelle: Quelle) -> &'static str {
    if quelle == Quelle::Ki {
        r##" · <span class="badge ki">KI</span>"##
    } else {
        ""
    }
}

/// Rendert das HTML mit TeX-Quelltext (noch ohne MathJax).
pub fn html_bauen(
    doc: &Dokument,
    fotos: Option<&Path>,
    slug: &str,
    diagramme: Option<&Path>,
) -> String {
    let fach = faecher::fach(doc.projekt.fach.as_str());
    let graphen = graphen(doc);
    let themen: HashMap<&str, &Thema> = doc.themen.iter().map(|t| (t.id.as_str(), t)).collect();
    let spick: Vec<(&Thema, Vec<&Block>)> = doc
        .themen
        .iter()
        .filter_map(|t| {
            let bl: Vec<&Block> = t.bloecke.iter().filter(|b| b.spick()).collect();
            if bl.is_empty() {
                None
            } else {
                Some((t, bl))
            }
        })
        .collect();
    let vokabeln: Vec<(&Thema, &Block)> = doc
        .themen
        .iter()
        .flat_map(|t| t.bloecke.iter().map(move |b| (t, b)))
        .filter(|(_, b)| matches!(b, Block::Vokabel(_)))
        .collect();
    let alle_bloecke: Vec<&Block> = doc
        .themen
        .iter()
        .flat_map(|t| t.bloecke.iter())
        .chain(
            doc.aufgaben
                .iter()
                .flat_map(|a| a.schritte.iter())
                .flat_map(|s| s.bloecke.iter()),
        )
        .collect();
    let hat_sql = alle_bloecke.iter().any(|b| matches!(b, Block::Sql(_)));
    let quiz: Vec<&crate::schema::Frage> = doc
        .quiz
        .iter()
        .filter(|q| match q.art {
            FrageArt::Mc => {
                q.optionen.len() >= 2
                    && q.richtig
                        .is_some_and(|r| r >= 0 && (r as usize) < q.optionen.len())
            }
            FrageArt::Wahrfalsch => q.wahr.is_some(),
        })
        .collect();
    let mut karten_ids: Vec<&str> = doc.karten.iter().map(|k| k.id.as_str()).collect();
    let vok_ids: Vec<String> = vokabeln
        .iter()
        .map(|(_, b)| format!("v-{}", b.id()))
        .collect();
    karten_ids.extend(vok_ids.iter().map(String::as_str));
    let mut graph_map = serde_json::Map::new();
    let mut graph_eintraege: Vec<(&String, &super::GraphDaten)> = graphen.iter().collect();
    graph_eintraege.sort_by_key(|(k, _)| *k);
    for (k, v) in graph_eintraege {
        graph_map.insert(k.clone(), serde_json::to_value(v).unwrap_or_default());
    }
    let daten = json!({
        "slug": slug,
        "graphen": graph_map,
        "themen": doc.themen.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        "aufgaben": doc.aufgaben.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        "karten": karten_ids,
        "quiz": quiz.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
    });
    // Ohne jedes "<": Sonst könnte Text wie "<!--<script>" den Rest der Seite verschlucken.
    let daten_json = serde_json::to_string(&daten)
        .unwrap_or_else(|_| "{}".to_string())
        .replace('<', "\\u003c");

    let mut o = String::new();
    let _ = write!(
        o,
        r##"<!doctype html>
<html lang="{}" data-profil="{}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="generator" content="gen_Ut">
<meta name="theme-color" content="#f5efe4" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#1b1714" media="(prefers-color-scheme: dark)">
<title>{}</title>
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='8' fill='%23a8482a'/%3E%3Cpath d='M8 9h7a3 3 0 0 1 3 3v11a3 3 0 0 0-3-3H8zM24 9h-3a3 3 0 0 0-3 3' stroke='%23fffaf4' stroke-width='2' fill='none' stroke-linejoin='round'/%3E%3C/svg%3E">
<style>{}</style>
<style>{}</style>
<!--MATH-STYLE-->
</head>
<body>
<a class="skip" href="#main">Zum Inhalt springen</a>
<header class="topbar">
  <div class="topbar-in">
    <a class="brand" href="#start"><span class="brand-t">{}</span>"##,
        esc_attr(&doc.projekt.sprache),
        fach.profil,
        esc(&doc.projekt.titel),
        font_css(),
        SEITE_CSS,
        esc(&doc.projekt.titel)
    );
    if !doc.projekt.untertitel.is_empty() {
        let _ = write!(
            o,
            r##"<span class="brand-s">{}</span>"##,
            esc(&doc.projekt.untertitel)
        );
    }
    o.push_str(
        r##"</a>
    <nav class="topnav" aria-label="Bereiche">
      <a href="#start" data-tab="start">Start</a>
      <a href="#lernen" data-tab="lernen">Lernen</a>
      <a href="#aufgaben" data-tab="aufgaben">Aufgaben</a>
      <a href="#karten" data-tab="karten">Karten</a>
      <a href="#quiz" data-tab="quiz">Quiz</a>
      <a href="#spick" data-tab="spick">Spickzettel</a>
    </nav>
    <button type="button" class="iconbtn" id="themeBtn" aria-label="Farbschema: automatisch" title="Farbschema wechseln">
      <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="12" cy="12" r="8"/><path d="M12 4a8 8 0 0 1 0 16z" fill="currentColor"/></svg>
      <span class="theme-l" id="themeLabel">Auto</span>
    </button>
  </div>
</header>

<main id="main">
<!--MATH-START-->

<!-- ===================== START ===================== -->
<section class="view" id="v-start" data-view="start">
  <div class="hero">
    <div class="eyebrow">"##,
    );
    let _ = write!(o, "{}", esc(fach.name));
    let _ = write!(
        o,
        r##"</div>
    <h1>{}</h1>"##,
        esc(&doc.projekt.titel)
    );
    if !doc.projekt.untertitel.is_empty() {
        let _ = write!(
            o,
            r##"<p class="lead">{}</p>"##,
            esc(&doc.projekt.untertitel)
        );
    }
    o.push_str(
        r##"  </div>

  <div class="card progress-card">
    <div class="pc-top"><span class="eyebrow">Dein Fortschritt</span><span class="pc-num" id="progressText">0 %</span></div>
    <div class="bar" aria-hidden="true"><span id="progressBar"></span></div>
    <p class="pc-sub" id="progressSub">Noch nichts erledigt – fang mit dem ersten Thema an.</p>
  </div>

  <h2 class="sec-h">Themen</h2>
  <div class="tiles">
"##,
    );
    if doc.themen.is_empty() {
        o.push_str("    <p class=\"leer\">Noch keine Themen.</p>\n");
    }
    for (i, t) in doc.themen.iter().enumerate() {
        let _ = write!(
            o,
            r##"    <a class="tile" href="#thema-{}" data-thema-tile="{}">
      <span class="tile-n">{}</span>
      <span class="tile-b"><b>{}</b>"##,
            esc_attr(&t.id),
            esc_attr(&t.id),
            i + 1,
            mdi(Some(&t.titel))
        );
        if !t.kurz.is_empty() {
            let _ = write!(o, "<span>{}</span>", mdi(Some(&t.kurz)));
        }
        let _ = write!(
            o,
            r##"</span>
      <span class="tile-s" data-state="{}">offen</span>
    </a>
"##,
            esc_attr(&t.id)
        );
    }
    let _ = write!(
        o,
        r##"  </div>

  <h2 class="sec-h">Üben</h2>
  <div class="tiles tiles-3">
    <a class="tile tile-ueben" href="#aufgaben"><span class="tile-b"><b>Aufgaben</b><span>{} mit Lösungsweg</span></span>{}</a>
    <a class="tile tile-ueben" href="#karten"><span class="tile-b"><b>Karteikarten</b><span>{} Karten</span></span>{}</a>
    <a class="tile tile-ueben" href="#quiz"><span class="tile-b"><b>Quiz</b><span>{} Fragen</span></span>{}</a>
    <a class="tile tile-ueben" href="#spick"><span class="tile-b"><b>Spickzettel</b><span>Alles Wichtige auf einer Seite</span></span>{}</a>
  </div>

  <p class="legende"><span class="badge ki">KI</span> von der KI ergänzt · <span class="badge ok">✓ geprüft</span> maschinell nachgerechnet · <span class="badge warn">⚠ ungeprüft</span> selbst kontrollieren</p>
</section>

<!-- ===================== THEMEN ===================== -->
"##,
        doc.aufgaben.len(),
        CHEV,
        doc.karten.len() + vokabeln.len(),
        CHEV,
        quiz.len(),
        CHEV,
        CHEV
    );

    for (i, t) in doc.themen.iter().enumerate() {
        let n_a = doc.aufgaben.iter().filter(|a| a.thema_id == t.id).count();
        let _ = write!(
            o,
            r##"<section class="view" id="v-thema-{}" data-view="thema-{}" data-thema="{}" hidden>
  <div class="hero">
    <div class="eyebrow">Thema {} von {}{}</div>
    <h1>{}</h1>"##,
            esc_attr(&t.id),
            esc_attr(&t.id),
            esc_attr(&t.id),
            i + 1,
            doc.themen.len(),
            ki_badge(t.quelle),
            mdi(Some(&t.titel))
        );
        if !t.kurz.is_empty() {
            let _ = write!(o, r##"<p class="lead">{}</p>"##, mdi(Some(&t.kurz)));
        }
        o.push_str("  </div>\n  <div class=\"stack\">\n");
        let mut ctx = Kontext::neu(fach, &graphen, fotos, diagramme);
        for b in &t.bloecke {
            o.push_str(&block(&mut ctx, b, true));
            o.push('\n');
        }
        o.push_str("  </div>\n  <div class=\"thema-ende\">\n");
        let _ = write!(
            o,
            r##"    <button type="button" class="btn primary" data-gelesen="{}">Als gelesen markieren</button>
"##,
            esc_attr(&t.id)
        );
        if n_a > 0 {
            let _ = write!(
                o,
                r##"    <a class="btn" href="#aufgaben/{}">{} Aufgabe{} dazu üben</a>
"##,
                esc_attr(&t.id),
                n_a,
                if n_a == 1 { "" } else { "n" }
            );
        }
        if i + 1 < doc.themen.len() {
            let naechstes = &doc.themen[i + 1];
            let _ = write!(
                o,
                r##"    <a class="btn ghost" href="#thema-{}">Nächstes Thema: {}</a>
"##,
                esc_attr(&naechstes.id),
                mdi(Some(&naechstes.titel))
            );
        }
        o.push_str("  </div>\n</section>\n");
    }

    // ---------------------------------------------------------------- Aufgaben
    o.push_str(
        r##"<!-- ===================== AUFGABEN ===================== -->
<section class="view" id="v-aufgaben" data-view="aufgaben" hidden>
  <div class="hero">
    <div class="eyebrow">Üben</div>
    <h1>Aufgaben mit Lösungsweg</h1>
    <p class="lead">Erst selbst auf Papier rechnen, dann Schritt für Schritt aufdecken.</p>
  </div>
  <div class="filter" role="group" aria-label="Aufgaben filtern">
    <label class="sel"><span class="sr">Thema</span>
      <select id="aufgThema"><option value="">Alle Themen</option>"##,
    );
    for t in &doc.themen {
        let _ = write!(
            o,
            r##"<option value="{}">{}</option>"##,
            esc_attr(&t.id),
            striptags(&t.titel)
        );
    }
    o.push_str(
        r##"</select>
    </label>
    <div class="chips">
      <button type="button" class="chip" data-art="" aria-pressed="true">Alle</button>
      <button type="button" class="chip" data-art="foto" aria-pressed="false">Vom Foto</button>
      <button type="button" class="chip" data-art="probe" aria-pressed="false">Probe</button>
    </div>
  </div>
  <div class="stack" id="aufgListe">
"##,
    );
    if doc.aufgaben.is_empty() {
        o.push_str("    <p class=\"leer\">Noch keine Aufgaben.</p>\n");
    }
    for (i, a) in doc.aufgaben.iter().enumerate() {
        let thema_titel = themen
            .get(a.thema_id.as_str())
            .map(|t| striptags(&t.titel))
            .unwrap_or_default();
        let _ = write!(
            o,
            r##"    <details class="task" id="el-{}" data-el="{}" data-thema="{}" data-art="{}">
      <summary>
        <span class="no">{}</span>
        <span class="ttl"><b>{}</b>
          <span class="meta">{} · {} · <span class="diff" aria-label="Schwierigkeit {} von 3">"##,
            esc_attr(&a.id),
            esc_attr(&a.id),
            esc_attr(&a.thema_id),
            art_text(a.art),
            i + 1,
            mdi(Some(&a.titel)),
            esc(&thema_titel),
            if a.art == AufgabeArt::Foto {
                "vom Foto"
            } else {
                "Probeaufgabe"
            },
            a.schwierigkeit
        );
        for k in 0..3 {
            let _ = write!(
                o,
                r##"<i class="{}"></i>"##,
                if (k as i64) < a.schwierigkeit {
                    "on"
                } else {
                    ""
                }
            );
        }
        let _ = write!(
            o,
            r##"</span></span>
        </span>
        <span class="task-badges">{}{}</span>
        <span class="done-mark" aria-hidden="true">✓</span>
        {}
      </summary>
      <div class="body">
        {}
        <div class="given"><div class="eyebrow">Angabe</div><div class="prose">{}</div></div>
        <div class="steps" data-reveal>
"##,
            badges(a.quelle, a.pruefung.as_ref(), false),
            if a.pruefung
                .as_ref()
                .map(|p| p.status == crate::schema::PruefungStatus::Fehler)
                .unwrap_or(false)
            {
                r##"<span class="badge err">⚠</span>"##
            } else {
                ""
            },
            CHEV,
            fehlerbox(a.pruefung.as_ref(), fach),
            md(Some(&a.angabe_md))
        );
        let mut ctx = Kontext::neu(fach, &graphen, fotos, diagramme);
        for (si, s) in a.schritte.iter().enumerate() {
            let _ = write!(
                o,
                r##"          <div class="step"><div class="eyebrow">Schritt {} · {}{}</div>
"##,
                si + 1,
                mdi(Some(&s.titel)),
                if s.quelle == Quelle::Ki && a.quelle == Quelle::Foto {
                    r##" <span class="badge ki">KI</span>"##
                } else {
                    ""
                }
            );
            for b in &s.bloecke {
                o.push_str(&block(&mut ctx, b, true));
                o.push('\n');
            }
            o.push_str("          </div>\n");
        }
        let _ = write!(
            o,
            r##"          <div class="step step-erg"><div class="eyebrow">Ergebnis {}</div><div class="prose">{}</div></div>
        </div>
        <div class="task-foot"><button type="button" class="btn" data-geloest="{}">Selbst gelöst</button></div>
      </div>
    </details>
"##,
            badges(Quelle::Foto, a.pruefung.as_ref(), true),
            md(Some(&a.ergebnis.md)),
            esc_attr(&a.id)
        );
    }
    o.push_str(
        r##"    <p class="leer" id="aufgLeer" hidden>Keine Aufgaben für diesen Filter.</p>
  </div>
</section>

<!-- ===================== KARTEN ===================== -->
<section class="view" id="v-karten" data-view="karten" hidden>
  <div class="hero">
    <div class="eyebrow">Wiederholen</div>
    <h1>Karteikarten</h1>
    <p class="lead">Tippen zum Umdrehen. „Nochmal“ legt die Karte ein Stück weiter nach hinten.</p>
  </div>
"##,
    );
    if !doc.karten.is_empty() || !vokabeln.is_empty() {
        o.push_str(
            r##"  <div class="filter">
    <label class="sel"><span class="sr">Thema</span>
      <select id="kartThema"><option value="">Alle Themen</option>"##,
        );
        for t in &doc.themen {
            let _ = write!(
                o,
                r##"<option value="{}">{}</option>"##,
                esc_attr(&t.id),
                striptags(&t.titel)
            );
        }
        o.push_str(
            r##"</select>
    </label>
    <span class="kmeta"><span id="cardPos">1 / 1</span> · <span id="cardKnown">0 gewusst</span></span>
  </div>
  <div class="flash" id="flash" tabindex="0" role="button" aria-label="Karte umdrehen">
    <div class="inner">
      <div class="face front"><span class="eyebrow" id="cardTopic"></span><div class="fq" id="cardFront"></div><span class="hint">Tippen zum Umdrehen</span></div>
      <div class="face back"><span class="eyebrow">Antwort</span><div class="fa" id="cardBack"></div></div>
    </div>
  </div>
  <div class="btn-row">
    <button class="btn" type="button" id="cardAgain">Nochmal</button>
    <button class="btn primary" type="button" id="cardOk">Gewusst</button>
    <button class="btn ghost" type="button" id="cardShuffle">Mischen</button>
  </div>
  <div id="cardBank" hidden>
"##,
        );
        for k in &doc.karten {
            let thema_titel = themen
                .get(k.thema_id.as_str())
                .map(|t| striptags(&t.titel))
                .unwrap_or_default();
            let _ = write!(
                o,
                r##"    <div class="fc" id="el-{}" data-el="{}" data-k="{}" data-thema="{}" data-thema-titel="{}">
      <div class="f">{}{}{}</div>
      <div class="b">{}</div>
    </div>
"##,
                esc_attr(&k.id),
                esc_attr(&k.id),
                esc_attr(&k.id),
                esc_attr(&k.thema_id),
                esc_attr(&thema_titel),
                fehlerbox(k.pruefung.as_ref(), fach),
                md(Some(&k.vorne_md)),
                badges(k.quelle, k.pruefung.as_ref(), false),
                md(Some(&k.hinten_md))
            );
        }
        for (t, b) in &vokabeln {
            let Block::Vokabel(v) = b else { continue };
            let _ = write!(
                o,
                r##"    <div class="fc" data-k="v-{}" data-thema="{}" data-thema-titel="{}">
      <div class="f"><p><b>{}</b></p></div>
      <div class="b"><p>{}</p>{}</div>
    </div>
"##,
                esc_attr(b.id()),
                esc_attr(&t.id),
                esc_attr(&format!("{} · Vokabel", striptags(&t.titel))),
                esc(&v.wort),
                esc(&v.uebersetzung),
                match &v.beispiel {
                    Some(beispiel) => format!(r##"<p class="vok-b">{}</p>"##, mdi(Some(beispiel))),
                    None => String::new(),
                }
            );
        }
        o.push_str("  </div>\n");
    } else {
        o.push_str("  <p class=\"leer\">Noch keine Karteikarten.</p>\n");
    }
    o.push_str(
        r##"</section>

<!-- ===================== QUIZ ===================== -->
<section class="view" id="v-quiz" data-view="quiz" hidden>
  <div class="hero">
    <div class="eyebrow">Üben</div>
    <h1>Quiz</h1>
    <p class="lead">Falsch beantwortete Fragen kommen am Ende nochmal.</p>
  </div>
"##,
    );
    if !quiz.is_empty() {
        o.push_str(
            r##"  <div class="filter">
    <label class="sel"><span class="sr">Thema</span>
      <select id="quizThema"><option value="">Alle Themen</option>"##,
        );
        for t in &doc.themen {
            let _ = write!(
                o,
                r##"<option value="{}">{}</option>"##,
                esc_attr(&t.id),
                striptags(&t.titel)
            );
        }
        o.push_str(
            r##"</select>
    </label>
    <span class="kmeta" id="quizStand"></span>
  </div>
  <div class="qz-bar" aria-hidden="true"><span id="quizBar"></span></div>
  <div class="quiz-card" id="quizKarte" aria-live="polite"></div>
  <div id="quizBank" hidden>
"##,
        );
        for q in &quiz {
            let thema_titel = themen
                .get(q.thema_id.as_str())
                .map(|t| striptags(&t.titel))
                .unwrap_or_default();
            let _ = write!(
                o,
                r##"    <div class="qz" id="el-{}" data-el="{}" data-q="{}" data-thema="{}" data-art="{}"
         data-thema-titel="{}"
         {}>
      <div class="qf">{}{}<span class="qz-badges">{}</span></div>
"##,
                esc_attr(&q.id),
                esc_attr(&q.id),
                esc_attr(&q.id),
                esc_attr(&q.thema_id),
                frage_art_text(q.art),
                esc_attr(&thema_titel),
                match q.art {
                    FrageArt::Mc => format!(r##"data-richtig="{}""##, q.richtig.unwrap_or(0)),
                    FrageArt::Wahrfalsch => format!(
                        r##"data-wahr="{}""##,
                        if q.wahr.unwrap_or(false) {
                            "true"
                        } else {
                            "false"
                        }
                    ),
                },
                fehlerbox(q.pruefung.as_ref(), fach),
                md(Some(&q.frage_md)),
                badges(q.quelle, q.pruefung.as_ref(), true)
            );
            for option in &q.optionen {
                let _ = write!(o, "      <div class=\"qo\">{}</div>\n", md(Some(option)));
            }
            let _ = write!(
                o,
                r##"      <div class="qe">{}</div>
    </div>
"##,
                md(Some(&q.erklaerung_md))
            );
        }
        o.push_str("  </div>\n");
    } else {
        o.push_str("  <p class=\"leer\">Noch keine Quizfragen.</p>\n");
    }

    o.push_str(
        r##"</section>

<!-- ===================== SPICK ===================== -->
<section class="view view-wide" id="v-spick" data-view="spick" hidden>
  <div class="hero">
    <div class="eyebrow">Zum Wiederholen</div>
    <h1>Spickzettel</h1>
    <p class="lead">Die wichtigsten Formeln, Definitionen und Regeln auf einer Seite.</p>
    <button type="button" class="btn ghost no-print" id="printBtn">Drucken</button>
  </div>
  <div class="spick">
"##,
    );
    if spick.is_empty() {
        o.push_str("    <p class=\"leer\">Noch nichts für den Spickzettel markiert.</p>\n");
    }
    for (t, bl) in &spick {
        let _ = write!(
            o,
            r##"    <section class="spick-t">
      <h2>{}</h2>
"##,
            mdi(Some(&t.titel))
        );
        let mut ctx = Kontext::neu(fach, &graphen, fotos, diagramme);
        for b in bl {
            o.push_str(&block(&mut ctx, b, false));
            o.push('\n');
        }
        o.push_str("    </section>\n");
    }
    o.push_str(
        r##"  </div>
</section>

<!--MATH-END-->
</main>

<nav class="tabbar" aria-label="Bereiche">
  <a href="#start" data-tab="start"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 11l8-6 8 6v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z"/></svg><span>Start</span></a>
  <a href="#lernen" data-tab="lernen"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h6a2 2 0 0 1 2 2v12a2 2 0 0 0-2-2H4zM20 5h-6a2 2 0 0 0-2 2v12a2 2 0 0 1 2-2h6z"/></svg><span>Lernen</span></a>
  <a href="#aufgaben" data-tab="aufgaben"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 4h8M6 8h12v12H6zM9 13l2 2 4-4"/></svg><span>Aufgaben</span></a>
  <a href="#karten" data-tab="karten"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4h11a1 1 0 0 1 1 1v13M4 7h11a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1z"/></svg><span>Karten</span></a>
  <a href="#quiz" data-tab="quiz"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14M12 17.2v.1"/></svg><span>Quiz</span></a>
  <a href="#spick" data-tab="spick"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7"/></svg><span>Spick</span></a>
</nav>

<script type="application/json" id="genutDaten">"##,
    );
    o.push_str(&daten_json);
    o.push_str("</script>\n");
    if hat_sql {
        let s = sqljs();
        if !s.is_empty() {
            let _ = write!(o, "<script>{s}</script>\n");
        }
    }
    let _ = write!(o, "<script>{SEITE_JS}</script>\n</body>\n</html>\n");
    o
}

/// Rendert die Seite und ersetzt die TeX-Stellen per `node/prerender.js` durch SVG.
pub fn rendern(
    doc: &Dokument,
    fotos: Option<&Path>,
    slug: &str,
    ziel: &Path,
    diagramme: Option<&Path>,
) -> anyhow::Result<RenderErgebnis> {
    let roh = html_bauen(doc, fotos, slug, diagramme);
    if let Some(eltern) = ziel.parent() {
        std::fs::create_dir_all(eltern)?;
    }
    let mut tmp = tempfile::Builder::new()
        .suffix(".html")
        .tempfile_in(ziel.parent().unwrap_or(Path::new(".")))?;
    {
        use std::io::Write;
        tmp.write_all(roh.as_bytes())?;
    }
    let tmp_pfad = tmp.path().to_path_buf();
    let mut cmd = std::process::Command::new(node_befehl());
    cmd.arg(wurzel().join("node").join("prerender.js"))
        .arg(&tmp_pfad)
        .arg(ziel)
        .current_dir(wurzel());
    let ergebnis = ausfuehren(&mut cmd, None, Duration::from_secs(300));
    drop(tmp);
    let ausgabe = match ergebnis {
        Ok(a) => a,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            anyhow::bail!(
                "node nicht gefunden – die Lernseite braucht Node.js zum Setzen der Formeln"
            )
        }
        Err(e) => return Err(e.into()),
    };
    if !ausgabe.status.success() {
        let stderr = ausgabe.stderr_text();
        let stderr: String = stderr
            .chars()
            .rev()
            .take(1500)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        anyhow::bail!("prerender.js fehlgeschlagen: {stderr}");
    }
    let bytes = std::fs::metadata(ziel).map(|m| m.len()).unwrap_or(0);
    Ok(RenderErgebnis {
        datei: ziel.to_string_lossy().into_owned(),
        bytes,
        warnung: bytes > super::GROESSE_WARNUNG,
        log: ausgabe.stdout_text().trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Dokument {
        serde_json::from_str(include_str!("../../tests/fixtures/integral/inhalt.json")).unwrap()
    }

    #[test]
    fn seite_hat_struktur_und_daten() {
        let html = html_bauen(&doc(), None, "integral", None);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains(r##"<html lang="de" data-profil="mathe_nw">"##));
        assert!(html.contains("<!--MATH-START-->"));
        assert!(html.contains("<!--MATH-END-->"));
        assert!(html.contains(r##"id="genutDaten""##));
        assert!(html.contains("Bestimmtes Integral"));
        assert!(html.contains("blk-text"));
        assert!(html.trim_end().ends_with("</html>"));
    }

    #[test]
    fn daten_json_ist_lesbar() {
        let html = html_bauen(&doc(), None, "integral", None);
        let start = html.find(r##"id="genutDaten">"##).unwrap() + r##"id="genutDaten">"##.len();
        let ende = html[start..].find("</script>").unwrap() + start;
        let daten: serde_json::Value = serde_json::from_str(&html[start..ende]).unwrap();
        assert_eq!(daten["slug"], "integral");
        assert_eq!(daten["themen"].as_array().unwrap().len(), 2);
        assert!(daten["quiz"].is_array());
    }
}
