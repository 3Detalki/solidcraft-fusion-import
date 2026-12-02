//! Where the axis of a hole meets the bodies the file had just before the hole
//! (docs/inventor/MAPPING.md "Hole", "Where a hole starts").
//!
//! Inventor drills from the plane of the hole's centre; SolidCraft's hole starts where its
//! axis enters the body. The two are the same hole when there is material right behind the
//! plane at the centre, on a face. Told from the faces the axis passes through (flat ones and
//! those on round cylinders and cones): each is a way into the material or out of it. Lengths
//! are mm.

use crate::brep::{Loop, Solid, Surface};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};
use crate::winding::edge_points;

/// Two heights along the axis, or a point and an edge, closer than this are the same.
pub const ON: f64 = 1e-6;
/// A direction counts as along a plane (or along an axis) within this.
const ALONG: f64 = 1e-9;
/// How far the chords that stand for an arc run from it, as a share of its radius (a point
/// every 5 degrees: 1 - cos 2.5° is 0.00095).
const SAG: f64 = 1e-3;
/// A face lies across the axis when its normal there is along the axis within this (as
/// 1 - cosine: a thousandth of a radian).
const LEVEL: f64 = 5e-7;

/// What lies at the centre of a hole, just behind the plane it is drilled from.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// The centre lies on a face of a body, the material behind it.
    Face,
    /// The centre lies inside a body: the plane runs through the material there.
    Inside,
    /// Air. `enters`: how far behind the plane the axis enters a body, `None` when it never
    /// does. `beside`: a body reaches into the cylinder of the hole between the plane and
    /// there (anywhere behind the plane when the axis never enters) with another face than
    /// the one the axis enters by, or that face is round and does not lie across the axis.
    Air { enters: Option<f64>, beside: bool },
    /// Not told: why.
    Unknown(&'static str),
}

enum Shape {
    Plane {
        origin: V3,
        outward: V3,
    },
    /// A round cylinder (`slope` 0) or cone: at the height h above `centre` along `axis` the
    /// radius is `radius` + h · `slope`. The normal of the surface is `cosine` times the
    /// direction away from the axis less `sine` times the axis; the face looks that way when
    /// `forward`.
    Cone {
        centre: V3,
        axis: V3,
        radius: f64,
        slope: f64,
        sine: f64,
        cosine: f64,
        forward: bool,
    },
    Other,
}

struct FaceData {
    shape: Shape,
    /// The loops as closed lines of chords.
    loops: Vec<Vec<V3>>,
    low: V3,
    high: V3,
    /// How far the chords may run from the edges.
    band: f64,
    /// An edge could not be followed on its curve: the chords are rough.
    rough: bool,
}

/// The faces of the bodies before a hole, ready to be asked about each centre.
pub struct Bodies {
    faces: Vec<FaceData>,
}

enum Where {
    Inside,
    Outside,
    OnEdge,
}

impl FaceData {
    /// Where the point `q` of the face's plane lies: by the crossings of a ray with the loops.
    fn classify(&self, q: V3, outward: V3) -> Where {
        let seed = if outward[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let Some(u) = unit(cross(outward, seed)) else {
            return Where::OnEdge;
        };
        let v = cross(outward, u);
        let flat = |p: V3| {
            let d = sub(p, q);
            [dot(d, u), dot(d, v)]
        };
        let mut inside = false;
        let mut nearest = f64::INFINITY;
        for l in &self.loops {
            for i in 0..l.len() {
                let ([x1, y1], [x2, y2]) = (flat(l[i]), flat(l[(i + 1) % l.len()]));
                if (y1 > 0.0) != (y2 > 0.0) && 0.0 < x1 + (0.0 - y1) * (x2 - x1) / (y2 - y1) {
                    inside = !inside;
                }
                let (dx, dy) = (x2 - x1, y2 - y1);
                let length = dx * dx + dy * dy;
                let s = if length > 0.0 {
                    (-(x1 * dx + y1 * dy) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                nearest = nearest.min((x1 + s * dx).hypot(y1 + s * dy));
            }
        }
        if nearest <= self.band {
            Where::OnEdge
        } else if inside {
            Where::Inside
        } else {
            Where::Outside
        }
    }

    /// Where the point `p` of the face's cylinder or cone (about `axis` through `centre`;
    /// `away`: from the axis to `p`) lies: by the crossings of the loops with the line of the
    /// surface from `p` on along the axis.
    fn on_round(&self, p: V3, centre: V3, axis: V3, away: V3) -> Where {
        let side = cross(axis, away);
        // the angle round the axis from `p`, and the height above it
        let place = |q: V3| {
            let v = sub(q, centre);
            (dot(v, side).atan2(dot(v, away)), dot(sub(q, p), axis))
        };
        let mut inside = false;
        let mut nearest = f64::INFINITY;
        for l in &self.loops {
            for i in 0..l.len() {
                let (q1, q2) = (l[i], l[(i + 1) % l.len()]);
                let ((a1, h1), (a2, h2)) = (place(q1), place(q2));
                if (a1 > 0.0) != (a2 > 0.0)
                    && (a1 - a2).abs() < std::f64::consts::PI
                    && h1 + (h2 - h1) * a1 / (a1 - a2) > 0.0
                {
                    inside = !inside;
                }
                let (e, w) = (sub(q2, q1), sub(p, q1));
                let length = dot(e, e);
                let s = if length > 0.0 {
                    (dot(w, e) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let gap = sub(w, mul(e, s));
                nearest = nearest.min(dot(gap, gap).sqrt());
            }
        }
        if nearest <= self.band {
            Where::OnEdge
        } else if inside {
            Where::Inside
        } else {
            Where::Outside
        }
    }

    /// Whether a face on a round cylinder reaches with its inside (no edge) nearer than
    /// `radius` to the line through `c` along `d` at a height from `low` to `high` along it:
    /// asked of points of the cylinder near that line.
    fn bulges_in(&self, c: V3, d: V3, radius: f64, low: f64, high: f64) -> bool {
        let Shape::Cone {
            centre,
            axis,
            radius: round,
            slope,
            ..
        } = self.shape
        else {
            return false;
        };
        if slope != 0.0 || self.rough {
            return false;
        }
        let inside = |p: V3| {
            let v = sub(p, c);
            let h = dot(v, d);
            let off = sub(v, mul(d, h));
            if h < low || h > high || dot(off, off) >= radius * radius {
                return false;
            }
            let w = sub(p, centre);
            match unit(sub(w, mul(axis, dot(w, axis)))) {
                Some(away) => matches!(self.on_round(p, centre, axis, away), Where::Inside),
                None => false,
            }
        };
        let along = dot(axis, d);
        if along.abs() > 1.0 - ALONG {
            let w = sub(centre, c);
            // side by side: the line of the cylinder nearest to the axis, at some heights
            let off = sub(w, mul(d, dot(w, d)));
            let Some(to) = unit(off) else {
                return false;
            };
            let near = add(add(c, off), mul(to, -round));
            let (from, until) = (
                dot(sub(self.low, c), d)
                    .min(dot(sub(self.high, c), d))
                    .max(low),
                dot(sub(self.low, c), d)
                    .max(dot(sub(self.high, c), d))
                    .min(high),
            );
            if until < from || !until.is_finite() || !from.is_finite() {
                return false;
            }
            return (0..=8)
                .any(|i| inside(add(near, mul(d, from + (until - from) * i as f64 / 8.0))));
        }
        if !self.in_reach(c, d, radius) {
            return false;
        }
        // on each line of the cylinder, a step of 5 degrees apart, the point nearest to the
        // axis
        let Some(u) = unit(cross(axis, d)) else {
            return false;
        };
        let v = cross(axis, u);
        let k = 1.0 - along * along;
        (0..72).any(|i| {
            let a = i as f64 * std::f64::consts::TAU / 72.0;
            let from = add(centre, mul(add(mul(u, a.cos()), mul(v, a.sin())), round));
            let w = sub(from, c);
            inside(add(from, mul(axis, (dot(w, d) * along - dot(w, axis)) / k)))
        })
    }

    /// Whether the line through `c` along `d` passes the box around the face's edges, made
    /// larger by `more`.
    fn in_reach(&self, c: V3, d: V3, more: f64) -> bool {
        let (mut from, mut to) = (f64::NEG_INFINITY, f64::INFINITY);
        for i in 0..3 {
            let (lo, hi) = (self.low[i] - more, self.high[i] + more);
            if d[i].abs() < 1e-12 {
                if c[i] < lo || c[i] > hi {
                    return false;
                }
            } else {
                let (a, b) = ((lo - c[i]) / d[i], (hi - c[i]) / d[i]);
                from = from.max(a.min(b));
                to = to.min(a.max(b));
            }
        }
        from <= to
    }
}

impl Bodies {
    pub fn of(solids: &[Solid]) -> Bodies {
        let mut faces = Vec::new();
        for solid in solids {
            for face in &solid.faces {
                let Some(surface) = solid.surfaces.get(face.surface) else {
                    continue;
                };
                let mut data = FaceData {
                    shape: Shape::Other,
                    loops: Vec::new(),
                    low: [f64::INFINITY; 3],
                    high: [f64::NEG_INFINITY; 3],
                    band: ON,
                    rough: false,
                };
                for l in &face.loops {
                    let uses = match l {
                        Loop::Edges(uses) => uses,
                        Loop::Vertex(v) => {
                            if let Some(p) = solid.points.get(*v) {
                                data.loops.push(vec![*p]);
                            }
                            continue;
                        }
                    };
                    let mut line: Vec<V3> = Vec::new();
                    for &(e, along) in uses {
                        let Some(edge) = solid.edges.get(e) else {
                            data.rough = true;
                            continue;
                        };
                        let mut points = match edge_points(solid, e) {
                            Some(points) => points,
                            None => {
                                data.rough = true;
                                let inner = solid.inner.get(e).copied().unwrap_or([[0.0; 3]; 3]);
                                match (solid.points.get(edge.start), solid.points.get(edge.end)) {
                                    (Some(a), Some(b)) if solid.inner.get(e).is_some() => {
                                        vec![*a, inner[0], inner[1], inner[2], *b]
                                    }
                                    _ => Vec::new(),
                                }
                            }
                        };
                        match solid.curves.get(edge.curve) {
                            Some(crate::brep::Curve::Line { .. }) => {}
                            Some(crate::brep::Curve::Ellipse { radius, ratio, .. }) => {
                                data.band = data.band.max(radius.abs() * ratio.max(1.0) * SAG);
                            }
                            _ => {
                                let longest = points
                                    .windows(2)
                                    .map(|w| dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt())
                                    .fold(0.0, f64::max);
                                data.band = data.band.max(longest * 0.1);
                            }
                        }
                        if !along {
                            points.reverse();
                        }
                        // the end of one edge is the start of the next
                        points.pop();
                        line.extend(points);
                    }
                    data.loops.push(line);
                }
                for p in data.loops.iter().flatten() {
                    for i in 0..3 {
                        data.low[i] = data.low[i].min(p[i]);
                        data.high[i] = data.high[i].max(p[i]);
                    }
                }
                let grow = |data: &mut FaceData, by: f64| {
                    for i in 0..3 {
                        data.low[i] -= by;
                        data.high[i] += by;
                    }
                };
                match surface {
                    Surface::Plane { origin, normal, .. } => {
                        if let Some(n) = unit(*normal) {
                            data.shape = Shape::Plane {
                                origin: *origin,
                                outward: if face.forward { n } else { mul(n, -1.0) },
                            };
                        }
                    }
                    Surface::Cone {
                        centre,
                        axis,
                        radius,
                        ratio,
                        sine,
                        cosine,
                        ..
                    } if (ratio - 1.0).abs() < 1e-12 && cosine.abs() > 1e-9 && *radius > 0.0 => {
                        if let Some(axis) = unit(*axis) {
                            data.shape = Shape::Cone {
                                centre: *centre,
                                axis,
                                radius: *radius,
                                slope: sine / cosine,
                                sine: *sine,
                                cosine: *cosine,
                                forward: face.forward,
                            };
                        }
                    }
                    Surface::Cone { .. } => {}
                    // faces that can reach beyond the box of their edges
                    Surface::Sphere { radius, .. } => grow(&mut data, radius.abs()),
                    Surface::Torus { minor, .. } => grow(&mut data, minor.abs()),
                    Surface::Spline(net) => {
                        for p in &net.points {
                            for i in 0..3 {
                                data.low[i] = data.low[i].min(p[i]);
                                data.high[i] = data.high[i].max(p[i]);
                            }
                        }
                    }
                }
                faces.push(data);
            }
        }
        Bodies { faces }
    }

    /// What lies at `centre` just behind the plane through it across `direction` (unit), the
    /// way a hole of `radius` is drilled.
    pub fn start(&self, centre: V3, direction: V3, radius: f64) -> Start {
        let (c, d) = (centre, direction);
        // (height along the axis, into the material, the face is flat or lies across the
        // axis there)
        let mut hits: Vec<(f64, bool, bool)> = Vec::new();
        for f in &self.faces {
            if f.loops.is_empty() {
                continue;
            }
            match f.shape {
                Shape::Plane { origin, outward } if !f.rough => {
                    let across = dot(outward, d);
                    if across.abs() < ALONG {
                        // the axis runs along the plane: beside the face, or in it
                        if dot(sub(c, origin), outward).abs() > ON {
                            continue;
                        }
                        let side = cross(outward, d);
                        let sides = f
                            .loops
                            .iter()
                            .flatten()
                            .map(|p| dot(sub(*p, c), side))
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| {
                                (lo.min(s), hi.max(s))
                            });
                        if sides.0 <= f.band && sides.1 >= -f.band {
                            return Start::Unknown("its axis runs in a face of the body");
                        }
                        continue;
                    }
                    let t = dot(sub(origin, c), outward) / across;
                    match f.classify(add(c, mul(d, t)), outward) {
                        // a flat face that rises beside the axis is no other than itself
                        Where::Inside => hits.push((t, across < 0.0, true)),
                        Where::Outside => {}
                        Where::OnEdge => {
                            return Start::Unknown("its axis passes through an edge of the body")
                        }
                    }
                }
                Shape::Cone {
                    centre,
                    axis,
                    radius,
                    slope,
                    sine,
                    cosine,
                    forward,
                } if !f.rough => {
                    if !f.in_reach(c, d, ON) {
                        continue;
                    }
                    // |wp + t dp|² = (radius + slope (wa + t da))²
                    let w = sub(c, centre);
                    let (wa, da) = (dot(w, axis), dot(d, axis));
                    let (wp, dp) = (sub(w, mul(axis, wa)), sub(d, mul(axis, da)));
                    let r0 = radius + slope * wa;
                    let qa = dot(dp, dp) - slope * slope * da * da;
                    let qb = dot(wp, dp) - slope * r0 * da;
                    let qc = dot(wp, wp) - r0 * r0;
                    let grazing = Start::Unknown("its axis runs along a round face of the body");
                    if qa.abs() < ALONG {
                        // along the cylinder's axis, or along a line of the cone
                        if slope == 0.0 && qc.abs() > 2.0 * radius * ON.max(f.band) {
                            continue;
                        }
                        return grazing;
                    }
                    let disc = qb * qb - qa * qc;
                    if disc.abs() <= (qa * 2.0 * radius * ON).abs() {
                        return grazing;
                    }
                    if disc < 0.0 {
                        continue;
                    }
                    for sign in [-1.0, 1.0] {
                        let t = (-qb + sign * disc.sqrt()) / qa;
                        let p = add(c, mul(d, t));
                        let v = sub(p, centre);
                        let h = dot(v, axis);
                        let off = sub(v, mul(axis, h));
                        // the other half of a double cone, or its tip
                        if radius + slope * h <= ON {
                            if (radius + slope * h).abs() <= ON && f.in_reach(p, d, ON) {
                                return grazing;
                            }
                            continue;
                        }
                        let Some(away) = unit(off) else {
                            return grazing;
                        };
                        match f.on_round(p, centre, axis, away) {
                            Where::Outside => continue,
                            Where::OnEdge => {
                                return Start::Unknown(
                                    "its axis passes through an edge of the body",
                                )
                            }
                            Where::Inside => {}
                        }
                        let normal = sub(mul(away, cosine), mul(axis, sine));
                        let outward = if forward { normal } else { mul(normal, -1.0) };
                        let across = dot(outward, d);
                        if across.abs() < 1e-6 {
                            return grazing;
                        }
                        hits.push((t, across < 0.0, across.abs() > 1.0 - LEVEL));
                    }
                }
                _ => {
                    if f.in_reach(c, d, ON) {
                        return Start::Unknown(
                            "its axis passes a face of the body that is neither flat nor on a \
                             round cylinder or cone",
                        );
                    }
                }
            }
        }
        // out of one body and into the next at the same height: out first
        hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let alternate = hits.windows(2).all(|w| w[0].1 != w[1].1)
            && hits.first().is_none_or(|h| h.1)
            && hits.last().is_none_or(|h| !h.1);
        if !alternate {
            return Start::Unknown("the faces its axis passes do not tell where the material is");
        }
        if let Some(last) = hits.iter().rfind(|h| h.0 <= ON).filter(|h| h.1) {
            return if last.0 >= -ON {
                Start::Face
            } else {
                Start::Inside
            };
        }
        let first = hits.iter().find(|h| h.0 > ON);
        let enters = first.map(|h| h.0);
        let until = enters.unwrap_or(f64::INFINITY) - ON;
        let reach = radius - 10.0 * ON;
        let beside = first.is_some_and(|h| !h.2)
            || reach > 0.0
                && self.faces.iter().any(|f| {
                    f.loops.iter().any(|l| {
                        (0..l.len()).any(|i| {
                            in_cylinder(l[i], l[(i + 1) % l.len()], c, d, reach, -ON, until)
                        })
                    }) || f.bulges_in(c, d, reach, -ON, until)
                });
        Start::Air { enters, beside }
    }
}

/// Whether a point of the chord from `p0` to `p1` lies nearer than `radius` to the line
/// through `c` along `d` at a height from `low` to `high` along it.
fn in_cylinder(p0: V3, p1: V3, c: V3, d: V3, radius: f64, low: f64, high: f64) -> bool {
    let (a, b) = (sub(p0, c), sub(p1, p0));
    let (ha, hb) = (dot(a, d), dot(b, d));
    let (ar, br) = (sub(a, mul(d, ha)), sub(b, mul(d, hb)));
    let (mut from, mut to) = (0.0f64, 1.0f64);
    // |ar + s br|² < radius²
    let (qa, qb, qc) = (dot(br, br), dot(ar, br), dot(ar, ar) - radius * radius);
    if qa < 1e-24 {
        if qc >= 0.0 {
            return false;
        }
    } else {
        let disc = qb * qb - qa * qc;
        if disc <= 0.0 {
            return false;
        }
        let root = disc.sqrt();
        from = from.max((-qb - root) / qa);
        to = to.min((-qb + root) / qa);
    }
    // low <= ha + s hb <= high
    if hb.abs() < 1e-12 {
        if ha < low || ha > high {
            return false;
        }
    } else {
        let (x, y) = ((low - ha) / hb, (high - ha) / hb);
        from = from.max(x.min(y));
        to = to.min(x.max(y));
    }
    from <= to
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Curve, Edge, Face};
    use std::collections::HashMap;

    /// A body of flat faces: each a ring of corners, counter-clockwise seen from outside.
    fn flat(points: &[V3], rings: &[&[usize]]) -> Solid {
        let mut s = Solid {
            points: points.to_vec(),
            ..Default::default()
        };
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        for ring in rings {
            let mut uses = Vec::new();
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let key = (a.min(b), a.max(b));
                let e = *edges.entry(key).or_insert_with(|| {
                    let (from, to) = (s.points[key.0], s.points[key.1]);
                    s.curves.push(Curve::Line {
                        origin: from,
                        direction: unit(sub(to, from)).unwrap(),
                    });
                    s.edges.push(Edge {
                        start: key.0,
                        end: key.1,
                        curve: s.curves.len() - 1,
                        forward: true,
                    });
                    let at = |k: f64| add(from, mul(sub(to, from), k));
                    s.inner.push([at(0.25), at(0.5), at(0.75)]);
                    s.edges.len() - 1
                });
                uses.push((e, a == key.0));
            }
            let (p, q, r) = (points[ring[0]], points[ring[1]], points[ring[2]]);
            s.surfaces.push(Surface::Plane {
                origin: p,
                normal: unit(cross(sub(q, p), sub(r, q))).unwrap(),
                u: unit(sub(q, p)).unwrap(),
            });
            s.faces.push(Face {
                surface: s.surfaces.len() - 1,
                forward: true,
                loops: vec![Loop::Edges(uses)],
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
        }
        s.solids.push((0..s.faces.len()).collect());
        s
    }

    /// A block 20 x 20 x 7 whose half from x = 10 on is lowered to z = 3.
    fn stepped() -> Solid {
        let mut points = Vec::new();
        for y in [0.0, 20.0] {
            points.extend([
                [0.0, y, 0.0],
                [20.0, y, 0.0],
                [20.0, y, 3.0],
                [10.0, y, 3.0],
                [10.0, y, 7.0],
                [0.0, y, 7.0],
            ]);
        }
        flat(
            &points,
            &[
                &[0, 1, 2, 3, 4, 5],
                &[11, 10, 9, 8, 7, 6],
                &[0, 6, 7, 1],
                &[1, 7, 8, 2],
                &[2, 8, 9, 3],
                &[3, 9, 10, 4],
                &[4, 10, 11, 5],
                &[5, 11, 6, 0],
            ],
        )
    }

    #[test]
    fn a_centre_on_a_face_or_in_the_body_has_material_behind_the_plane() {
        let body = Bodies::of(&[stepped()]);
        let down = [0.0, 0.0, -1.0];
        // on the tall half's top, also where the hole reaches over the step
        assert_eq!(body.start([5.0, 10.0, 7.0], down, 2.0), Start::Face);
        assert_eq!(body.start([9.0, 10.0, 7.0], down, 2.0), Start::Face);
        // a plane through the material
        assert_eq!(body.start([5.0, 10.0, 4.0], down, 2.0), Start::Inside);
        // from below, upwards
        assert_eq!(
            body.start([15.0, 10.0, 0.0], [0.0, 0.0, 1.0], 2.0),
            Start::Face
        );
    }

    #[test]
    fn a_centre_over_a_lower_step_is_in_the_air() {
        let body = Bodies::of(&[stepped()]);
        let down = [0.0, 0.0, -1.0];
        assert_eq!(
            body.start([15.0, 10.0, 7.0], down, 2.0),
            Start::Air {
                enters: Some(4.0),
                beside: false
            }
        );
        // the tall half reaches into the hole's cylinder
        assert_eq!(
            body.start([11.0, 10.0, 7.0], down, 2.0),
            Start::Air {
                enters: Some(4.0),
                beside: true
            }
        );
        // beside the body: the axis never enters it
        assert_eq!(
            body.start([21.0, 10.0, 7.0], down, 2.0),
            Start::Air {
                enters: None,
                beside: true
            }
        );
        assert_eq!(
            body.start([25.0, 10.0, 7.0], down, 2.0),
            Start::Air {
                enters: None,
                beside: false
            }
        );
        // drilled away from the body
        assert_eq!(
            body.start([5.0, 10.0, 7.0], [0.0, 0.0, 1.0], 2.0),
            Start::Air {
                enters: None,
                beside: false
            }
        );
    }

    /// A round bar of radius 10 along x, from x = 0 to 60.
    fn bar() -> Solid {
        let mut s = Solid::default();
        let x = [1.0, 0.0, 0.0];
        let mut rims = Vec::new();
        for (at, out) in [(0.0, -1.0), (60.0, 1.0)] {
            s.points.push([at, 0.0, 10.0]);
            s.curves.push(Curve::Ellipse {
                centre: [at, 0.0, 0.0],
                normal: x,
                major: [0.0, 0.0, 1.0],
                radius: 10.0,
                ratio: 1.0,
            });
            let v = s.points.len() - 1;
            s.edges.push(Edge {
                start: v,
                end: v,
                curve: s.curves.len() - 1,
                forward: true,
            });
            s.inner
                .push([[at, -10.0, 0.0], [at, 0.0, -10.0], [at, 10.0, 0.0]]);
            let e = s.edges.len() - 1;
            rims.push(e);
            s.surfaces.push(Surface::Plane {
                origin: [at, 0.0, 0.0],
                normal: [out, 0.0, 0.0],
                u: [0.0, 1.0, 0.0],
            });
            s.faces.push(Face {
                surface: s.surfaces.len() - 1,
                forward: true,
                loops: vec![Loop::Edges(vec![(e, out > 0.0)])],
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
        }
        s.surfaces.push(Surface::Cone {
            centre: [0.0; 3],
            axis: x,
            major: [0.0, 0.0, 1.0],
            radius: 10.0,
            ratio: 1.0,
            sine: 0.0,
            cosine: 1.0,
        });
        s.faces.push(Face {
            surface: s.surfaces.len() - 1,
            forward: true,
            loops: vec![
                Loop::Edges(vec![(rims[0], true)]),
                Loop::Edges(vec![(rims[1], false)]),
            ],
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        });
        s.solids.push(vec![0, 1, 2]);
        s
    }

    #[test]
    fn a_round_face_is_a_way_in_and_beside_its_top_line_rises_beside_the_axis() {
        let body = Bodies::of(&[bar()]);
        let down = [0.0, 0.0, -1.0];
        // the plane touches the bar at the centre
        assert_eq!(body.start([30.0, 0.0, 10.0], down, 2.0), Start::Face);
        // the plane through the bar's axis
        assert_eq!(body.start([30.0, 0.0, 0.0], down, 2.0), Start::Inside);
        // above the top line: the face falls away on both sides
        let Start::Air { enters, beside } = body.start([30.0, 0.0, 14.0], down, 2.0) else {
            panic!("not in the air");
        };
        assert!((enters.unwrap() - 4.0).abs() < 1e-9 && !beside);
        // beside the top line
        let Start::Air { enters, beside } = body.start([30.0, 6.0, 14.0], down, 2.0) else {
            panic!("not in the air");
        };
        assert!((enters.unwrap() - 6.0).abs() < 1e-9 && beside);
        // along the bar, beside it: never in; along it, in its wall: not told
        assert_eq!(
            body.start([-5.0, 0.0, 12.0], [1.0, 0.0, 0.0], 1.0),
            Start::Air {
                enters: None,
                beside: false
            }
        );
        assert!(matches!(
            body.start([-5.0, 0.0, 10.0], [1.0, 0.0, 0.0], 1.0),
            Start::Unknown(_)
        ));
    }

    #[test]
    fn the_inside_of_a_round_face_beside_the_axis_counts() {
        // the bar lies beside the axis of a hole that enters a plate below it
        let mut plate_points = Vec::new();
        for z in [-20.0, -12.0] {
            plate_points.extend([
                [0.0, -30.0, z],
                [60.0, -30.0, z],
                [60.0, 30.0, z],
                [0.0, 30.0, z],
            ]);
        }
        let plate = flat(
            &plate_points,
            &[
                &[3, 2, 1, 0],
                &[4, 5, 6, 7],
                &[0, 1, 5, 4],
                &[1, 2, 6, 5],
                &[2, 3, 7, 6],
                &[3, 0, 4, 7],
            ],
        );
        let body = Bodies::of(&[bar(), plate]);
        let down = [0.0, 0.0, -1.0];
        // 11 beside the bar's axis: the bar (radius 10) reaches into a hole of radius 2
        let Start::Air { enters, beside } = body.start([30.0, 11.0, 14.0], down, 2.0) else {
            panic!("not in the air");
        };
        assert!((enters.unwrap() - 26.0).abs() < 1e-9 && beside);
        // 13 beside it: it does not
        assert_eq!(
            body.start([30.0, 13.0, 14.0], down, 2.0),
            Start::Air {
                enters: Some(26.0),
                beside: false
            }
        );
    }

    #[test]
    fn a_centre_on_an_edge_is_not_told() {
        let body = Bodies::of(&[stepped()]);
        let down = [0.0, 0.0, -1.0];
        assert!(matches!(
            body.start([10.0, 10.0, 7.0], down, 2.0),
            Start::Unknown(_)
        ));
        assert!(matches!(
            body.start([0.0, 10.0, 7.0], down, 2.0),
            Start::Unknown(_)
        ));
    }
}
