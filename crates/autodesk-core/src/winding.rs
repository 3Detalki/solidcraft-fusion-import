//! Faces on a cylinder or cone whose boundary reaches round the axis more than one turn
//! (thread roots and crests, the walls of a coil), cut into pieces of at most half a turn for
//! the STEP writer, as SolidCraft's own STEP export writes them (docs/inventor/MAPPING.md "Winding
//! faces in half turns"). The pieces lie on the same surface, the stored edges are cut where
//! the pieces meet (new vertices on the same curves), and straight seam edges run along the
//! surface's rulings between the pieces.
//! A band round the axis whose other loops leave no ruling free from rim to rim is cut the same
//! way, on two lines: SolidCraft cannot give such a band a seam.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};

use crate::brep::{Curve, Loop, Solid, Surface};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};

/// A face is cut when one of its loops reaches round more than one turn. The hair over one
/// turn keeps a face of exactly one turn (stored with rounding) whole.
const ONE_TURN: f64 = TAU * (1.0 + 1e-9);
/// The cut lines keep at least this angle from every vertex of the face and every point where
/// an edge turns back round the axis, so that no piece is a sliver and no edge is cut at its
/// end (half a degree).
const CLEARANCE: f64 = PI / 360.0;
/// How finely an edge is followed round the axis: one sample per 5 degrees on a circle or an
/// ellipse, `PER_SPAN` per knot span of a spline (the stored helices have at most about 60
/// degrees per span).
const ARC_STEP: f64 = PI / 36.0;
const PER_SPAN: usize = 16;
/// The candidates for the angle of the first cut line: that many steps of the half turn.
const CANDIDATES: usize = 64;
/// Two cuts on one edge (from two faces) closer than this share of the edge's parameter
/// range are one cut: the vertex where the seams of both faces end.
const SAME_CUT: f64 = 1e-9;
/// A cut this near to a knot (as a share of the knot range) is at the knot.
const ON_KNOT: f64 = 1e-9;
/// A vertex this near (mm) to an end of its spline is at that end.
const AT_END: f64 = 1e-12;
/// How far (mm) a vertex of a spline edge may lie from its curve for the cut to be placed on
/// that curve.
const ON_CURVE: f64 = 1e-3;
/// How far (mm) the vertex of a closed spline edge may lie from the two ends of its curve.
const AT_VERTEX: f64 = 1e-6;
/// A band is cut when no ruling runs free between its two rims: the widest angle its other
/// loops leave is below this (radians). SolidCraft 0.52.0 finds a free ruling in 0.001
/// degrees.
const FREE_RULING: f64 = 1e-6;

/// A vertex of the written pieces: a stored vertex or the `n`th cut along a stored edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Vertex {
    Stored(usize),
    Cut(usize, usize),
}

/// One edge in a piece's loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    /// The `piece`th part (counted from the edge's start) of the stored edge `edge`, along it
    /// or against it.
    Edge {
        edge: usize,
        piece: usize,
        along: bool,
    },
    /// The seam `seam` of [`Plan::seams`], from its `from` to its `to` or the other way.
    Seam { seam: usize, along: bool },
}

/// A straight seam edge between two pieces, on a ruling of the surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Seam {
    pub from: Vertex,
    pub to: Vertex,
}

/// A piece of a cut face: its loops, and the reference direction its surface is written with
/// (the seam of the surface then lies across the axis from the piece's middle).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub reference: V3,
    pub loops: Vec<Vec<Part>>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Plan {
    /// For every cut stored edge the cut points in order from its start to its end.
    pub cuts: HashMap<usize, Vec<V3>>,
    /// For every cut spline edge the parameters of its curve at its start, at the cuts and at
    /// its end: each part is written on its own piece of the curve.
    pub params: HashMap<usize, Vec<f64>>,
    pub seams: Vec<Seam>,
    /// For every cut face its pieces.
    pub faces: HashMap<usize, Vec<Piece>>,
}

impl Plan {
    /// The position of a vertex of the pieces.
    pub fn point(&self, solid: &Solid, v: Vertex) -> V3 {
        match v {
            Vertex::Stored(i) => solid.points[i],
            Vertex::Cut(e, n) => self.cuts[&e][n],
        }
    }

    /// The ends of a part as it runs in its loop.
    pub fn ends(&self, solid: &Solid, part: Part) -> (Vertex, Vertex) {
        let (from, to, along) = match part {
            Part::Edge { edge, piece, along } => {
                let n = self.cuts.get(&edge).map_or(0, |c| c.len());
                let at = |i: usize| match i {
                    0 => Vertex::Stored(solid.edges[edge].start),
                    i if i == n + 1 => Vertex::Stored(solid.edges[edge].end),
                    i => Vertex::Cut(edge, i - 1),
                };
                (at(piece), at(piece + 1), along)
            }
            Part::Seam { seam, along } => (self.seams[seam].from, self.seams[seam].to, along),
        };
        if along {
            (from, to)
        } else {
            (to, from)
        }
    }
}

/// How an edge is followed: its curve between the parameters `t0` (at its start vertex) and
/// `t1` (at its end vertex).
struct Path<'a> {
    curve: &'a Curve,
    spline: Option<Spline>,
    start: V3,
    end: V3,
    t0: f64,
    t1: f64,
    samples: usize,
    /// For a closed edge that starts inside its closed spline: the knot range's start and
    /// length, the parameters running on past its end.
    turn: Option<(f64, f64)>,
}

impl Path<'_> {
    /// The point at the share `u` of the way from the start to the end.
    fn at(&self, u: f64) -> V3 {
        if u <= 0.0 {
            return self.start;
        }
        if u >= 1.0 {
            return self.end;
        }
        let t = self.t0 + u * (self.t1 - self.t0);
        match self.curve {
            Curve::Line { .. } => add(self.start, mul(sub(self.end, self.start), u)),
            Curve::Ellipse { .. } => ellipse_point(self.curve, t),
            Curve::Spline { .. } => {
                let t = match self.turn {
                    Some((first, period)) => first + (t - first).rem_euclid(period),
                    None => t,
                };
                self.spline.as_ref().map_or(self.start, |s| s.at(t))
            }
        }
    }
}

/// A spline made ready for many evaluations: the same points as [`Curve::spline_point`]
/// gives, without building the knot vector each time.
struct Spline {
    degree: usize,
    full: Vec<f64>,
    /// the points times their weights, and the weights
    net: Vec<[f64; 4]>,
}

impl Spline {
    fn of(curve: &Curve) -> Option<Spline> {
        let Curve::Spline {
            degree,
            knots,
            multiplicities,
            points,
            weights,
            ..
        } = curve
        else {
            return None;
        };
        let full: Vec<f64> = knots
            .iter()
            .zip(multiplicities)
            .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
            .collect();
        if points.len() <= *degree || full.len() != points.len() + degree + 1 {
            return None;
        }
        let net = (0..points.len())
            .map(|i| {
                let w = weights.as_ref().map_or(1.0, |w| w[i]);
                let p = points[i];
                [p[0] * w, p[1] * w, p[2] * w, w]
            })
            .collect();
        Some(Spline {
            degree: *degree,
            full,
            net,
        })
    }

    fn at(&self, t: f64) -> V3 {
        let (d, n, full) = (self.degree, self.net.len(), &self.full);
        let t = t.clamp(full[d], full[n]);
        // the span with full[k] <= t < full[k + 1]
        let k = (d + full[d..n].partition_point(|&x| x <= t))
            .saturating_sub(1)
            .max(d);
        // (no allocation for the usual degrees: this is called for every sample of a curve)
        let mut few = [[0.0; 4]; 8];
        let mut many;
        let work: &mut [[f64; 4]] = match d < few.len() {
            true => {
                few[..=d].copy_from_slice(&self.net[k - d..=k]);
                &mut few[..=d]
            }
            false => {
                many = self.net[k - d..=k].to_vec();
                &mut many
            }
        };
        for r in 1..=d {
            for j in (r..=d).rev() {
                let (lo, hi) = (full[j + k - d], full[j + 1 + k - r]);
                let a = if hi > lo { (t - lo) / (hi - lo) } else { 0.0 };
                for i in 0..4 {
                    work[j][i] = (1.0 - a) * work[j - 1][i] + a * work[j][i];
                }
            }
        }
        let p = work[d];
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    }
}

fn ellipse_point(curve: &Curve, t: f64) -> V3 {
    let Curve::Ellipse {
        centre,
        normal,
        major,
        radius,
        ratio,
    } = *curve
    else {
        return [0.0; 3];
    };
    let minor = cross(normal, major);
    add(
        centre,
        add(
            mul(major, radius * t.cos()),
            mul(minor, radius * ratio * t.sin()),
        ),
    )
}

fn ellipse_parameter(curve: &Curve, p: V3) -> f64 {
    let Curve::Ellipse {
        centre,
        normal,
        major,
        ratio,
        ..
    } = *curve
    else {
        return 0.0;
    };
    let d = sub(p, centre);
    dot(d, cross(normal, major)).atan2(dot(d, major) * ratio)
}

/// The parameter of the point of a spline nearest to `p`, and how far it is.
fn spline_parameter(curve: &Curve, p: V3) -> Option<(f64, f64)> {
    let Curve::Spline { knots, .. } = curve else {
        return None;
    };
    let spline = Spline::of(curve)?;
    let distance = |t: f64| len(sub(spline.at(t), p));
    // most edges start or end where their curve does
    for &t in [knots.first()?, knots.last()?] {
        if distance(t) <= AT_END {
            return Some((t, distance(t)));
        }
    }
    let mut ts = Vec::new();
    for pair in knots.windows(2) {
        for i in 0..4 * PER_SPAN {
            ts.push(pair[0] + (pair[1] - pair[0]) * i as f64 / (4 * PER_SPAN) as f64);
        }
    }
    ts.push(*knots.last()?);
    // (each sample's distance once: the curve of a thread has thousands of spans, and
    // this search was a third of the reading of such a body)
    let far: Vec<f64> = ts.iter().map(|&t| distance(t)).collect();
    let best = (0..ts.len()).min_by(|&a, &b| far[a].total_cmp(&far[b]))?;
    // golden section between the neighbouring samples
    let (mut lo, mut hi) = (ts[best.saturating_sub(1)], ts[(best + 1).min(ts.len() - 1)]);
    let g = (5f64.sqrt() - 1.0) / 2.0;
    for _ in 0..200 {
        let (a, b) = (hi - g * (hi - lo), lo + g * (hi - lo));
        if distance(a) < distance(b) {
            hi = b;
        } else {
            lo = a;
        }
    }
    let t = (lo + hi) / 2.0;
    Some((t, distance(t)))
}

fn len(v: V3) -> f64 {
    dot(v, v).sqrt()
}

fn path(solid: &Solid, e: usize) -> Option<Path<'_>> {
    let edge = &solid.edges[e];
    // a closed edge is its whole curve from its vertex round to it
    let whole = edge.start == edge.end;
    let (start, end) = (solid.points[edge.start], solid.points[edge.end]);
    let curve = &solid.curves[edge.curve];
    let mut turn = None;
    let (t0, t1, samples) = match curve {
        Curve::Line { .. } if whole => return None,
        Curve::Line { .. } => (0.0, 1.0, 1),
        Curve::Ellipse { .. } => {
            let (a, b) = (
                ellipse_parameter(curve, start),
                ellipse_parameter(curve, end),
            );
            let span = if whole {
                if edge.forward {
                    TAU
                } else {
                    -TAU
                }
            } else if edge.forward {
                (b - a).rem_euclid(TAU)
            } else {
                -(a - b).rem_euclid(TAU)
            };
            if span == 0.0 {
                return None;
            }
            (a, a + span, (span.abs() / ARC_STEP).ceil() as usize)
        }
        Curve::Spline { knots, .. } if whole => {
            let (first, last) = (*knots.first()?, *knots.last()?);
            let spline = Spline::of(curve)?;
            if len(sub(spline.at(first), spline.at(last))) > AT_VERTEX {
                return None;
            }
            let samples = (knots.len() - 1).max(1) * PER_SPAN;
            if len(sub(spline.at(first), start)) <= AT_VERTEX {
                // the vertex where the curve starts and ends
                if edge.forward {
                    (first, last, samples)
                } else {
                    (last, first, samples)
                }
            } else {
                // the vertex inside the curve: on past its end and round to the vertex
                let (a, da) = spline_parameter(curve, start)?;
                if da > ON_CURVE || a <= first || a >= last {
                    return None;
                }
                let period = last - first;
                turn = Some((first, period));
                if edge.forward {
                    (a, a + period, samples)
                } else {
                    (a, a - period, samples)
                }
            }
        }
        Curve::Spline { knots, closed, .. } => {
            if *closed {
                return None;
            }
            let (a, da) = spline_parameter(curve, start)?;
            let (b, db) = spline_parameter(curve, end)?;
            if da.max(db) > ON_CURVE || (b > a) != edge.forward || a == b {
                return None;
            }
            let (lo, hi) = (a.min(b), a.max(b));
            let spans = knots.windows(2).filter(|k| k[1] > lo && k[0] < hi).count();
            (a, b, spans.max(1) * PER_SPAN)
        }
    };
    Some(Path {
        curve,
        spline: Spline::of(curve),
        start,
        end,
        t0,
        t1,
        samples,
        turn,
    })
}

/// Points along the edge `e` from its start to its end, both included: the ends of a straight
/// edge, a point every 5 degrees on a circle or an ellipse, `PER_SPAN` per knot span of a
/// spline. `None` when the edge cannot be followed on its curve.
pub fn edge_points(solid: &Solid, e: usize) -> Option<Vec<V3>> {
    let path = path(solid, e)?;
    let n = path.samples.max(1);
    Some((0..=n).map(|i| path.at(i as f64 / n as f64)).collect())
}

/// The angle round the axis and the height along it of points near a cylinder or cone.
#[derive(Clone, Copy)]
struct Frame {
    centre: V3,
    axis: V3,
    x: V3,
    y: V3,
}

impl Frame {
    fn angle(&self, p: V3) -> f64 {
        let d = sub(p, self.centre);
        dot(d, self.y).atan2(dot(d, self.x))
    }
    fn height(&self, p: V3) -> f64 {
        dot(sub(p, self.centre), self.axis)
    }
    /// The direction away from the axis at the angle `a`.
    fn towards(&self, a: f64) -> V3 {
        add(mul(self.x, a.cos()), mul(self.y, a.sin()))
    }
}

/// The nearest value to `near` of `a` + k · 2π.
fn unwrap(a: f64, near: f64) -> f64 {
    near + (a - near + PI).rem_euclid(TAU) - PI
}

/// One use of an edge in a loop, followed from where the loop enters it: samples (share of
/// the way along the use, unwrapped angle, height).
struct Use<'a> {
    edge: usize,
    along: bool,
    path: Path<'a>,
    samples: Vec<(f64, f64, f64)>,
}

impl Use<'_> {
    /// The point at the share `w` of the way along the use.
    fn at(&self, w: f64) -> V3 {
        self.path.at(if self.along { w } else { 1.0 - w })
    }
    /// The share of the way along the stored edge at the share `w` along the use.
    fn edge_share(&self, w: f64) -> f64 {
        if self.along {
            w
        } else {
            1.0 - w
        }
    }
}

/// Where a loop crosses a cut line.
#[derive(Clone)]
struct Crossing {
    /// The loop, the use in it and the share along the use.
    lp: usize,
    use_: usize,
    w: f64,
    /// The cut line and the height of the point on it.
    line: i64,
    angle: f64,
    height: f64,
    edge: usize,
    /// The share along the stored edge, the point, the parameter of the edge's curve there
    /// and at the edge's start and end.
    u: f64,
    point: V3,
    t: f64,
    ends: (f64, f64),
}

/// A cut face before the cuts of all faces are known: its loops' pieces as runs between
/// crossings.
struct FacePlan {
    face: usize,
    crossings: Vec<Crossing>,
    /// Each piece: its slab (the cut line it starts at), the arcs and free loops it is made of.
    pieces: Vec<(i64, Vec<(usize, usize)>, Vec<usize>)>,
    /// (crossing at its lower end, at its upper end) for each seam of this face, and which
    /// seam each crossing begins.
    seams: Vec<(usize, usize)>,
    /// For every loop its uses.
    loops: Vec<Vec<(usize, bool)>>,
    frame: Frame,
    first: f64,
}

/// The faces to cut and how (docs/inventor/MAPPING.md "Winding faces in half turns"). Edges in `keep`
/// are written otherwise and are not cut; a face that would need it stays whole.
pub fn plan(solid: &Solid, keep: &HashSet<usize>) -> Plan {
    let mut plans = Vec::new();
    let mut taken: HashMap<usize, Vec<(f64, V3, f64)>> = HashMap::new();
    let mut ends: HashMap<usize, (f64, f64)> = HashMap::new();
    for f in 0..solid.faces.len() {
        let Some(mut p) = face_plan(solid, f, keep) else {
            continue;
        };
        // a cut where an earlier face cut the same edge (two faces cut at the same angle) is
        // that cut
        for c in &mut p.crossings {
            let list = taken.entry(c.edge).or_default();
            match list.iter().find(|t| (t.0 - c.u).abs() < SAME_CUT) {
                Some(t) => (c.u, c.point, c.t) = *t,
                None => list.push((c.u, c.point, c.t)),
            }
        }
        for c in &p.crossings {
            ends.insert(c.edge, c.ends);
        }
        plans.push(p);
    }
    let mut out = Plan::default();
    if plans.is_empty() {
        return out;
    }
    // the cuts of every edge in order along it
    let mut along = taken;
    for list in along.values_mut() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    // the cuts of one edge are at least SAME_CUT apart
    let index = |e: usize, u: f64| -> usize {
        along[&e]
            .iter()
            .position(|c| (c.0 - u).abs() < SAME_CUT / 2.0)
            .expect("a cut of this edge")
    };
    // the parts of a use from the share `wa` to `wb` along it
    let parts_of = |e: usize, forward: bool, wa: f64, wb: f64| -> Vec<Part> {
        let (ua, ub) = if forward {
            (wa, wb)
        } else {
            (1.0 - wa, 1.0 - wb)
        };
        let n = along.get(&e).map_or(0, |l| l.len());
        let slot = |u: f64| -> usize {
            if u <= 0.0 {
                0
            } else if u >= 1.0 {
                n + 1
            } else {
                index(e, u) + 1
            }
        };
        let (sa, sb) = (slot(ua), slot(ub));
        if forward {
            (sa..sb)
                .map(|piece| Part::Edge {
                    edge: e,
                    piece,
                    along: true,
                })
                .collect()
        } else {
            (sb..sa)
                .rev()
                .map(|piece| Part::Edge {
                    edge: e,
                    piece,
                    along: false,
                })
                .collect()
        }
    };
    for p in &plans {
        let vertex = |c: &Crossing| Vertex::Cut(c.edge, index(c.edge, c.u));
        let base = out.seams.len();
        // the seam each crossing begins or ends, and whether it is the lower end
        let mut seam_of: HashMap<usize, (usize, bool)> = HashMap::new();
        for (i, &(lo, hi)) in p.seams.iter().enumerate() {
            out.seams.push(Seam {
                from: vertex(&p.crossings[lo]),
                to: vertex(&p.crossings[hi]),
            });
            seam_of.insert(lo, (base + i, true));
            seam_of.insert(hi, (base + i, false));
        }
        // the crossings of each loop in order along it
        let mut order: Vec<Vec<usize>> = vec![Vec::new(); p.loops.len()];
        for (i, c) in p.crossings.iter().enumerate() {
            order[c.lp].push(i);
        }
        for o in &mut order {
            o.sort_by(|&a, &b| {
                let (a, b) = (&p.crossings[a], &p.crossings[b]);
                (a.use_, a.w).partial_cmp(&(b.use_, b.w)).unwrap()
            });
        }
        // the parts of a loop from one point on it to another, the long way round when they
        // are the same
        let run = |lp: usize, from: (usize, f64), to: (usize, f64)| -> Vec<Part> {
            let uses = &p.loops[lp];
            let mut parts = Vec::new();
            let (mut i, mut w) = from;
            loop {
                let (e, forward) = uses[i];
                if i == to.0 && to.1 > w {
                    parts.extend(parts_of(e, forward, w, to.1));
                    break;
                }
                parts.extend(parts_of(e, forward, w, 1.0));
                i = (i + 1) % uses.len();
                w = 0.0;
                if i == to.0 && to.1 == 0.0 {
                    break;
                }
            }
            parts
        };
        let mut pieces = Vec::new();
        for (slab, arcs, free) in &p.pieces {
            let mut lp_parts = Vec::new();
            let mut parts = Vec::new();
            for &(a, b) in arcs {
                let (ca, cb) = (&p.crossings[a], &p.crossings[b]);
                parts.extend(run(ca.lp, (ca.use_, ca.w), (cb.use_, cb.w)));
                // then the seam from where the arc ends to its other end
                let (seam, lower) = seam_of[&b];
                parts.push(Part::Seam { seam, along: lower });
            }
            lp_parts.push(parts);
            for &lp in free {
                lp_parts.push(run(lp, (0, 0.0), (0, 0.0)));
            }
            let middle = p.first + (*slab as f64 + 0.5) * PI;
            pieces.push(Piece {
                reference: p.frame.towards(middle + PI),
                loops: lp_parts,
            });
        }
        out.faces.insert(p.face, pieces);
    }
    for (e, list) in along {
        // the parameters of a spline edge from its start through the cuts to its end
        if matches!(solid.curves[solid.edges[e].curve], Curve::Spline { .. }) {
            let (t0, t1) = ends[&e];
            let mut params = vec![t0];
            params.extend(list.iter().map(|c| c.2));
            params.push(t1);
            out.params.insert(e, params);
        }
        out.cuts.insert(e, list.into_iter().map(|c| c.1).collect());
    }
    out
}

/// The part of a spline between the parameters `a` and `b` (either order) as a spline of its
/// own: the same curve, its knots there raised to the degree by inserting them (exact up to
/// rounding).
pub fn spline_between(curve: &Curve, a: f64, b: f64) -> Option<Curve> {
    let Curve::Spline {
        degree,
        knots,
        points,
        ..
    } = curve
    else {
        return None;
    };
    let (first, last) = (*knots.first()?, *knots.last()?);
    let period = last - first;
    let (lo, hi) = (a.min(b), a.max(b));
    let closed = len(sub(*points.first()?, *points.last()?)) <= AT_VERTEX;
    if period <= 0.0 || !closed || (lo >= first - ON_KNOT * period && hi <= last + ON_KNOT * period)
    {
        return spline_inside(curve, a, b);
    }
    // a part of a closed spline across its ends: the part up to the end and the part from
    // the start on, joined (the knot between them `degree` times)
    let mut shift = ((lo - first) / period).floor() * period;
    if last - (lo - shift) <= ON_KNOT * period {
        shift += period;
    }
    let (lo, hi) = (lo - shift, hi - shift);
    if hi <= last + ON_KNOT * period {
        return spline_inside(curve, lo.max(first), hi.min(last));
    }
    if hi - period >= lo {
        return None;
    }
    let before = spline_inside(curve, lo.max(first), last)?;
    let after = spline_inside(curve, first, hi - period)?;
    let (
        Curve::Spline {
            knots: k1,
            multiplicities: m1,
            points: p1,
            weights: w1,
            tolerance,
            ..
        },
        Curve::Spline {
            knots: k2,
            multiplicities: m2,
            points: p2,
            weights: w2,
            ..
        },
    ) = (before, after)
    else {
        return None;
    };
    let mut knots = k1;
    let mut counts = m1;
    *counts.last_mut()? = *degree;
    knots.extend(k2[1..].iter().map(|k| k + period));
    counts.extend_from_slice(&m2[1..]);
    let mut points = p1;
    points.extend_from_slice(&p2[1..]);
    let weights = match (w1, w2) {
        (Some(mut w), Some(v)) => {
            // the two parts meet in one point: the second scaled to the weight it has there
            let scale = *w.last()? / *v.first()?;
            w.extend(v[1..].iter().map(|x| x * scale));
            Some(w)
        }
        _ => None,
    };
    Some(Curve::Spline {
        degree: *degree,
        knots,
        multiplicities: counts,
        points,
        weights,
        closed: false,
        tolerance,
    })
}

/// [`spline_between`] for parameters inside the knot range.
fn spline_inside(curve: &Curve, a: f64, b: f64) -> Option<Curve> {
    let Curve::Spline {
        degree,
        knots,
        multiplicities,
        points,
        weights,
        tolerance,
        ..
    } = curve
    else {
        return None;
    };
    let p = *degree;
    let mut full: Vec<f64> = knots
        .iter()
        .zip(multiplicities)
        .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
        .collect();
    if points.len() <= p || full.len() != points.len() + p + 1 {
        return None;
    }
    let mut net: Vec<[f64; 4]> = (0..points.len())
        .map(|i| {
            let w = weights.as_ref().map_or(1.0, |w| w[i]);
            let q = points[i];
            [q[0] * w, q[1] * w, q[2] * w, w]
        })
        .collect();
    // a cut that falls on a knot but for rounding is at the knot: SolidCraft refuses a curve
    // with a knot span of almost nothing ("portable B-rep: knot multiplicity")
    let range = knots.last()? - knots.first()?;
    let snap = |t: f64| {
        knots
            .iter()
            .copied()
            .find(|k| (k - t).abs() <= ON_KNOT * range)
            .unwrap_or(t)
    };
    let (a, b) = (snap(a.min(b)), snap(a.max(b)));
    // the part from `t` on (`keep_right`) or up to it
    let split = |full: &mut Vec<f64>, net: &mut Vec<[f64; 4]>, t: f64, keep_right: bool| {
        let n = net.len();
        if t <= full[p] || t >= full[n] {
            return;
        }
        // insert t until it is there `p` times (Boehm)
        while full.iter().filter(|&&k| k == t).count() < p {
            let n = net.len();
            let k = (p..n).rev().find(|&k| full[k] <= t).unwrap_or(p);
            let mut q = Vec::with_capacity(n + 1);
            for i in 0..=n {
                q.push(if i + p <= k {
                    net[i]
                } else if i > k {
                    net[i - 1]
                } else {
                    let alpha = (t - full[i]) / (full[i + p] - full[i]);
                    let mut m = [0.0; 4];
                    for j in 0..4 {
                        m[j] = alpha * net[i][j] + (1.0 - alpha) * net[i - 1][j];
                    }
                    m
                });
            }
            full.insert(k + 1, t);
            *net = q;
        }
        // the first index of t: the point before it is the curve's point at t
        let at = full.iter().position(|&k| k == t).unwrap_or(0);
        if keep_right {
            let mut f = vec![t; p + 1];
            f.extend_from_slice(&full[at + p..]);
            *full = f;
            *net = net[at - 1..].to_vec();
        } else {
            full.truncate(at);
            full.extend(std::iter::repeat(t).take(p + 1));
            net.truncate(at);
        }
    };
    split(&mut full, &mut net, a, true);
    split(&mut full, &mut net, b, false);
    let mut distinct: Vec<f64> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    for k in full {
        if distinct.last() == Some(&k) {
            *counts.last_mut().unwrap() += 1;
        } else {
            distinct.push(k);
            counts.push(1);
        }
    }
    Some(Curve::Spline {
        degree: p,
        knots: distinct,
        multiplicities: counts,
        points: net
            .iter()
            .map(|q| [q[0] / q[3], q[1] / q[3], q[2] / q[3]])
            .collect(),
        weights: weights.as_ref().map(|_| net.iter().map(|q| q[3]).collect()),
        closed: false,
        tolerance: *tolerance,
    })
}

/// The plan for one face, or `None` when it is written whole: not on a circular cylinder or
/// cone, no loop reaching round more than a turn and no band without a free ruling, an edge
/// that cannot be followed, or cuts that do not give pieces of half a turn.
fn face_plan(solid: &Solid, f: usize, keep: &HashSet<usize>) -> Option<FacePlan> {
    let face = &solid.faces[f];
    let Surface::Cone {
        centre,
        axis,
        major,
        ratio,
        ..
    } = solid.surfaces[face.surface]
    else {
        return None;
    };
    if ratio != 1.0 || face.loops.is_empty() {
        return None;
    }
    let x = unit(sub(major, mul(axis, dot(major, axis))))?;
    let frame = Frame {
        centre,
        axis,
        x,
        y: cross(axis, x),
    };
    if !may_wind(solid, face, &frame) && !may_be_band(solid, face, &frame) {
        return None;
    }
    // follow every loop round the axis
    let mut loops: Vec<Vec<Use>> = Vec::new();
    let mut round: Vec<bool> = Vec::new();
    for l in &face.loops {
        let Loop::Edges(uses) = l else { return None };
        let mut out = Vec::new();
        let mut last: Option<f64> = None;
        for &(e, along) in uses {
            if keep.contains(&e) {
                return None;
            }
            let path = path(solid, e)?;
            let mut u = Use {
                edge: e,
                along,
                path,
                samples: Vec::new(),
            };
            let n = u.path.samples;
            for i in 0..=n {
                let w = i as f64 / n as f64;
                let p = u.at(w);
                let a = frame.angle(p);
                let a = last.map_or(a, |near| unwrap(a, near));
                last = Some(a);
                u.samples.push((w, a, frame.height(p)));
            }
            out.push(u);
        }
        let (first, end) = (out.first()?.samples[0].1, out.last()?.samples.last()?.1);
        // whether the loop goes round the axis
        round.push((end - first).abs() > PI);
        loops.push(out);
    }
    let extent = |l: &[Use]| {
        let (lo, hi) = range(l);
        hi - lo
    };
    // a band: two loops round the axis, its rims. It is cut only when its other loops leave
    // no ruling free from rim to rim
    let band = match round.iter().filter(|r| **r).count() {
        0 => false,
        2 => true,
        _ => return None,
    };
    let whole_edges = loops
        .iter()
        .flatten()
        .any(|u| solid.edges[u.edge].start == solid.edges[u.edge].end);
    if band {
        if free_ruling(&loops, &round) >= FREE_RULING {
            return None;
        }
    } else if whole_edges {
        return None;
    }
    let outer = if band {
        round.iter().position(|r| *r)?
    } else {
        (0..loops.len()).max_by(|&a, &b| extent(&loops[a]).total_cmp(&extent(&loops[b])))?
    };
    if !band && extent(&loops[outer]) <= ONE_TURN {
        return None;
    }
    // every other loop turned by whole turns to lie inside the outer one
    let polygon = |l: &[Use]| -> Vec<[f64; 2]> {
        l.iter()
            .flat_map(|u| u.samples.iter().map(|s| [s.1, s.2]))
            .collect()
    };
    let outline = polygon(&loops[outer]);
    let (lo, hi) = range(&loops[outer]);
    for i in 0..loops.len() {
        // the loops of a band are taken modulo a turn
        if i == outer || band {
            continue;
        }
        let (a, h) = (loops[i][0].samples[0].1, loops[i][0].samples[0].2);
        let turns: Vec<f64> = (((lo - a) / TAU).floor() as i64 - 1
            ..=((hi - a) / TAU).ceil() as i64 + 1)
            .map(|k| k as f64 * TAU)
            .filter(|&shift| crate::geom::inside(&outline, [a + shift, h]))
            .collect();
        let &[shift] = turns.as_slice() else {
            return None;
        };
        for u in &mut loops[i] {
            for s in &mut u.samples {
                s.1 += shift;
            }
        }
    }
    // the angles the cut lines keep clear of: the vertices, and where an edge turns back
    let mut critical = Vec::new();
    for l in &loops {
        for u in l {
            critical.push(u.samples[0].1);
            for s in u.samples.windows(3) {
                if (s[1].1 - s[0].1) * (s[2].1 - s[1].1) <= 0.0 {
                    critical.push(s[1].1);
                }
            }
        }
    }
    let clearance = |a: f64| {
        critical
            .iter()
            .map(|c| {
                let d = (c - a).rem_euclid(PI);
                d.min(PI - d)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let candidates: Vec<f64> = (0..CANDIDATES)
        .map(|j| j as f64 * PI / CANDIDATES as f64)
        .collect();
    let first = candidates
        .iter()
        .copied()
        .find(|&a| clearance(a) >= CLEARANCE)
        .or_else(|| {
            candidates
                .iter()
                .copied()
                .filter(|&a| clearance(a) > 0.0)
                .max_by(|&a, &b| clearance(a).total_cmp(&clearance(b)))
        })?;
    // the crossings
    let mut crossings = Vec::new();
    for (lp, l) in loops.iter().enumerate() {
        for (ui, u) in l.iter().enumerate() {
            for s in u.samples.windows(2) {
                let (k0, k1) = (
                    ((s[0].1 - first) / PI).floor(),
                    ((s[1].1 - first) / PI).floor(),
                );
                if k0 == k1 {
                    continue;
                }
                if (k0 - k1).abs() > 1.0 {
                    return None;
                }
                let line = k0.max(k1);
                let c = first + line * PI;
                let angle = |w: f64| unwrap(frame.angle(u.at(w)), s[0].1);
                let (mut wa, mut wb) = (s[0].0, s[1].0);
                let below = s[0].1 < c;
                for _ in 0..100 {
                    let m = (wa + wb) / 2.0;
                    if m <= wa || m >= wb {
                        break;
                    }
                    if (angle(m) < c) == below {
                        wa = m;
                    } else {
                        wb = m;
                    }
                }
                let w = (wa + wb) / 2.0;
                let e = u.edge_share(w);
                if e <= 0.0 || e >= 1.0 {
                    return None;
                }
                let point = u.at(w);
                let (t0, t1) = (u.path.t0, u.path.t1);
                crossings.push(Crossing {
                    lp,
                    use_: ui,
                    w,
                    // a band has two cut lines, across the axis from each other
                    line: if band {
                        (line as i64).rem_euclid(2)
                    } else {
                        line as i64
                    },
                    angle: c,
                    height: frame.height(point),
                    edge: u.edge,
                    u: e,
                    point,
                    t: t0 + e * (t1 - t0),
                    ends: (t0, t1),
                });
            }
        }
    }
    // on every cut line the crossings in pairs from below: the seams
    let mut by_line: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, c) in crossings.iter().enumerate() {
        by_line.entry(c.line).or_default().push(i);
    }
    let mut seams = Vec::new();
    let mut partner: HashMap<usize, usize> = HashMap::new();
    let mut lines: Vec<_> = by_line.into_iter().collect();
    lines.sort_by_key(|l| l.0);
    for (_, mut on) in lines {
        on.sort_by(|&a, &b| crossings[a].height.total_cmp(&crossings[b].height));
        if on.len() % 2 != 0
            || on
                .windows(2)
                .any(|w| crossings[w[0]].height == crossings[w[1]].height)
        {
            return None;
        }
        for pair in on.chunks(2) {
            seams.push((pair[0], pair[1]));
            partner.insert(pair[0], pair[1]);
            partner.insert(pair[1], pair[0]);
        }
    }
    // the arcs: from each crossing along its loop to the next one
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); loops.len()];
    for (i, c) in crossings.iter().enumerate() {
        order[c.lp].push(i);
    }
    let mut arc_from: HashMap<usize, usize> = HashMap::new();
    for o in &mut order {
        o.sort_by(|&a, &b| {
            let (a, b) = (&crossings[a], &crossings[b]);
            (a.use_, a.w).partial_cmp(&(b.use_, b.w)).unwrap()
        });
        for (i, &c) in o.iter().enumerate() {
            arc_from.insert(c, o[(i + 1) % o.len()]);
        }
    }
    // the pieces: an arc, the seam from its end, the arc from the seam's other end, ...
    let mut used: HashSet<usize> = HashSet::new();
    let mut pieces = Vec::new();
    let mut starts: Vec<usize> = arc_from.keys().copied().collect();
    starts.sort();
    for start in starts {
        if used.contains(&start) {
            continue;
        }
        let mut arcs = Vec::new();
        let mut at = start;
        loop {
            if !used.insert(at) || arcs.len() > crossings.len() {
                return None;
            }
            let end = arc_from[&at];
            arcs.push((at, end));
            at = partner[&end];
            if at == start {
                break;
            }
        }
        // every arc of the piece lies between two neighbouring cut lines
        let mut slab = None;
        for &(a, b) in &arcs {
            let s = arc_slab(&loops, &crossings, a, b, first)?;
            let s = if band { s.rem_euclid(2) } else { s };
            if slab.is_some_and(|k| k != s) {
                return None;
            }
            slab = Some(s);
        }
        pieces.push((slab?, arcs, Vec::new()));
    }
    // a band is two halves, or more pieces where a loop reaches from one cut line to the other
    if band && pieces.len() < 2 {
        return None;
    }
    // a loop that meets no cut line goes to the piece it lies in
    for (lp, o) in order.iter().enumerate() {
        if !o.is_empty() {
            continue;
        }
        if lp == outer {
            return None;
        }
        let (a, h) = (loops[lp][0].samples[0].1, loops[lp][0].samples[0].2);
        let holders: Vec<usize> = (0..pieces.len())
            .filter(|&i| {
                let mut outline = Vec::new();
                // the half of a band: every arc and the loop turned into its half turn
                let from = first + pieces[i].0 as f64 * PI;
                for &(x, y) in &pieces[i].1 {
                    let mut points = arc_points(&loops, &crossings, x, y);
                    if band {
                        let middle = points[points.len() / 2][0];
                        let turns = ((middle - from) / TAU).floor() * TAU;
                        points.iter_mut().for_each(|q| q[0] -= turns);
                    }
                    outline.extend(points);
                }
                let a = if band {
                    a - ((a - from) / TAU).floor() * TAU
                } else {
                    a
                };
                crate::geom::inside(&outline, [a, h])
            })
            .collect();
        let &[holder] = holders.as_slice() else {
            return None;
        };
        pieces[holder].2.push(lp);
    }
    let loops_uses = face
        .loops
        .iter()
        .map(|l| match l {
            Loop::Edges(uses) => uses.clone(),
            Loop::Vertex(_) => Vec::new(),
        })
        .collect();
    Some(FacePlan {
        face: f,
        crossings,
        pieces,
        seams,
        loops: loops_uses,
        frame,
        first,
    })
}

/// Whether a loop of the face may reach round more than a turn, from a quick look: the
/// vertices, the spline's control points (the polygon reaches at least as far round as its
/// curve) and the arcs' ends and middles.
fn may_wind(solid: &Solid, face: &crate::brep::Face, frame: &Frame) -> bool {
    face.loops.iter().any(|l| {
        let Loop::Edges(uses) = l else { return false };
        let (mut lo, mut hi, mut last) = (f64::INFINITY, f64::NEG_INFINITY, None::<f64>);
        let mut see = |p: V3| {
            let a = frame.angle(p);
            let a = last.map_or(a, |near| unwrap(a, near));
            last = Some(a);
            (lo, hi) = (lo.min(a), hi.max(a));
        };
        for &(e, along) in uses {
            let edge = &solid.edges[e];
            let mut points = vec![solid.points[edge.start]];
            match &solid.curves[edge.curve] {
                Curve::Spline { points: net, .. } if edge.forward => {
                    points.extend(net.iter().copied())
                }
                Curve::Spline { points: net, .. } => points.extend(net.iter().rev().copied()),
                Curve::Ellipse { .. } if edge.start != edge.end => {
                    if let Some(path) = path(solid, e) {
                        points.extend((1..8).map(|i| path.at(i as f64 / 8.0)));
                    }
                }
                _ => {}
            }
            points.push(solid.points[edge.end]);
            if !along {
                points.reverse();
            }
            points.into_iter().for_each(&mut see);
        }
        hi - lo > PI
    })
}

/// Whether the face may be a band with other loops, from a quick look: three loops or more,
/// two of them round the axis (followed by the vertices, the splines' control points and
/// eight points of each arc).
fn may_be_band(solid: &Solid, face: &crate::brep::Face, frame: &Frame) -> bool {
    if face.loops.len() < 3 {
        return false;
    }
    let round = |l: &Loop| {
        let Loop::Edges(uses) = l else { return false };
        let (mut turned, mut last) = (0.0, None::<f64>);
        let mut see = |p: V3| {
            let a = frame.angle(p);
            if let Some(near) = last {
                turned += unwrap(a, near) - near;
            }
            last = Some(a);
        };
        for &(e, along) in uses {
            let edge = &solid.edges[e];
            let mut points = vec![solid.points[edge.start]];
            match &solid.curves[edge.curve] {
                Curve::Spline { points: net, .. } if edge.forward => {
                    points.extend(net.iter().copied())
                }
                Curve::Spline { points: net, .. } => points.extend(net.iter().rev().copied()),
                Curve::Ellipse { .. } => {
                    if let Some(path) = path(solid, e) {
                        points.extend((1..8).map(|i| path.at(i as f64 / 8.0)));
                    }
                }
                Curve::Line { .. } => {}
            }
            points.push(solid.points[edge.end]);
            if !along {
                points.reverse();
            }
            points.into_iter().for_each(&mut see);
        }
        turned.abs() > PI
    };
    face.loops.iter().filter(|l| round(l)).count() == 2
}

/// The widest angle round the axis that the loops not `round` it leave free (2π with none).
fn free_ruling(loops: &[Vec<Use>], round: &[bool]) -> f64 {
    let mut taken = Vec::new();
    for (l, _) in loops.iter().zip(round).filter(|(_, r)| !**r) {
        let (lo, hi) = range(l);
        if hi - lo >= TAU {
            return 0.0;
        }
        // three times, a turn apart: the sweep then sees every gap that starts in one turn
        let a = lo.rem_euclid(TAU);
        for turn in [-TAU, 0.0, TAU] {
            taken.push((a + turn, a + turn + hi - lo));
        }
    }
    if taken.is_empty() {
        return TAU;
    }
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut reach = taken[0].1;
    let mut free: f64 = 0.0;
    for &(a, b) in &taken[1..] {
        if (0.0..TAU).contains(&reach) {
            free = free.max(a - reach);
        }
        reach = reach.max(b);
    }
    free
}

/// The lowest and highest unwrapped angle of a loop.
fn range(l: &[Use]) -> (f64, f64) {
    l.iter()
        .flat_map(|u| u.samples.iter().map(|s| s.1))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), a| {
            (lo.min(a), hi.max(a))
        })
}

/// The points (angle, height) of the arc of a loop from crossing `a` to crossing `b`.
fn arc_points(loops: &[Vec<Use>], crossings: &[Crossing], a: usize, b: usize) -> Vec<[f64; 2]> {
    let (ca, cb) = (&crossings[a], &crossings[b]);
    let l = &loops[ca.lp];
    let mut out = vec![[ca.angle, ca.height]];
    // each angle the nearest to the one before it: a rim of a band comes back a turn on
    let mut last = ca.angle;
    let mut push = |out: &mut Vec<[f64; 2]>, a: f64, h: f64| {
        last = unwrap(a, last);
        out.push([last, h]);
    };
    let (mut i, mut w) = (ca.use_, ca.w);
    loop {
        let to = if i == cb.use_ && cb.w > w { cb.w } else { 2.0 };
        for s in l[i].samples.iter().filter(|s| s.0 > w && s.0 < to) {
            push(&mut out, s.1, s.2);
        }
        if to < 2.0 {
            break;
        }
        i = (i + 1) % l.len();
        w = -1.0;
        if i == cb.use_ && cb.w <= 0.0 {
            break;
        }
    }
    push(&mut out, cb.angle, cb.height);
    out
}

/// The slab (the cut line below it) an arc lies in, or `None` when it leaves it.
fn arc_slab(
    loops: &[Vec<Use>],
    crossings: &[Crossing],
    a: usize,
    b: usize,
    first: f64,
) -> Option<i64> {
    let points = arc_points(loops, crossings, a, b);
    let inner = &points[1..points.len() - 1];
    // the slab is the one between the arc's two lines, or beside the one line it returns to
    let probe = inner
        .first()
        .map_or((points[0][0] + points[points.len() - 1][0]) / 2.0, |p| p[0]);
    let slab = ((probe - first) / PI).floor() as i64;
    let (lo, hi) = (first + slab as f64 * PI, first + (slab + 1) as f64 * PI);
    inner
        .iter()
        .all(|p| p[0] >= lo - 1e-9 && p[0] <= hi + 1e-9)
        .then_some(slab)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Edge, Face};

    /// A cone frustum about z (radius `r0` at z = 0, `r1` at z = `h`; a cylinder when they
    /// are equal) whose side is two faces between two helices that run from the bottom circle
    /// to the top one through `turns` turns, the second half a turn round from the first.
    /// Each side face reaches round `turns` + ½ turns. The helices are cubic splines through
    /// points on the helix with its tangents there (`per_turn` pieces a turn), so they lie on
    /// the surface within a few 1e-7 mm; the shape is the frustum whatever their course.
    pub(crate) fn frustum(r0: f64, r1: f64, h: f64, turns: f64, phase: f64) -> Solid {
        let per_turn = 96;
        let total = turns * TAU;
        let radius = |z: f64| r0 + (r1 - r0) * z / h;
        let helix = |from: f64| -> Curve {
            let point = |t: f64| {
                let (z, a) = (h * t / total, from + t);
                [radius(z) * a.cos(), radius(z) * a.sin(), z]
            };
            let tangent = |t: f64| {
                let (z, a) = (h * t / total, from + t);
                let dr = (r1 - r0) / total;
                [
                    dr * a.cos() - radius(z) * a.sin(),
                    dr * a.sin() + radius(z) * a.cos(),
                    h / total,
                ]
            };
            let n = (turns * per_turn as f64).ceil() as usize;
            let step = total / n as f64;
            let mut points = vec![point(0.0)];
            for i in 0..n {
                let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
                points.push(add(point(a), mul(tangent(a), step / 3.0)));
                points.push(sub(point(b), mul(tangent(b), step / 3.0)));
                points.push(point(b));
            }
            let mut multiplicities = vec![3; n + 1];
            multiplicities[0] = 4;
            multiplicities[n] = 4;
            Curve::Spline {
                degree: 3,
                knots: (0..=n).map(|i| i as f64 * step).collect(),
                multiplicities,
                points,
                weights: None,
                closed: false,
                tolerance: 1e-6,
            }
        };
        let circle = |z: f64| Curve::Ellipse {
            centre: [0.0, 0.0, z],
            normal: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: radius(z),
            ratio: 1.0,
        };
        let on = |z: f64, a: f64| [radius(z) * a.cos(), radius(z) * a.sin(), z];
        let mut s = Solid::default();
        // v0, v1: the helices' starts; v2, v3: their ends
        s.points = vec![
            on(0.0, phase),
            on(0.0, phase + PI),
            on(h, phase + total),
            on(h, phase + total + PI),
        ];
        s.curves = vec![circle(0.0), circle(h), helix(phase), helix(phase + PI)];
        let edge = |start, end, curve| Edge {
            start,
            end,
            curve,
            forward: true,
        };
        // e0, e1: bottom arcs; e2, e3: top arcs; e4, e5: the helices
        s.edges = vec![
            edge(0, 1, 0),
            edge(1, 0, 0),
            edge(2, 3, 1),
            edge(3, 2, 1),
            edge(0, 2, 2),
            edge(1, 3, 3),
        ];
        s.inner = vec![[[0.0; 3]; 3]; 6];
        let slope = (r1 - r0) / h;
        let (sine, cosine) = (
            slope / (1.0 + slope * slope).sqrt(),
            1.0 / (1.0 + slope * slope).sqrt(),
        );
        s.surfaces = vec![
            Surface::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, -1.0],
                u: [1.0, 0.0, 0.0],
            },
            Surface::Plane {
                origin: [0.0, 0.0, h],
                normal: [0.0, 0.0, 1.0],
                u: [1.0, 0.0, 0.0],
            },
            Surface::Cone {
                centre: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                major: [1.0, 0.0, 0.0],
                radius: r0,
                ratio: 1.0,
                sine,
                cosine,
            },
        ];
        let face = |surface, uses: Vec<(usize, bool)>| Face {
            surface,
            forward: true,
            loops: vec![Loop::Edges(uses)],
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        };
        s.faces = vec![
            face(0, vec![(1, false), (0, false)]),
            face(1, vec![(2, true), (3, true)]),
            face(2, vec![(0, true), (5, true), (2, false), (4, false)]),
            face(2, vec![(1, true), (4, true), (3, false), (5, false)]),
        ];
        s.solids = vec![vec![0, 1, 2, 3]];
        s
    }

    /// Every loop of every piece is closed, each part starting where the one before it
    /// ends; every piece lies within half a turn; every seam is used once each way.
    fn check(s: &Solid, plan: &Plan) {
        let frame = Frame {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
        };
        let mut seam_uses: HashMap<(usize, bool), usize> = HashMap::new();
        for pieces in plan.faces.values() {
            for piece in pieces {
                for l in &piece.loops {
                    for (i, &part) in l.iter().enumerate() {
                        let next = l[(i + 1) % l.len()];
                        assert_eq!(
                            plan.ends(s, part).1,
                            plan.ends(s, next).0,
                            "loop not closed"
                        );
                        if let Part::Seam { seam, along } = part {
                            *seam_uses.entry((seam, along)).or_default() += 1;
                        }
                    }
                    // the vertices stay within the half turn away from the reference
                    let back = frame.angle(piece.reference);
                    for &part in l {
                        let p = plan.point(s, plan.ends(s, part).0);
                        let off = unwrap(frame.angle(p), back + PI) - back;
                        assert!(
                            (PI / 2.0 - 1e-9..=1.5 * PI + 1e-9).contains(&off),
                            "piece wider than half a turn"
                        );
                    }
                }
            }
        }
        for seam in 0..plan.seams.len() {
            assert_eq!(
                (seam_uses.get(&(seam, true)), seam_uses.get(&(seam, false))),
                (Some(&1), Some(&1))
            );
        }
        // the cut points lie on their edges' curves at a cut angle
        for (&e, cuts) in &plan.cuts {
            for &p in cuts {
                // from chords 1/64 of a knot span long: up to 1.3e-6 mm short of the curve
                let d = crate::brep::distance_from_curve(&s.curves[s.edges[e].curve], p);
                assert!(d < 2e-6, "cut of edge {e} {d} mm off its curve");
            }
        }
    }

    /// A solid with a face written in pieces keeps the uncertainty of an exact file: the
    /// pieces' edges are shorter than the stored ones `step::uncertainty` goes by.
    #[test]
    fn a_face_in_pieces_keeps_the_uncertainty() {
        let mut s = frustum(10.0, 10.0, 12.0, 2.0, 0.3);
        s.edge_off = 0.002;
        assert_eq!(crate::step::uncertainty(&s), crate::step::UNCERTAINTY);
        assert!(crate::step::write(&s, "band").contains("LENGTH_MEASURE(1.E-5),"));
    }

    #[test]
    fn helical_band_on_a_cylinder_in_half_turns() {
        // helices of 2 turns: each side face reaches round 2.5 turns, from 0.3 rad on
        let s = frustum(10.0, 10.0, 12.0, 2.0, 0.3);
        let plan = super::plan(&s, &HashSet::new());
        // cut at 0 + kπ: π to 5π for the first face, 2π to 5π and 6π for the second
        assert_eq!(plan.faces.len(), 2);
        assert_eq!(plan.faces[&2].len(), 6);
        assert_eq!(plan.faces[&3].len(), 6);
        assert_eq!(plan.seams.len(), 10);
        // a cut line runs through both faces: the cut on the helix between them is one; each
        // helix is cut on four lines, each arc once
        assert_eq!(plan.cuts[&4].len(), 4);
        assert_eq!(plan.cuts[&5].len(), 4);
        assert_eq!(plan.cuts.values().map(|c| c.len()).sum::<usize>(), 12);
        check(&s, &plan);
        for (&e, cuts) in &plan.cuts {
            for &p in cuts {
                let a = p[1].atan2(p[0]).rem_euclid(PI);
                assert!(a.min(PI - a) < 1e-12, "edge {e} cut at {a}");
            }
        }
    }

    #[test]
    fn helical_band_on_a_cone_in_half_turns() {
        let s = frustum(10.0, 6.0, 12.0, 2.0, 0.3);
        let plan = super::plan(&s, &HashSet::new());
        assert_eq!(plan.faces.len(), 2);
        assert_eq!(plan.faces[&2].len(), 6);
        assert_eq!(plan.faces[&3].len(), 6);
        check(&s, &plan);
        // a cut line near a vertex moves: the helices start at 0, so the cuts go to 1/64 turn
        let s = frustum(10.0, 6.0, 12.0, 2.0, 0.0);
        let plan = super::plan(&s, &HashSet::new());
        assert_eq!(plan.faces[&2].len(), 6);
        check(&s, &plan);
        let p = plan.cuts[&4][0];
        assert!((p[1].atan2(p[0]).rem_euclid(PI) - PI / 64.0).abs() < 1e-12);
    }

    #[test]
    fn faces_of_a_turn_or_less_stay_whole() {
        // helices of half a turn: the side faces reach round one turn
        let s = frustum(10.0, 10.0, 12.0, 0.5, 0.3);
        assert_eq!(super::plan(&s, &HashSet::new()), Plan::default());
        // an edge written otherwise keeps its faces whole
        let s = frustum(10.0, 10.0, 12.0, 2.0, 0.3);
        assert!(!super::plan(&s, &HashSet::from([4])).faces.contains_key(&2));
    }

    /// The wall of a tube about z (radius 10, z from 0 to 10) as one face: its two rims, each
    /// a whole circle on one vertex, and a window per (angle from, angle to, z from, z to):
    /// two rulings and two arcs. No other face is made.
    fn wall(windows: &[(f64, f64, f64, f64)]) -> Solid {
        let r = 10.0;
        let circle = |z: f64| Curve::Ellipse {
            centre: [0.0, 0.0, z],
            normal: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: r,
            ratio: 1.0,
        };
        let on = |a: f64, z: f64| [r * a.cos(), r * a.sin(), z];
        let mut s = Solid::default();
        // one vertex per place
        let vertex = |s: &mut Solid, p: V3| {
            s.points.iter().position(|q| *q == p).unwrap_or_else(|| {
                s.points.push(p);
                s.points.len() - 1
            })
        };
        let edge = |s: &mut Solid, from: V3, to: Option<V3>, curve: Curve| {
            let start = vertex(s, from);
            let end = to.map_or(start, |to| vertex(s, to));
            s.curves.push(curve);
            s.edges.push(Edge {
                start,
                end,
                curve: s.curves.len() - 1,
                forward: true,
            });
            s.edges.len() - 1
        };
        let bottom = edge(&mut s, on(0.3, 0.0), None, circle(0.0));
        let top = edge(&mut s, on(0.3, 10.0), None, circle(10.0));
        let mut loops = vec![
            Loop::Edges(vec![(bottom, true)]),
            Loop::Edges(vec![(top, false)]),
        ];
        for &(a0, a1, z0, z1) in windows {
            let line = |a: f64| Curve::Line {
                origin: on(a, z0),
                direction: [0.0, 0.0, 1.0],
            };
            let up = edge(&mut s, on(a0, z0), Some(on(a0, z1)), line(a0));
            let over = edge(&mut s, on(a0, z1), Some(on(a1, z1)), circle(z1));
            let down = edge(&mut s, on(a1, z0), Some(on(a1, z1)), line(a1));
            let under = edge(&mut s, on(a0, z0), Some(on(a1, z0)), circle(z0));
            // a hole: clockwise seen from outside
            loops.push(Loop::Edges(vec![
                (up, true),
                (over, true),
                (down, false),
                (under, false),
            ]));
        }
        s.inner = vec![[[0.0; 3]; 3]; s.edges.len()];
        s.surfaces = vec![Surface::Cone {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: r,
            ratio: 1.0,
            sine: 0.0,
            cosine: 1.0,
        }];
        s.faces = vec![Face {
            surface: 0,
            forward: true,
            loops,
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        }];
        s
    }

    /// SolidCraft 0.52.0 refuses a band whose other loops leave no ruling free from rim to rim
    /// ("a band whose other loops leave its seam no angle") and reads its two halves (the
    /// tube of out/scratch's repro: 879.645943 mm³ by hand and measured).
    #[test]
    fn band_without_a_free_ruling_in_half_turns() {
        let deg = PI / 180.0;
        // two windows that take every angle between them: -100 to 100 and 80 to 280 degrees
        let s = wall(&[
            (-100.0 * deg, 100.0 * deg, 2.0, 4.0),
            (80.0 * deg, 280.0 * deg, 6.0, 8.0),
        ]);
        let plan = super::plan(&s, &HashSet::new());
        assert_eq!(plan.faces.len(), 1);
        assert_eq!(plan.faces[&0].len(), 2);
        // on each cut line a seam from the bottom rim to a window and one on to the top rim
        assert_eq!(plan.seams.len(), 4);
        // each rim is cut twice, each window on its two arcs
        assert_eq!(plan.cuts[&0].len(), 2);
        assert_eq!(plan.cuts[&1].len(), 2);
        assert_eq!(plan.cuts.values().map(|c| c.len()).sum::<usize>(), 8);
        check(&s, &plan);
        // every piece is one loop here: no window lies inside a half
        assert!(plan.faces[&0].iter().all(|piece| piece.loops.len() == 1));
        // a window inside one half is a loop of that half's piece
        let s = wall(&[
            (-100.0 * deg, 100.0 * deg, 2.0, 4.0),
            (80.0 * deg, 280.0 * deg, 6.0, 8.0),
            (20.0 * deg, 40.0 * deg, 8.5, 9.5),
        ]);
        let plan = super::plan(&s, &HashSet::new());
        let mut loops: Vec<usize> = plan.faces[&0].iter().map(|p| p.loops.len()).collect();
        loops.sort();
        assert_eq!(loops, [1, 2]);
        check(&s, &plan);
    }

    #[test]
    fn band_with_a_free_ruling_stays_whole() {
        let deg = PI / 180.0;
        // a ruling at 110 degrees is free; so is one in a gap of a thousandth of a degree
        for from in [120.0, 100.001] {
            let s = wall(&[
                (-100.0 * deg, 100.0 * deg, 2.0, 4.0),
                (from * deg, 260.0 * deg, 6.0, 8.0),
            ]);
            assert_eq!(super::plan(&s, &HashSet::new()), Plan::default());
        }
        // a band without other loops
        assert_eq!(super::plan(&wall(&[]), &HashSet::new()), Plan::default());
    }

    /// Writes the two solids of the tests above as STEP into the folder `WINDING_STEP_DIR`
    /// (tests/test_winding.py measures them with solidcraft-cli).
    #[test]
    #[ignore]
    fn write_winding_bands() {
        let dir = std::env::var("WINDING_STEP_DIR").expect("WINDING_STEP_DIR");
        for (name, r1) in [("cylinder", 10.0), ("cone", 6.0)] {
            let text = crate::step::write(&frustum(10.0, r1, 12.0, 2.0, 0.3), name);
            std::fs::write(format!("{dir}/{name}.step"), text).unwrap();
        }
    }
}
#[cfg(test)]
mod same {
    #[test]
    fn fast_is_spline_point() {
        let s = super::tests::frustum(10.0, 6.0, 12.0, 2.0, 0.3);
        let c = &s.curves[2];
        let f = super::Spline::of(c).unwrap();
        for i in 0..1000 {
            let t = i as f64 * 0.0137;
            assert_eq!(f.at(t), c.spline_point(t).unwrap(), "{t}");
        }
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let c = crate::brep::Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0, 2.0],
            multiplicities: vec![3, 2, 3],
            points: vec![
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.1],
                [0.0, 1.0, 0.2],
                [-1.0, 1.0, 0.3],
                [-1.0, 0.0, 0.4],
            ],
            weights: Some(vec![1.0, w, 1.0, w, 1.0]),
            closed: false,
            tolerance: 0.0,
        };
        let f = super::Spline::of(&c).unwrap();
        for i in 0..=1000 {
            let t = i as f64 * 0.002;
            assert_eq!(f.at(t), c.spline_point(t).unwrap(), "{t}");
        }
    }
}

#[cfg(test)]
mod across {
    use super::*;

    /// A part of a closed spline across its ends is the same curve: a circle of radius 5 as
    /// a closed rational spline (knots 0 to 4), from 3.25 on through its end to 4.5.
    #[test]
    fn a_piece_across_the_ends_of_a_closed_spline() {
        let d = 5.0 * std::f64::consts::SQRT_2;
        let ring = [
            [5.0, 0.0],
            [d, d],
            [0.0, 5.0],
            [-d, d],
            [-5.0, 0.0],
            [-d, -d],
            [0.0, -5.0],
            [d, -d],
            [5.0, 0.0],
        ];
        let circle = Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0, 2.0, 3.0, 4.0],
            multiplicities: vec![3, 2, 2, 2, 3],
            points: ring.iter().map(|p| [p[0], p[1], 1.0]).collect(),
            weights: Some(
                (0..9)
                    .map(|i| if i % 2 == 0 { 1.0 } else { 0.5_f64.sqrt() })
                    .collect(),
            ),
            closed: true,
            tolerance: 0.0,
        };
        for (a, b) in [(3.25, 4.5), (4.5, 3.25), (-0.75, 0.5)] {
            let piece = spline_between(&circle, a, b).unwrap();
            let Curve::Spline { knots, .. } = &piece else {
                unreachable!()
            };
            assert_eq!((knots[0], knots[knots.len() - 1]), (3.25, 4.5));
            for i in 0..=50 {
                let t = 3.25 + 1.25 * i as f64 / 50.0;
                let (p, q) = (
                    piece.spline_point(t).unwrap(),
                    circle
                        .spline_point(if t > 4.0 { t - 4.0 } else { t })
                        .unwrap(),
                );
                assert!(len(sub(p, q)) < 1e-12, "{t}: {p:?} {q:?}");
            }
        }
        // inside the range it is the part as before
        assert_eq!(
            spline_between(&circle, 1.5, 2.5),
            spline_inside(&circle, 1.5, 2.5)
        );
    }
}

#[cfg(test)]
mod between {
    use super::*;

    #[test]
    fn a_piece_of_a_spline_is_the_same_curve() {
        let s = tests::frustum(10.0, 6.0, 12.0, 2.0, 0.3);
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let rational = Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0, 2.0],
            multiplicities: vec![3, 2, 3],
            points: vec![
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.1],
                [0.0, 1.0, 0.2],
                [-1.0, 1.0, 0.3],
                [-1.0, 0.0, 0.4],
            ],
            weights: Some(vec![1.0, w, 1.0, w, 1.0]),
            closed: false,
            tolerance: 0.0,
        };
        for (curve, a, b) in [
            (&s.curves[2], 1.234, 7.5),
            (&s.curves[2], 0.0, 3.0),
            (&rational, 0.3, 1.0),
            (&rational, 1.7, 0.25),
        ] {
            let piece = spline_between(curve, a, b).unwrap();
            let (whole, part) = (Spline::of(curve).unwrap(), Spline::of(&piece).unwrap());
            let Curve::Spline { knots, .. } = &piece else {
                unreachable!()
            };
            let (lo, hi) = (a.min(b), a.max(b));
            assert_eq!((knots[0], *knots.last().unwrap()), (lo, hi));
            for i in 0..=100 {
                let t = lo + (hi - lo) * i as f64 / 100.0;
                assert!(len(sub(whole.at(t), part.at(t))) < 1e-12, "{t}");
            }
        }
        // a cut a rounding off a knot is cut at the knot: no knot span of almost nothing
        let Some(Curve::Spline {
            knots,
            multiplicities,
            ..
        }) = spline_between(&rational, 0.3, 1.0 + 2e-16)
        else {
            unreachable!()
        };
        assert_eq!((knots, multiplicities), (vec![0.3, 1.0], vec![3, 3]));
    }
}
