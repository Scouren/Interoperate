//! The symbol of a master that stayed on the host. Of such a master `SfyExport ?pins t` dumps
//! where its pins are and nothing else ([`is_outline`]); [`sketch`] draws a device around them,
//! chosen by its terminals' names and its own (a MOSFET, a bipolar, a resistor, a capacitor, an
//! inductor, a diode, else a box), and declares the params its instances set. So the wires of a
//! design meet its kit's devices, and they read as what they are, with nothing of the kit but
//! names.

use super::*;

/// The params shown beside a device, in this order, when an instance sets them.
const SHOWN: [&str; 9] = ["w", "l", "nf", "fingers", "m", "r", "c", "area", "value"];
/// Terminals no two-terminal device is drawn between.
const BULK: [&str; 8] = ["b", "bulk", "sub", "psub", "bn", "gnd", "nw", "body"];

/// A reference cell of which the dump has only the pins.
pub(super) fn is_outline(c: &DCell) -> bool {
    !c.design
        && c.cdf.is_none()
        && c.symbol()
            .is_some_and(|s| !s.pinfigs.is_empty() && s.shapes.is_empty() && s.labels.is_empty())
}

/// Draws every outline of `d` but the supply symbols (they become labels) and returns their
/// names, `lib/cell`. One the project has a cell
/// for leaves the dump: its instances use that cell.
// ponytail: also a sketch of an earlier import, which so keeps the pins it had; delete the file
// when the kit moved them.
pub(super) fn sketch(d: &mut Dump, existing: &Files, opts: &ImportOptions) -> BTreeSet<String> {
    let libs = libs_of(existing, opts);
    d.cells.retain(|c| {
        let slib = slib_of(&c.lib, opts);
        let dir = libs.get(&slib).unwrap_or(&slib);
        !is_outline(c)
            || !["shcomp", "shprim"]
                .iter()
                .any(|e| existing.contains_key(&cell_path(dir, &c.name, e)))
    });
    // Outline → what its instances set: the string properties, the nets of its inherited pins.
    type Set = (BTreeSet<String>, BTreeMap<String, String>);
    let mut set: BTreeMap<(String, String), Set> = d
        .cells
        .iter()
        .filter(|c| is_outline(c) && !c.is_global_symbol() && !consumed(&c.lib, &c.name))
        .map(|c| ((c.lib.clone(), c.name.clone()), Set::default()))
        .collect();
    for cv in d.cells.iter().flat_map(|c| &c.cvs) {
        let of: BTreeMap<u32, (String, String)> = cv
            .insts
            .iter()
            .map(|i| (i.r, (i.lib.clone(), i.cell.clone())))
            .filter(|(_, k)| set.contains_key(k))
            .collect();
        for p in &cv.props {
            let Some(s) = of.get(&p.r).and_then(|k| set.get_mut(k)) else {
                continue;
            };
            match p.ty.as_str() {
                "string" if p.name != "nlAction" && !p.name.starts_with("schemify") => {
                    s.0.insert(p.name.clone());
                }
                "netSet" => {
                    s.1.entry(p.name.to_lowercase())
                        .or_insert_with(|| format!("[@{}:%:{}]", p.name, p.value));
                }
                _ => {}
            }
        }
    }
    let mut drawn = BTreeSet::new();
    for c in &mut d.cells {
        let Some((props, nets)) = set.get(&(c.lib.clone(), c.name.clone())) else {
            continue;
        };
        let shown: Vec<&str> = SHOWN
            .iter()
            .filter_map(|s| props.iter().find(|p| p.eq_ignore_ascii_case(s)))
            .map(String::as_str)
            .take(4)
            .collect();
        c.cdf = Some(Cdf {
            params: props
                .iter()
                .map(|p| CdfParam {
                    name: p.clone(),
                    ty: "string".into(),
                    ..CdfParam::default()
                })
                .collect(),
            ..Cdf::default()
        });
        // ponytail: an inherited pin whose property has another name stays open, which the
        // connectivity check reports; match them by Virtuoso's nets when a kit needs it.
        for t in c.cvs.iter_mut().flat_map(|v| &mut v.terms) {
            if let Some(e) = nets.get(&t.name.to_lowercase()) {
                t.netexpr.clone_from(e);
            }
        }
        let view = c.symbol().expect("an outline").view.clone();
        let cv = c.cvs.iter_mut().find(|v| v.view == view).expect("its view");
        draw(cv, &c.name, &shown);
        drawn.insert(format!("{}/{}", c.lib, c.name));
    }
    drawn
}

/// What an outline is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Gate, drain, source; p-channel.
    Mos(bool),
    /// Base, collector, emitter; pnp.
    Bjt(bool),
    Res,
    Cap,
    Ind,
    Dio,
    Box,
}

/// The kind of cell `name` with terminals `terms` (lower case).
fn kind_of(name: &str, terms: &[String]) -> Kind {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
    let terms_are = |w: [&str; 3]| w.iter().all(|w| terms.iter().any(|t| t == w));
    if terms_are(["d", "g", "s"]) {
        let p = has(&["pmos", "pch", "pfet"]);
        let nmos = has(&["nmos", "nch", "nfet"]);
        return Kind::Mos(p || !nmos && n.starts_with('p'));
    }
    if terms_are(["c", "b", "e"]) {
        return Kind::Bjt(has(&["pnp"]));
    }
    if terms.iter().filter(|t| !BULK.contains(&t.as_str())).count() != 2 {
        return Kind::Box;
    }
    if has(&["dio"]) {
        Kind::Dio
    } else if has(&["ind"]) {
        Kind::Ind
    } else if has(&["cap", "mim", "mom", "var"]) {
        Kind::Cap
    } else if has(&["res", "rp", "rn"]) || n.starts_with('r') {
        Kind::Res
    } else {
        Kind::Box
    }
}

/// Draws cellview `cv`, which has pins alone, as cell `name`, with its name, its instance's and
/// `shown`, the params to show, beside it.
fn draw(cv: &mut Cv, name: &str, shown: &[&str]) {
    let mut pins: Vec<(String, [f64; 2])> = Vec::new();
    for f in &cv.pinfigs {
        let t = f.term.to_lowercase();
        if !pins.iter().any(|p| p.0 == t) {
            let mid = |a: i32, b: i32| (f64::from(a) + f64::from(b)) / 2.0;
            pins.push((t, [mid(f.b[0], f.b[2]), mid(f.b[1], f.b[3])]));
        }
    }
    let terms: Vec<String> = pins.iter().map(|p| p.0.clone()).collect();
    let at = |t: &str| pins.iter().find(|p| p.0 == t).map(|p| p.1);
    let u = f64::from(cv.upi) / 160.0; // Virtuoso's usual grid: 1/160 inch
    let kind = kind_of(name, &terms);
    let mut pen = Pen::default();
    let done = match kind {
        Kind::Mos(p) => {
            let (d, g, s) = (at("d"), at("g"), at("s"));
            transistor(
                &mut pen,
                [g, d, s].map(|x| x.expect("named")),
                at("b"),
                Some(p),
                p,
                u,
            )
        }
        Kind::Bjt(p) => {
            let (c, b, e) = (at("c"), at("b"), at("e"));
            transistor(
                &mut pen,
                [b, c, e].map(|x| x.expect("named")),
                None,
                None,
                p,
                u,
            )
        }
        Kind::Box => false,
        two => {
            let mut ends: Vec<&(String, [f64; 2])> = pins
                .iter()
                .filter(|p| !BULK.contains(&p.0.as_str()))
                .collect();
            // An anode or a plus first.
            ends.sort_by_key(|p| !matches!(p.0.as_str(), "a" | "anode" | "p" | "plus" | "pos"));
            let bulk = pins.iter().find(|p| BULK.contains(&p.0.as_str()));
            two_terminal(&mut pen, two, ends[0].1, ends[1].1, bulk.map(|p| p.1), u)
        }
    };
    let names = !done;
    if names {
        pen = Pen::default();
        boxed(&mut pen, &pins, u);
    }
    let r0 = cv.refs.last().copied().unwrap_or(0);
    let all = pen.lines.iter().flatten().chain(pins.iter().map(|p| &p.1));
    let [x0, y0, x1, y1] = all.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
        [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ]
    });
    let int = |v: f64| v.round() as i32;
    for (k, l) in pen.lines.iter().enumerate() {
        cv.shapes.push(Shape {
            r: r0 + 1 + k as u32,
            kind: "line".into(),
            layer: "device".into(),
            purpose: "drawing".into(),
            coords: l.iter().flat_map(|p| [int(p[0]), int(p[1])]).collect(),
            width: 0,
        });
    }
    // Beside a tall device; above and below a wide one or a box.
    let size = 8.0 * u;
    let rows = ["[@instanceName]".to_owned(), "[@partName]".to_owned()]
        .into_iter()
        .chain(shown.iter().map(|p| format!("[@{p}:{p}=%]")));
    let wide = names || x1 - x0 > y1 - y0;
    let rows: Vec<(f64, f64, String, &str)> = rows
        .enumerate()
        .map(|(k, t)| {
            let k = k as f64;
            let (x, y) = match (wide, k == 0.0) {
                (true, true) => (x0, y1 + size),
                (true, false) => (x0, y0 - k * 1.5 * size),
                _ => (
                    x1 + size,
                    (y0 + y1) / 2.0 + (0.5 + shown.len() as f64 / 2.0 - k) * 1.5 * size,
                ),
            };
            (x, y, t, "NLP")
        })
        .chain(names.then_some(&cv.pinfigs).into_iter().flatten().map(|f| {
            let x = f64::from(f.b[0] + f.b[2]) / 2.0;
            let y = f64::from(f.b[1] + f.b[3]) / 2.0;
            (x, y + 2.0 * u, f.term.clone(), "normal")
        }))
        .collect();
    let mut r = r0 + pen.lines.len() as u32;
    for (x, y, text, kind) in rows {
        r += 1;
        cv.labels.push(Label {
            r,
            text,
            xy: [int(x), int(y)],
            orient: "R0".into(),
            justify: "lowerLeft".into(),
            font: "stick".into(),
            height: int(if kind == "NLP" { size } else { 5.0 * u }),
            kind: kind.into(),
            layer: "device".into(),
            purpose: "label".into(),
            ..Label::default()
        });
    }
    cv.refs.extend(r0 + 1..=r);
}

/// The polylines drawn so far.
#[derive(Default)]
struct Pen {
    lines: Vec<Vec<[f64; 2]>>,
}

impl Pen {
    /// A circle of radius `r` around `c`.
    fn circle(&mut self, c: [f64; 2], r: f64) {
        let p = |k: i32| {
            let a = std::f64::consts::TAU * f64::from(k) / 16.0;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        };
        self.lines.push((0..=16).map(p).collect());
    }
}

/// A device's own axes: `along` from one of its ends to the other, `across` towards its gate.
struct Frame {
    origin: [f64; 2],
    along: [f64; 2],
    across: [f64; 2],
}

impl Frame {
    /// The axes with the middle of `a`–`b` as origin, `a` at half the length along, and half
    /// that length. `None` when the ends are not on one horizontal or vertical line.
    fn new(a: [f64; 2], b: [f64; 2], side: [f64; 2]) -> Option<(Frame, f64)> {
        let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
        if (dx == 0.0) == (dy == 0.0) {
            return None;
        }
        let half = dx.hypot(dy) / 2.0;
        let along = [dx / 2.0 / half, dy / 2.0 / half];
        let origin = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let mut f = Frame {
            origin,
            along,
            across: [-along[1], along[0]],
        };
        if f.local(side)[1] < 0.0 {
            f.across = f.across.map(|v| -v);
        }
        Some((f, half))
    }
    /// The point at `[along, across]`.
    fn at(&self, p: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|k| self.origin[k] + p[0] * self.along[k] + p[1] * self.across[k])
    }
    /// `[along, across]` of a point.
    fn local(&self, p: [f64; 2]) -> [f64; 2] {
        let d = [p[0] - self.origin[0], p[1] - self.origin[1]];
        [self.along, self.across].map(|v| d[0] * v[0] + d[1] * v[1])
    }
}

/// A transistor with control pin `g` (gate, base) between `d` and `s` (collector, emitter):
/// `mos` with a gap at its gate, a p-channel one with a bubble there. False when the pins are
/// not laid out as one.
fn transistor(
    pen: &mut Pen,
    [g, d, s]: [[f64; 2]; 3],
    bulk: Option<[f64; 2]>,
    mos: Option<bool>,
    p: bool,
    u: f64,
) -> bool {
    let Some((f, half)) = Frame::new(d, s, g) else {
        return false;
    };
    let [ga, gc] = f.local(g);
    if gc < 8.0 * u || ga.abs() > half {
        return false;
    }
    let bar = half.min(gc) / 2.0; // half the channel's length
    let near = gc * 0.4; // the channel's distance from the drain-source line
    let plate = if mos.is_some() { near + 4.0 * u } else { near };
    let mut line = |pts: &[[f64; 2]]| pen.lines.push(pts.iter().map(|q| f.at(*q)).collect());
    line(&[[-bar, near], [bar, near]]);
    let bubble = if mos == Some(true) { 1.5 * u } else { 0.0 };
    if mos.is_some() {
        line(&[[-bar, plate], [bar, plate]]);
        line(&[[half, 0.0], [bar, 0.0], [bar, near]]);
        line(&[[-half, 0.0], [-bar, 0.0], [-bar, near]]);
    } else {
        line(&[[half, 0.0], [bar, 0.0], [bar / 3.0, near]]);
        line(&[[-half, 0.0], [-bar, 0.0], [-bar / 3.0, near]]);
    }
    line(&[[0.0, plate + 2.0 * bubble], [0.0, gc], [ga, gc]]);
    // The arrow on the source or emitter: out of an n device, into a p one.
    let (tail, tip) = if mos.is_some() {
        ([-bar, near], [-bar, 0.0])
    } else {
        ([-bar / 3.0, near], [-bar, 0.0])
    };
    let (tail, tip) = if p { (tip, tail) } else { (tail, tip) };
    let (vx, vy) = (tip[0] - tail[0], tip[1] - tail[1]);
    let len = vx.hypot(vy);
    let (vx, vy) = (vx / len * 5.0 * u, vy / len * 5.0 * u);
    let wing = |s: f64| [tip[0] - vx - s * vy / 2.0, tip[1] - vy + s * vx / 2.0];
    line(&[wing(1.0), tip, wing(-1.0)]);
    if let Some(b) = bulk {
        let [ba, bc] = f.local(b);
        line(&[[ba, bc], [0.0, bc], [0.0, near]]);
    }
    if bubble > 0.0 {
        pen.circle(f.at([0.0, plate + bubble]), bubble);
    }
    true
}

/// A device between `a` (its plus) and `b`, with a line to `bulk`. False when they are not on
/// one horizontal or vertical line.
fn two_terminal(
    pen: &mut Pen,
    kind: Kind,
    a: [f64; 2],
    b: [f64; 2],
    bulk: Option<[f64; 2]>,
    u: f64,
) -> bool {
    let Some((f, half)) = Frame::new(a, b, bulk.unwrap_or(a)) else {
        return false;
    };
    let w = (half / 2.0).min(8.0 * u); // half the body's width
    let body = match kind {
        Kind::Cap => 2.0 * u,
        Kind::Dio => w,
        _ => half / 2.0,
    };
    let mut line = |pts: &[[f64; 2]]| pen.lines.push(pts.iter().map(|q| f.at(*q)).collect());
    line(&[[half, 0.0], [body, 0.0]]);
    line(&[[-half, 0.0], [-body, 0.0]]);
    match kind {
        Kind::Cap => {
            line(&[[body, -w], [body, w]]);
            line(&[[-body, -w], [-body, w]]);
        }
        Kind::Dio => {
            line(&[[body, -w], [body, w], [-body, 0.0], [body, -w]]);
            line(&[[-body, -w], [-body, w]]);
        }
        Kind::Ind => {
            let r = body / 4.0;
            let turn = |k: i32| {
                let t = std::f64::consts::PI * f64::from(k) / 8.0;
                [
                    body - r * (f64::from(k / 8) * 2.0 + 1.0 - (t % std::f64::consts::PI).cos()),
                    r * 1.5 * t.sin().abs(),
                ]
            };
            let pts: Vec<[f64; 2]> = (0..32).map(turn).chain([[-body, 0.0]]).collect();
            line(&pts);
        }
        _ => {
            let zig = |k: i32| {
                let side = if k % 2 == 0 { 0.4 * w } else { -0.4 * w };
                [body - body * (f64::from(k) + 0.5) / 3.0, side]
            };
            let pts = [[body, 0.0]].into_iter().chain((0..6).map(zig));
            line(&pts.chain([[-body, 0.0]]).collect::<Vec<_>>());
        }
    }
    if let Some(b) = bulk {
        let [ba, bc] = f.local(b);
        let to = if kind == Kind::Cap { body } else { 0.0 };
        line(&[[ba, bc], [to, bc], [to, 0.4 * w]]);
    }
    true
}

/// A box inside the pins, with a line to each.
fn boxed(pen: &mut Pen, pins: &[(String, [f64; 2])], u: f64) {
    let mut b = pins
        .iter()
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (_, p)| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        });
    // A side with pins at both its ends moves in; with the pins on one line, or none, out.
    for k in 0..2 {
        let size = b[k + 2] - b[k];
        let by = if size >= 30.0 * u {
            10.0 * u
        } else {
            -10.0 * u
        };
        b[k] += by;
        b[k + 2] -= by;
    }
    let [x0, y0, x1, y1] = b;
    pen.lines
        .push(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]);
    for (_, p) in pins {
        let q = [p[0].clamp(x0, x1), p[1].clamp(y0, y1)];
        if q != *p {
            pen.lines.push(vec![*p, [q[0], p[1]], q]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_by_the_terminals_and_the_name() {
        let k = |n: &str, t: &str| {
            let t: Vec<String> = t.split(' ').map(str::to_owned).collect();
            kind_of(n, &t)
        };
        assert_eq!(k("nch_lvt", "d g s b"), Kind::Mos(false));
        assert_eq!(k("egpfet", "d g s b"), Kind::Mos(true));
        assert_eq!(k("p33", "d g s"), Kind::Mos(true));
        assert_eq!(k("vpnp", "c b e"), Kind::Bjt(true));
        assert_eq!(k("rppoly", "plus minus b"), Kind::Res);
        assert_eq!(k("mimcap", "plus minus"), Kind::Cap);
        assert_eq!(k("ndio", "plus minus"), Kind::Dio);
        assert_eq!(k("NAND2", "a b y vdd vss"), Kind::Box);
    }

    #[test]
    fn a_mosfet_reaches_its_pins_however_it_is_turned() {
        for (g, d, s, b) in [
            ([-20., 0.], [20., 30.], [20., -30.], [20., 0.]),
            ([0., 20.], [-30., -20.], [30., -20.], [0., -20.]),
        ] {
            let mut pen = Pen::default();
            assert!(transistor(
                &mut pen,
                [g, d, s],
                Some(b),
                Some(true),
                true,
                1.0
            ));
            let ends: Vec<[f64; 2]> = pen
                .lines
                .iter()
                .flat_map(|l| [l[0], *l.last().unwrap()])
                .collect();
            for p in [g, d, s, b] {
                assert!(ends.contains(&p), "{p:?} is no end of {:?}", pen.lines);
            }
        }
        // Pins that are laid out as no transistor's: the caller draws a box.
        let mut pen = Pen::default();
        assert!(!transistor(
            &mut pen,
            [[0., 0.], [0., 10.], [0., -10.]],
            None,
            None,
            false,
            1.0
        ));
    }
}
