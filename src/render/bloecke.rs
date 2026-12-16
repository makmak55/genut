//! Makros für Inhaltsblöcke, Badges und Graphen.

use super::{
    ausschnitt_base64, diagramm, esc, esc_attr, klima::klima, klima::zahl, luecken, md, mdi,
    sql_tabelle, tex, Diagramm, GraphDaten,
};
use crate::faecher::Fach;
use crate::schema::{
    BildBlock, Block, DiagrammBlock, KlimadiagrammBlock, Pruefung, PruefungStatus, Quelle,
    SqlBlock, StrukturBlock,
};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// Alles, was Blöcke beim Rendern brauchen.
pub struct Kontext<'a> {
    pub fach: &'a Fach,
    pub graphen: &'a HashMap<String, GraphDaten>,
    pub fotos: Option<&'a Path>,
    pub diagramme: Option<&'a Path>,
    bilder: HashMap<String, String>,
}

impl<'a> Kontext<'a> {
    pub fn neu(
        fach: &'a Fach,
        graphen: &'a HashMap<String, GraphDaten>,
        fotos: Option<&'a Path>,
        diagramme: Option<&'a Path>,
    ) -> Self {
        Self {
            fach,
            graphen,
            fotos,
            diagramme,
            bilder: HashMap::new(),
        }
    }

    fn bild(&mut self, b: &BildBlock) -> String {
        if !self.bilder.contains_key(&b.id) {
            let uri = match self.fotos {
                Some(fotos) => {
                    let pfad = fotos.join(&b.foto);
                    if pfad.exists() {
                        ausschnitt_base64(&pfad, &b.bbox, 1200)
                    } else {
                        String::new()
                    }
                }
                None => String::new(),
            };
            self.bilder.insert(b.id.clone(), uri);
        }
        self.bilder.get(&b.id).cloned().unwrap_or_default()
    }

    fn diagramm(&self, b: &DiagrammBlock) -> Diagramm {
        diagramm(self.diagramme, &b.mermaid)
    }
}

pub fn badges(quelle: Quelle, pruefung: Option<&Pruefung>, ok_zeigen: bool) -> String {
    let mut out = String::new();
    if quelle == Quelle::Ki {
        out.push_str(r#"<span class="badge ki" title="Von der KI ergänzt">KI</span>"#);
    }
    if let Some(p) = pruefung {
        if p.status == PruefungStatus::Ok && ok_zeigen {
            out.push_str(
                r#"<span class="badge ok" title="Maschinell nachgerechnet">✓ geprüft</span>"#,
            );
        }
        if p.status == PruefungStatus::NichtPruefbar {
            let _ = write!(
                out,
                r#"<span class="badge warn" title="{}">⚠ ungeprüft</span>"#,
                esc_attr(&p.meldungen.join(" · "))
            );
        }
    }
    out
}

pub fn fehlerbox(pruefung: Option<&Pruefung>, fach: &Fach) -> String {
    let Some(p) = pruefung else {
        return String::new();
    };
    if p.status != PruefungStatus::Fehler {
        return String::new();
    }
    let tat = if fach.profil == "mathe_nw" {
        "nachrechnen"
    } else {
        "kontrollieren"
    };
    let mut out = format!(
        r#"<details class="fehlerbox">
  <summary>⚠ Konnte nicht bestätigt werden – bitte selbst {tat}</summary>
  <ul>"#
    );
    for m in &p.meldungen {
        let _ = write!(out, "<li>{}</li>", esc(m));
    }
    out.push_str("</ul>\n</details>\n");
    out
}

fn graph_html(kontext: &Kontext, id: &str, graph: &crate::schema::Graph) -> String {
    if !kontext.graphen.contains_key(id) {
        return r#"<p class="plot-fehlt">Der Graph konnte nicht geprüft werden und wird deshalb nicht angezeigt.</p>"#.to_string();
    }
    let mut out = format!(
        r#"<div class="plot" data-graph="{id}">
  <div class="plot-canvas"><canvas width="640" height="400" role="img" aria-label="Funktionsgraph"#,
    );
    for f in &graph.funktionen {
        let _ = write!(
            out,
            " {}",
            esc(if f.label.is_empty() {
                &f.ausdruck
            } else {
                &f.label
            })
        );
    }
    out.push_str(
        r#""></canvas></div>
  <div class="plot-legend">"#,
    );
    for (i, f) in graph.funktionen.iter().enumerate() {
        let label = if f.label.is_empty() {
            format!("f{}", i + 1)
        } else {
            f.label.clone()
        };
        let _ = write!(
            out,
            r#"<span class="lg" style="--c:var(--plot-{})">{}</span>"#,
            i % 4 + 1,
            esc(&label)
        );
    }
    out.push_str("</div>\n");
    if !graph.parameter.is_empty() {
        out.push_str(
            r#"  <div class="sliders">
"#,
        );
        for p in &graph.parameter {
            let _ = write!(
                out,
                r#"    <label class="slider">
      <span class="sl-top"><span class="sl-name">{} = <output>{}</output></span>"#,
                esc(&p.name),
                p.start
            );
            if !p.bedeutung.is_empty() {
                let _ = write!(out, r#"<span class="sl-bed">{}</span>"#, esc(&p.bedeutung));
            }
            let _ = write!(
                out,
                r#"</span>
      <input type="range" min="{}" max="{}" step="{}" value="{}" data-p="{}">
    </label>
"#,
                p.min,
                p.max,
                p.schritt,
                p.start,
                esc_attr(&p.name)
            );
        }
        out.push_str("  </div>\n");
    }
    out.push_str("</div>");
    out
}

fn struktur_html(b: &StrukturBlock) -> (Vec<(String, String)>, Option<String>) {
    // Zeichnen von Strukturformeln fehlt noch; Formel und Kurzschreibweise werden trotzdem gezeigt.
    let bilder = Vec::new();
    let fehler = Some(format!(
        "Strukturformeln werden in dieser Version noch nicht gezeichnet (SMILES {}).",
        b.smiles
    ));
    (bilder, fehler)
}

pub fn block(kontext: &mut Kontext, b: &Block, anker: bool) -> String {
    let mut out = String::new();
    let id = b.id();
    let _ = write!(out, r#"<div class="blk blk-{}""#, b.typ());
    if anker {
        let _ = write!(out, r#" id="el-{id}""#);
    }
    let _ = write!(out, r#" data-el="{id}">"#);
    out.push('\n');
    out.push_str(&fehlerbox(b.pruefung_ref(), kontext.fach));

    match b {
        Block::Text(x) => {
            if x.quelle == Quelle::Ki {
                let _ = write!(
                    out,
                    r#"<div class="blk-meta">{}</div>"#,
                    badges(x.quelle, x.pruefung.as_ref(), false)
                );
            }
            let _ = write!(out, r#"<div class="prose">{}</div>"#, md(Some(&x.md)));
        }
        Block::Definition(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-def">
  <div class="box-k"><span>Definition</span>{}</div>
  <p class="def-t">{}</p>
  <div class="prose">{}</div>
</div>"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                mdi(Some(&x.begriff)),
                md(Some(&x.md))
            );
        }
        Block::Regel(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-regel">
  <div class="box-k"><span>Regel</span>{}</div>
  <h3 class="box-t">{}</h3>
  <div class="prose">{}</div>"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                mdi(Some(&x.titel)),
                md(Some(&x.md))
            );
            if !x.beispiele.is_empty() {
                out.push_str(
                    r#"  <div class="beispiele"><div class="eyebrow">Beispiele</div><ul>"#,
                );
                for beispiel in &x.beispiele {
                    let _ = write!(out, "<li>{}</li>", mdi(Some(beispiel)));
                }
                out.push_str("</ul></div>\n");
            }
            out.push_str("</div>");
        }
        Block::Formel(x) => {
            out.push_str(
                r#"<figure class="formel">
  <div class="box-k">"#,
            );
            if let Some(titel) = &x.titel {
                let _ = write!(out, r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)));
            }
            out.push_str(&badges(x.quelle, x.pruefung.as_ref(), true));
            let _ = write!(
                out,
                "</div>\n  <div class=\"math-d\">\\[{}\\]</div>\n",
                tex(Some(&x.tex))
            );
            if !x.variablen.is_empty() {
                out.push_str(r#"  <dl class="vars">"#);
                for v in &x.variablen {
                    let _ = write!(
                        out,
                        r#"<div><dt>\({}\)</dt><dd>{}</dd></div>"#,
                        tex(Some(&v.name)),
                        mdi(Some(&v.bedeutung))
                    );
                }
                out.push_str("</dl>\n");
            }
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"  <figcaption class="prose">{}</figcaption>"#,
                    md(Some(erklaerung))
                );
                out.push('\n');
            }
            if let Some(graph) = &x.graph {
                out.push_str(&graph_html(kontext, &x.id, graph));
                out.push('\n');
            }
            out.push_str("</figure>");
        }
        Block::Graph(x) => {
            out.push_str(
                r#"<figure class="graph-blk">
  <div class="box-k">"#,
            );
            if let Some(titel) = &x.titel {
                let _ = write!(out, r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)));
            }
            out.push_str(&badges(x.quelle, x.pruefung.as_ref(), true));
            out.push_str("</div>\n");
            out.push_str(&graph_html(kontext, &x.id, &x.graph));
            out.push('\n');
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"<figcaption class="prose">{}</figcaption>"#,
                    md(Some(erklaerung))
                );
                out.push('\n');
            }
            out.push_str("</figure>");
        }
        Block::Tabelle(x) => {
            if x.titel.is_some() || x.quelle == Quelle::Ki {
                out.push_str(r#"<div class="box-k">"#);
                if let Some(titel) = &x.titel {
                    let _ = write!(out, r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)));
                }
                out.push_str(&badges(x.quelle, x.pruefung.as_ref(), false));
                out.push_str("</div>\n");
            }
            out.push_str(
                r#"<div class="tbl-wrap" tabindex="0"><table>
    <thead><tr>"#,
            );
            for k in &x.kopf {
                let _ = write!(out, "<th>{}</th>", mdi(Some(k)));
            }
            out.push_str("</tr></thead>\n    <tbody>");
            for z in &x.zeilen {
                out.push_str("<tr>");
                for c in z {
                    let _ = write!(out, "<td>{}</td>", mdi(Some(c)));
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody>\n  </table></div>");
        }
        Block::Bild(x) => {
            let src = kontext.bild(x);
            let _ = write!(
                out,
                r#"<figure class="bild">
    "#
            );
            if src.is_empty() {
                let _ = write!(
                    out,
                    r#"<div class="bild-fehlt">Bild fehlt: {}</div>"#,
                    esc(&x.alt)
                );
            } else {
                let _ = write!(
                    out,
                    r#"<img src="{src}" alt="{}" loading="lazy">"#,
                    esc_attr(&x.alt)
                );
            }
            let untertitel = match &x.beschriftung {
                Some(b) => mdi(Some(b)),
                None => esc(&x.alt),
            };
            let foto_art = if regex::Regex::new(r".*-b[0-9]+\.jpg$")
                .unwrap()
                .is_match(&x.foto)
            {
                "Bild aus der Datei"
            } else {
                "Ausschnitt vom Foto"
            };
            let _ = write!(
                out,
                r#"
    <figcaption>{untertitel} <span class="badge foto">{foto_art}</span></figcaption>
  </figure>"#
            );
        }
        Block::Hinweis(x) => {
            use crate::schema::HinweisArt;
            let (art, titel) = match x.art {
                HinweisArt::Tipp => ("tipp", "Tipp"),
                HinweisArt::Falle => ("falle", "Typischer Fehler"),
            };
            let _ = write!(
                out,
                r#"<div class="box box-{art}">
  <div class="box-k"><span>{titel}</span>{}</div>
  <div class="prose">{}</div>
</div>"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                md(Some(&x.md))
            );
        }
        Block::Code(x) => {
            let _ = write!(out, r#"<div class="code""#);
            if !x.erklaerungen.is_empty() {
                out.push_str(" data-zeilen-code");
            }
            let _ = write!(
                out,
                r#">
  <div class="code-h"><span>{}</span>{}<button type="button" class="btn-mini" data-copy>Kopieren</button></div>
  "#,
                esc(&x.sprache),
                badges(x.quelle, x.pruefung.as_ref(), false)
            );
            if !x.erklaerungen.is_empty() {
                out.push_str("<pre><code>");
                for (i, z) in x.code.split('\n').enumerate() {
                    let _ = write!(
                        out,
                        r#"<span class="cl" data-l="{}">{}
</span>"#,
                        i + 1,
                        esc(z)
                    );
                }
                out.push_str("</code></pre>");
            } else {
                let _ = write!(out, "<pre><code>{}</code></pre>", esc(&x.code));
            }
            out.push_str("\n  </div>\n  ");
            if !x.erklaerungen.is_empty() {
                out.push_str(r#"<ol class="code-erkl">"#);
                for e in &x.erklaerungen {
                    let _ = write!(
                        out,
                        r#"<li tabindex="0" data-zeilen="{}"><span class="zn">Z. {}</span><div class="prose">{}</div></li>"#,
                        esc_attr(&e.zeilen),
                        esc(&e.zeilen.replace('-', "–")),
                        mdi(Some(&e.md))
                    );
                }
                out.push_str("</ol>\n  ");
            }
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(out, r#"<div class="prose">{}</div>"#, md(Some(erklaerung)));
            }
        }
        Block::Befehl(x) => {
            let titel = match &x.kontext {
                Some(k) => mdi(Some(k)),
                None => "Befehl".to_string(),
            };
            let _ = write!(
                out,
                r#"<div class="cmd">
  <div class="code-h"><span>{titel}</span>{}<button type="button" class="btn-mini" data-copy>Kopieren</button></div>
  <pre><code>{}</code></pre>
  <div class="prose">{}</div>
</div>"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                esc(&x.befehl),
                md(Some(&x.erklaerung_md))
            );
        }
        Block::Vokabel(x) => {
            let _ = write!(
                out,
                r#"<div class="vok"><span class="vok-w">{}</span><span class="vok-u">{}</span>{}"#,
                esc(&x.wort),
                esc(&x.uebersetzung),
                badges(x.quelle, x.pruefung.as_ref(), false)
            );
            if let Some(beispiel) = &x.beispiel {
                let _ = write!(out, r#"<span class="vok-b">{}</span>"#, mdi(Some(beispiel)));
            }
            out.push_str("</div>");
        }
        Block::Reaktion(x) => {
            let _ = write!(
                out,
                r#"<figure class="formel reaktion">
  <div class="box-k">{}<span class="formel-t">Reaktionsgleichung</span>{}</div>
  <div class="math-d">\[\ce{{{}}}\]</div>"#,
                if let Some(titel) = &x.titel {
                    format!(r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)))
                } else {
                    String::new()
                },
                badges(x.quelle, x.pruefung.as_ref(), true),
                tex(Some(&x.gleichung))
            );
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"  <figcaption class="prose">{}</figcaption>"#,
                    md(Some(erklaerung))
                );
                out.push('\n');
            }
            out.push_str("</figure>");
        }
        Block::Struktur(x) => {
            let (bilder, fehler) = struktur_html(x);
            let _ = write!(
                out,
                r#"<figure class="formel struktur">
  <div class="box-k"><span class="formel-t">{}</span>{}</div>"#,
                mdi(Some(&x.name)),
                badges(x.quelle, x.pruefung.as_ref(), true)
            );
            if bilder.is_empty() {
                let _ = write!(
                    out,
                    r#"  <p class="plot-fehlt">Strukturformel kann nicht gezeichnet werden: {}</p>"#,
                    esc(fehler.as_deref().unwrap_or(""))
                );
            } else {
                out.push_str(r#"  <div class="struktur-bilder">"#);
                for (label, svg) in bilder {
                    let _ = write!(
                        out,
                        r#"<div class="struktur-bild"><div class="struktur-z">{svg}</div><span class="struktur-l">{label}</span></div>"#
                    );
                }
                out.push_str("</div>\n");
            }
            let _ = write!(
                out,
                r#"  <dl class="struktur-f">
    <div><dt>Summenformel</dt><dd>\(\ce{{{}}}\)</dd></div>"#,
                tex(Some(&x.summenformel))
            );
            if let Some(halb) = &x.halbstruktur {
                let _ = write!(
                    out,
                    r#"    <div><dt>Halbstrukturformel</dt><dd>\(\ce{{{}}}\)</dd></div>"#,
                    tex(Some(halb))
                );
            }
            out.push_str("  </dl>\n");
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"  <figcaption class="prose">{}</figcaption>"#,
                    md(Some(erklaerung))
                );
                out.push('\n');
            }
            out.push_str("</figure>");
        }
        Block::Sql(x) => out.push_str(&sql_html(kontext, x, anker)),
        Block::Subnetzrechner(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-regel subnetz" data-subnetz>
  <div class="box-k"><span>Subnetz-Rechner</span>{}{}</div>
  <label class="sn-feld">Adresse mit Präfix (IPv4 oder IPv6)<input class="sn-in" type="text" value="{}" spellcheck="false" autocapitalize="off" autocomplete="off"></label>
  <p class="sn-fehler" aria-live="polite"></p>
  <table class="sn-out"><tbody></tbody></table>"#,
                if let Some(titel) = &x.titel {
                    format!(r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)))
                } else {
                    String::new()
                },
                badges(x.quelle, x.pruefung.as_ref(), false),
                esc_attr(&x.start)
            );
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"  <div class="prose">{}</div>"#,
                    md(Some(erklaerung))
                );
            }
            out.push_str("\n</div>");
        }
        Block::Lueckentext(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-regel lt" data-lueckentext>
  <div class="box-k"><span>Übung</span>{} {}</div>"#,
                if x.titel.as_deref().map(str::to_lowercase).as_deref() != Some("übung") {
                    x.titel
                        .as_deref()
                        .map(|t| format!(r#"<span class="formel-t">{}</span>"#, mdi(Some(t))))
                        .unwrap_or_default()
                } else {
                    String::new()
                },
                badges(x.quelle, x.pruefung.as_ref(), false),
            );
            if let Some(anweisung) = &x.anweisung_md {
                let _ = write!(
                    out,
                    r#"  <div class="prose lt-anw">{}</div>"#,
                    md(Some(anweisung))
                );
            }
            let _ = write!(
                out,
                r#"  <div class="prose">{}</div>
  <div class="lt-ctl">
    <button type="button" class="btn primary" data-lt-pruefen>Prüfen</button>
    <button type="button" class="btn ghost" data-lt-zeigen>Lösungen zeigen</button>
    <button type="button" class="btn ghost" data-lt-reset>Zurücksetzen</button>
    <span class="lt-stand" aria-live="polite"></span>
  </div>
</div>"#,
                luecken(Some(&x.text))
            );
        }
        Block::Textsorte(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-def">
  <div class="box-k"><span>Textsorte</span>{}</div>
  <h3 class="box-t">{}</h3>"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                mdi(Some(&x.name))
            );
            if let Some(zweck) = &x.zweck_md {
                let _ = write!(out, r#"  <div class="prose">{}</div>"#, md(Some(zweck)));
            }
            out.push_str(r#"  <div class="ts-teil"><h4>Aufbau</h4><ol>"#);
            for eintrag in &x.aufbau {
                let _ = write!(out, "<li>{}</li>", mdi(Some(eintrag)));
            }
            out.push_str("</ol></div>\n");
            if !x.merkmale.is_empty() {
                out.push_str(r#"  <div class="ts-teil"><h4>Merkmale</h4><ul>"#);
                for m in &x.merkmale {
                    let _ = write!(out, "<li>{}</li>", mdi(Some(m)));
                }
                out.push_str("</ul></div>\n");
            }
            if !x.formulierungen.is_empty() {
                out.push_str(
                    r#"  <div class="ts-teil"><h4>Formulierungen</h4><ul class="phrasen">"#,
                );
                for f in &x.formulierungen {
                    let _ = write!(out, "<li>{}</li>", mdi(Some(f)));
                }
                out.push_str("</ul></div>\n");
            }
            if let Some(beispiel) = &x.beispiel_md {
                let _ = write!(
                    out,
                    r#"  <details class="ts-teil"><summary><b>Beispiel</b></summary><div class="prose">{}</div></details>"#,
                    md(Some(beispiel))
                );
                out.push('\n');
            }
            out.push_str("</div>");
        }
        Block::Werk(x) => {
            let _ = write!(
                out,
                r#"<div class="box box-regel werk">
  <div class="box-k"><span>Werk</span>{}</div>
  <p class="werk-t">{}</p>
  <p class="werk-m">{}"#,
                badges(x.quelle, x.pruefung.as_ref(), false),
                esc(&x.titel),
                esc(&x.autor)
            );
            for zusatz in [&x.jahr, &x.epoche, &x.gattung].into_iter().flatten() {
                let _ = write!(out, " · {}", esc(zusatz));
            }
            let _ = write!(
                out,
                "</p>\n  <div class=\"prose\">{}</div>\n",
                md(Some(&x.inhalt_md))
            );
            if !x.motive.is_empty() {
                out.push_str(r#"  <div class="motive">"#);
                for m in &x.motive {
                    let _ = write!(out, "<span>{}</span>", esc(m));
                }
                out.push_str("</div>\n");
            }
            if let Some(zitat) = &x.zitat {
                let _ = write!(out, "  <blockquote>{}</blockquote>\n", mdi(Some(zitat)));
            }
            out.push_str("</div>");
        }
        Block::Zeitleiste(x) => {
            out.push_str(r#"<div class="zeitleiste">"#);
            if x.titel.is_some() || x.quelle == Quelle::Ki {
                out.push_str(r#"<div class="box-k">"#);
                if let Some(titel) = &x.titel {
                    let _ = write!(out, r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)));
                }
                out.push_str(&badges(x.quelle, x.pruefung.as_ref(), false));
                out.push_str("</div>");
            }
            out.push_str(r#"<ol class="zeit">"#);
            for e in &x.eintraege {
                let _ = write!(
                    out,
                    r#"<li><span class="z-zeit">{}</span><div class="z-b"><b>{}</b>"#,
                    esc(&e.zeit),
                    mdi(Some(&e.titel))
                );
                if let Some(md_text) = &e.md {
                    let _ = write!(out, r#"<div class="prose">{}</div>"#, md(Some(md_text)));
                }
                out.push_str("</div></li>");
            }
            out.push_str("</ol></div>");
        }
        Block::Klimadiagramm(x) => out.push_str(&klima_html(x)),
        Block::Diagramm(x) => {
            let d = kontext.diagramm(x);
            let _ = write!(
                out,
                r#"<figure class="formel diagramm">
  <div class="box-k">{} {}</div>"#,
                if let Some(titel) = &x.titel {
                    format!(r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)))
                } else {
                    r#"<span class="formel-t">Diagramm</span>"#.to_string()
                },
                badges(x.quelle, x.pruefung.as_ref(), false)
            );
            if let Some(hell) = &d.hell {
                let _ = write!(
                    out,
                    r#"  <div class="dg-svg dg-hell">{hell}</div><div class="dg-svg dg-dunkel">{}</div>"#,
                    d.dunkel.as_ref().unwrap_or(hell)
                );
            } else {
                let _ = write!(
                    out,
                    r#"  <pre class="dg-quelle"><code>{}</code></pre><p class="dg-hinweis">{}</p>"#,
                    esc(&x.mermaid),
                    match &d.fehler {
                        Some(f) => format!("Das Diagramm konnte nicht gezeichnet werden: {}", esc(f)),
                        None => "Das Diagramm wird gezeichnet, sobald die Seite einmal in der Vorschau des Tools geöffnet wurde.".to_string(),
                    }
                );
            }
            if let Some(erklaerung) = &x.erklaerung_md {
                let _ = write!(
                    out,
                    r#"  <figcaption class="prose">{}</figcaption>"#,
                    md(Some(erklaerung))
                );
            }
            out.push_str("\n</figure>");
        }
    }
    out.push_str("\n</div>");
    out
}

fn sql_html(kontext: &Kontext, x: &SqlBlock, anker: bool) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        r#"<div class="box box-regel sqlb" data-sql>
  <div class="box-k"><span>{}</span>"#,
        if x.aufgabe_md.is_some() {
            "SQL-Übung"
        } else {
            "SQL"
        }
    );
    if let Some(titel) = &x.titel {
        let _ = write!(out, r#"<span class="formel-t">{}</span>"#, mdi(Some(titel)));
    }
    out.push_str(&badges(x.quelle, x.pruefung.as_ref(), true));
    out.push_str("</div>\n  ");
    if let Some(aufgabe) = &x.aufgabe_md {
        let _ = write!(out, r#"<div class="prose">{}</div>"#, md(Some(aufgabe)));
        out.push('\n');
    }
    let _ = write!(
        out,
        r#"  <details class="sql-schema"><summary>Beispieldaten (Tabellen)</summary><pre><code class="sql-schema-code">{}</code></pre></details>
  <label class="sr" for="sql-{}{}">SQL-Abfrage</label>
  <textarea class="sql-ed" id="sql-{}{}" spellcheck="false" autocapitalize="off" autocomplete="off" rows="{}""#,
        esc(&x.schema_sql),
        esc_attr(&x.id),
        if anker { "" } else { "-s" },
        esc_attr(&x.id),
        if anker { "" } else { "-s" },
        (x.abfrage.matches('\n').count() + 2).max(3)
    );
    if x.aufgabe_md.is_some() {
        let _ = write!(
            out,
            r#" placeholder="Deine Abfrage …" data-loesung="{}""#,
            esc_attr(&x.abfrage)
        );
    }
    out.push('>');
    if x.aufgabe_md.is_none() {
        out.push_str(&esc(&x.abfrage));
    }
    out.push_str(
        r#"</textarea>
  <div class="sql-ctl">
    <button type="button" class="btn primary" data-sql-run>Ausführen</button>"#,
    );
    if x.aufgabe_md.is_some() {
        out.push_str(r#"<button type="button" class="btn ghost" data-sql-loesung>Musterlösung zeigen</button>"#);
    }
    out.push_str(
        r#"<button type="button" class="btn ghost" data-sql-reset>Zurücksetzen</button>
    <span class="sql-status" aria-live="polite"></span>
  </div>
  <div class="sql-out" data-sql-out>"#,
    );
    if x.aufgabe_md.is_none() {
        out.push_str(&sql_tabelle(x.ergebnis.as_ref()));
    }
    out.push_str("</div>\n  ");
    if x.aufgabe_md.is_some() {
        if let Some(e) = &x.ergebnis {
            if e.fehler.is_none() {
                let _ = write!(
                    out,
                    r#"<details class="sql-schema"><summary>Erwartetes Ergebnis</summary>{}</details>"#,
                    sql_tabelle(Some(e))
                );
                out.push('\n');
            }
        }
    }
    let _ = kontext;
    if let Some(erklaerung) = &x.erklaerung_md {
        let _ = write!(
            out,
            r#"  <div class="prose">{}</div>"#,
            md(Some(erklaerung))
        );
    }
    out.push_str("\n</div>");
    out
}

fn klima_html(b: &KlimadiagrammBlock) -> String {
    let k = klima(b);
    let mut out = format!(
        r#"<figure class="formel klima">
  <div class="box-k"><span class="formel-t">Klimadiagramm {}</span>{}</div>
  <div class="k-meta">"#,
        esc(&b.ort),
        badges(b.quelle, b.pruefung.as_ref(), false)
    );
    if let Some(lage) = &b.lage {
        let _ = write!(out, "<span>{}</span>", esc(lage));
    }
    if let Some(klima) = &b.klima {
        let _ = write!(out, "<span>{}</span>", esc(klima));
    }
    let _ = write!(
        out,
        r#"<span>Jahresmittel <b>{} °C</b></span><span>Jahresniederschlag <b>{} mm</b></span></div>
  {}
  <div class="plot-legend"><span class="lg" style="--c:var(--err)">Temperatur (°C)</span><span class="lg lg-balken" style="--c:var(--plot-2)">Niederschlag (mm)</span></div>
  <details class="klima-t"><summary>Werte als Tabelle</summary><div class="tbl-wrap"><table><thead><tr><th></th>"#,
        k.mittel, k.summe, k.svg
    );
    for m in super::klima::MONATE_LANG {
        let _ = write!(out, "<th>{m}</th>");
    }
    out.push_str(
        r#"</tr></thead>
      <tbody><tr><th class="k-temp">°C</th>"#,
    );
    for v in &b.temperatur {
        let _ = write!(out, "<td>{}</td>", zahl(*v));
    }
    out.push_str(r#"</tr><tr><th class="k-ns">mm</th>"#);
    for v in &b.niederschlag {
        let _ = write!(out, "<td>{}</td>", zahl(*v));
    }
    out.push_str("</tr></tbody></table></div></details>\n  ");
    if let Some(erklaerung) = &b.erklaerung_md {
        let _ = write!(
            out,
            r#"<figcaption class="prose">{}</figcaption>"#,
            md(Some(erklaerung))
        );
    }
    out.push_str("\n</figure>");
    out
}
