//! Klimadiagramm nach Walter/Lieth als SVG.

use crate::schema::KlimadiagrammBlock;

pub const MONATE: [&str; 12] = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
pub const MONATE_LANG: [&str; 12] = [
    "Jän", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
];

pub fn zahl(v: f64) -> String {
    if v.fract() == 0.0 {
        return format!("{v:.0}");
    }
    format!("{v:.1}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

pub struct Klima {
    pub svg: String,
    pub mittel: String,
    pub summe: String,
}

/// 10 °C entsprechen 20 mm, 0 °C und 0 mm auf einer Linie.
/// x-Koordinaten in Prozent, y in Pixeln: Das Diagramm wird nur breiter, die Schrift bleibt lesbar.
pub fn klima(b: &KlimadiagrammBlock) -> Klima {
    let mut t = b.temperatur.clone();
    t.resize(12, 0.0);
    let mut n = b.niederschlag.clone();
    n.resize(12, 0.0);
    const H: f64 = 260.0;
    const O: f64 = 24.0;
    const U: f64 = 24.0;
    const XL: f64 = 11.0;
    const XR: f64 = 89.0;
    let tmin = 0.0f64.min((t.iter().cloned().fold(f64::INFINITY, f64::min) / 10.0).floor() * 10.0);
    let nmax = n
        .iter()
        .cloned()
        .fold(0.0, f64::max)
        .max(2.0 * t.iter().cloned().fold(0.0, f64::max).max(10.0));
    let tmax = 10.0f64.max((nmax / 20.0).ceil() * 10.0);
    let ih = H - O - U;
    let y = |t: f64| O + (tmax - t) / (tmax - tmin) * ih;
    let x = |i: usize| XL + (i as f64 + 0.5) * (XR - XL) / 12.0;

    let mut teile = vec![format!(
        r#"<svg width="100%" height="{H:.0}" role="img" aria-label="Klimadiagramm {}: Temperatur und Niederschlag je Monat" style="font-family:var(--sans);font-size:12px">"#,
        crate::render::esc(&b.ort)
    )];
    let mut marke = tmin;
    while marke <= tmax {
        let yy = y(marke);
        teile.push(format!(
            r#"<line x1="{XL}%" x2="{XR}%" y1="{yy:.1}" y2="{yy:.1}" style="stroke:var(--plot-grid)" stroke-width="{}"/>"#,
            if marke == 0.0 { 1.5 } else { 1.0 }
        ));
        teile.push(format!(
            r#"<text x="{:.1}%" y="{:.1}" text-anchor="end" style="fill:var(--err)">{}</text>"#,
            XL - 1.5,
            yy + 4.0,
            marke as i64
        ));
        if marke >= 0.0 {
            teile.push(format!(
                r#"<text x="{:.1}%" y="{:.1}" style="fill:var(--plot-2)">{}</text>"#,
                XR + 1.5,
                yy + 4.0,
                (2.0 * marke) as i64
            ));
        }
        marke += 10.0;
    }
    teile.push(format!(
        r#"<text x="{:.1}%" y="11" text-anchor="end" font-weight="600" style="fill:var(--err)">°C</text>"#,
        XL - 1.5
    ));
    teile.push(format!(
        r#"<text x="{:.1}%" y="11" font-weight="600" style="fill:var(--plot-2)">mm</text>"#,
        XR + 1.5
    ));
    let bw = (XR - XL) / 12.0 * 0.62;
    for (i, wert) in n.iter().enumerate() {
        let y0 = y(0.0);
        let y1 = y(wert / 2.0);
        teile.push(format!(
            r#"<rect x="{:.2}%" y="{y1:.1}" width="{bw:.2}%" height="{:.1}" rx="2" fill-opacity=".75" style="fill:var(--plot-2)"><title>{}: {} mm</title></rect>"#,
            x(i) - bw / 2.0,
            (y0 - y1).max(0.0),
            MONATE[i],
            zahl(*wert)
        ));
    }
    for i in 0..11 {
        teile.push(format!(
            r#"<line x1="{:.2}%" y1="{:.1}" x2="{:.2}%" y2="{:.1}" stroke-width="2.5" stroke-linecap="round" style="stroke:var(--err)"/>"#,
            x(i),
            y(t[i]),
            x(i + 1),
            y(t[i + 1])
        ));
    }
    for (i, wert) in t.iter().enumerate() {
        teile.push(format!(
            r#"<circle cx="{:.2}%" cy="{:.1}" r="3.5" style="fill:var(--err)"><title>{}: {} °C</title></circle>"#,
            x(i),
            y(*wert),
            MONATE[i],
            zahl(*wert)
        ));
    }
    for (i, m) in MONATE.iter().enumerate() {
        teile.push(format!(
            r#"<text x="{:.2}%" y="{}" text-anchor="middle" style="fill:var(--muted)">{m}</text>"#,
            x(i),
            H - 7.0
        ));
    }
    teile.push("</svg>".to_string());
    let mittel = ((t.iter().sum::<f64>() / 12.0) * 10.0).round() / 10.0;
    Klima {
        svg: teile.concat(),
        mittel: zahl(mittel),
        summe: zahl(n.iter().sum::<f64>().round()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Block;

    fn block() -> KlimadiagrammBlock {
        let b: Block = serde_json::from_str(
            r#"{"typ":"klimadiagramm","quelle":"ki","ort":"Wien",
                "temperatur":[0,1,5,10,15,19,21,20,16,10,5,1],
                "niederschlag":[40,40,50,50,70,70,70,70,60,50,50,40]}"#,
        )
        .unwrap();
        match b {
            Block::Klimadiagramm(k) => k,
            _ => unreachable!(),
        }
    }

    #[test]
    fn zahlen_format() {
        assert_eq!(zahl(12.0), "12");
        assert_eq!(zahl(12.5), "12,5");
        assert_eq!(zahl(-3.25), "-3,2");
    }

    #[test]
    fn svg_und_werte() {
        let k = klima(&block());
        assert!(k.svg.starts_with("<svg"));
        assert!(k.svg.ends_with("</svg>"));
        assert!(k.svg.contains("Klimadiagramm Wien"));
        assert_eq!(k.summe, "660");
        assert_eq!(k.mittel, "10,3");
        assert!(k.svg.contains("J: 40 mm"));
    }
}
