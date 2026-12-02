//! Finds the edge a fillet or chamfer worked on from the face it left in the stored solid
//! (docs/inventor/MAPPING.md "Edges", rule "by the face it left").
//!
//! The face names the feature and the edge (FORMAT.md "Names on faces"). The edge itself is
//! gone, but it ran where the two faces beside that face meet when they are carried on: this
//! module works out a point there. Lengths are mm.

use std::collections::HashMap;

use crate::brep::{distance_from_curve, Curve, Face, Loop, Solid, Surface};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};

/// How far a point may be off a surface or a length off its value (mm, plus the same part of
/// the length in question).
const TIGHT: f64 = 1e-6;

fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TIGHT * (1.0 + a.abs().max(b.abs()))
}

/// The point of `surface` nearest to `p` and the surface normal there; `None` for a surface
/// this is not worked out for (splines, elliptical cylinders, self-cutting tori) and at places
/// where there is no single nearest point (on an axis).
pub fn nearest(surface: &Surface, p: V3) -> Option<(V3, V3)> {
    match surface {
        Surface::Plane { origin, normal, .. } => {
            let n = unit(*normal)?;
            Some((sub(p, mul(n, dot(sub(p, *origin), n))), n))
        }
        Surface::Cone {
            centre,
            axis,
            radius,
            ratio,
            sine,
            cosine,
            ..
        } => {
            if (ratio - 1.0).abs() > 1e-12 || *cosine == 0.0 {
                return None;
            }
            let a = unit(*axis)?;
            let d = sub(p, *centre);
            let h = dot(d, a);
            let out = sub(d, mul(a, h));
            let rho = length(out);
            let r = unit(out)?;
            // in the half plane (h, rho) the surface is the line rho = radius + k h
            let k = sine / cosine;
            let scale = (1.0 + k * k).sqrt();
            let t = (h + (rho - radius) * k) / scale;
            let (fh, frho) = (t / scale, radius + t * k / scale);
            if frho <= 0.0 {
                return None;
            }
            let n = mul(sub(r, mul(a, k)), 1.0 / scale);
            let n = if *cosine > 0.0 { n } else { mul(n, -1.0) };
            Some((add(*centre, add(mul(a, fh), mul(r, frho))), n))
        }
        Surface::Sphere {
            centre,
            radius,
            outward,
            ..
        } => {
            let r = unit(sub(p, *centre))?;
            let n = if *outward { r } else { mul(r, -1.0) };
            Some((add(*centre, mul(r, radius.abs())), n))
        }
        Surface::Torus {
            centre,
            axis,
            major,
            minor,
            outward,
            ..
        } => {
            if *major <= minor.abs() {
                return None;
            }
            let a = unit(*axis)?;
            let d = sub(p, *centre);
            let r = unit(sub(d, mul(a, dot(d, a))))?;
            let tube = add(*centre, mul(r, *major));
            let t = unit(sub(p, tube))?;
            let n = if *outward { t } else { mul(t, -1.0) };
            Some((add(tube, mul(t, minor.abs())), n))
        }
        Surface::Spline(_) => None,
    }
}

/// The normal of the face `face` of `solid` that points out of the material, at the point of
/// its surface nearest to `p`.
pub fn outward(solid: &Solid, face: usize, p: V3) -> Option<V3> {
    let face = solid.faces.get(face)?;
    let (_, n) = nearest(solid.surfaces.get(face.surface)?, p)?;
    Some(if face.forward { n } else { mul(n, -1.0) })
}

/// The edges of every face with the face on their other side.
struct Sides<'a> {
    solid: &'a Solid,
    /// edge -> faces that use it
    users: HashMap<usize, Vec<usize>>,
}

/// A face beside the blend face: the edge between them and its outward side.
#[derive(Clone, Copy)]
struct Beside<'a> {
    edge: usize,
    face: &'a Face,
    index: usize,
}

impl<'a> Sides<'a> {
    fn new(solid: &'a Solid) -> Self {
        let mut users: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, face) in solid.faces.iter().enumerate() {
            for l in &face.loops {
                if let Loop::Edges(uses) = l {
                    for &(e, _) in uses {
                        users.entry(e).or_default().push(i);
                    }
                }
            }
        }
        Sides { solid, users }
    }

    fn beside(&self, blend: usize) -> Vec<Beside<'a>> {
        let mut out = Vec::new();
        for l in &self.solid.faces[blend].loops {
            let Loop::Edges(uses) = l else { continue };
            for &(edge, _) in uses {
                let Some(users) = self.users.get(&edge) else {
                    continue;
                };
                // an edge between exactly this face and one other
                if let [a, b] = users[..] {
                    let index = if a == blend { b } else { a };
                    if index != blend && self.solid.inner.get(edge).is_some() {
                        out.push(Beside {
                            edge,
                            face: &self.solid.faces[index],
                            index,
                        });
                    }
                }
            }
        }
        out
    }

    fn surface(&self, b: &Beside) -> &'a Surface {
        &self.solid.surfaces[b.face.surface]
    }

    /// Nearest point of the face's surface and the normal pointing out of the material.
    fn outward(&self, b: &Beside, p: V3) -> Option<(V3, V3)> {
        let (at, n) = nearest(self.surface(b), p)?;
        Some((at, if b.face.forward { n } else { mul(n, -1.0) }))
    }

    /// How far (mm) the points of an edge may be off the true edge: the tolerance of a spline
    /// that stands for it, and what telling a distance from a spline adds.
    fn slack(&self, edge: usize) -> f64 {
        match &self.solid.curves[self.solid.edges[edge].curve] {
            Curve::Spline { tolerance, .. } => 3.0 * tolerance + 1e-3,
            _ => 0.0,
        }
    }

    fn on_edge(&self, edge: usize, p: V3) -> bool {
        let e = &self.solid.edges[edge];
        distance_from_curve(&self.solid.curves[e.curve], p)
            <= TIGHT * (1.0 + length(p)) + self.slack(edge)
    }
}

/// A point where the surfaces of `a` and `b` meet, reached from `start` by the shortest
/// steps that bring it onto both.
fn meeting(sides: &Sides, a: &Beside, b: &Beside, start: V3) -> Option<V3> {
    meeting_of(sides.surface(a), sides.surface(b), start)
}

/// The same for two surfaces.
fn meeting_of(a: &Surface, b: &Surface, start: V3) -> Option<V3> {
    let mut p = start;
    for _ in 0..60 {
        let (pa, na) = nearest(a, p)?;
        let (pb, nb) = nearest(b, p)?;
        let (fa, fb) = (dot(sub(p, pa), na), dot(sub(p, pb), nb));
        if fa.abs().max(fb.abs()) <= 1e-11 * (1.0 + length(p)) {
            return Some(p);
        }
        // the smallest step s with na·s = -fa and nb·s = -fb
        let c = dot(na, nb);
        let det = 1.0 - c * c;
        if det < 1e-6 {
            return None;
        }
        let (x, y) = ((-fa + c * fb) / det, (-fb + c * fa) / det);
        p = add(p, add(mul(na, x), mul(nb, y)));
        if !p.iter().all(|v| v.is_finite()) {
            return None;
        }
    }
    None
}

/// How far `p` lies from where the centre of the ball that rolled out the round `surface`
/// ran: the axis of a cylinder, the centre line of a torus' tube, the centre of a sphere.
fn off_spine(surface: &Surface, p: V3) -> Option<f64> {
    match surface {
        Surface::Cone { centre, axis, .. } => {
            let a = unit(*axis)?;
            let d = sub(p, *centre);
            Some(length(sub(d, mul(a, dot(d, a)))))
        }
        Surface::Torus {
            centre,
            axis,
            major,
            ..
        } => {
            let a = unit(*axis)?;
            let d = sub(p, *centre);
            let h = dot(d, a);
            let rho = length(sub(d, mul(a, h)));
            Some(((rho - major.abs()).powi(2) + h * h).sqrt())
        }
        Surface::Sphere { centre, .. } => Some(length(sub(p, *centre))),
        _ => None,
    }
}

/// The faces of the solid that the fillet or chamfer `feature` left where the edge `key` was.
fn left_by(solid: &Solid, feature: u32, key: u32) -> Vec<usize> {
    (0..solid.faces.len())
        .filter(|&i| solid.faces[i].blends.contains(&(feature, key)))
        .collect()
}

fn none_left() -> String {
    "the face it left there is not in the final body".into()
}

/// A point on the edge with name table key `key` that the fillet with index `feature` rounded
/// with `radius`, or why it cannot be given.
///
/// A ball of that radius lying against one face beside the round, at the middle of the edge
/// between the two, must touch a second face beside the round on the edge to that one. The
/// rounded edge then ran where those two faces meet, in the plane through the ball's centre
/// and the two points of contact.
pub fn rounded_edge(solid: &Solid, feature: u32, key: u32, radius: f64) -> Result<V3, String> {
    let faces = left_by(solid, feature, key);
    if faces.is_empty() {
        return Err(none_left());
    }
    if !(radius > 0.0) {
        return Err("its radius is not positive".into());
    }
    let sides = Sides::new(solid);
    for blend in faces {
        let own = &solid.surfaces[solid.faces[blend].surface];
        let fits = match own {
            Surface::Cone {
                radius: r, sine, ..
            } => *sine == 0.0 && close(*r, radius),
            Surface::Torus { minor, .. } => close(minor.abs(), radius),
            Surface::Sphere { radius: r, .. } => close(r.abs(), radius),
            Surface::Spline(_) => true,
            Surface::Plane { .. } => false,
        };
        if !fits {
            continue;
        }
        let beside = sides.beside(blend);
        for first in &beside {
            let t1 = solid.inner[first.edge][1];
            let Some((on1, n1)) = sides.outward(first, t1) else {
                continue;
            };
            let slack1 = sides.slack(first.edge);
            if length(sub(on1, t1)) > TIGHT * (1.0 + length(t1)) + slack1 {
                continue;
            }
            for side in [1.0, -1.0] {
                // convex edge: the ball lies in the material; concave: outside it
                let centre = sub(t1, mul(n1, side * radius));
                if off_spine(own, centre).is_some_and(|d| d > TIGHT * (1.0 + radius) + slack1) {
                    continue;
                }
                for second in &beside {
                    if second.index == first.index {
                        continue;
                    }
                    let Some((t2, n2)) = sides.outward(second, centre) else {
                        continue;
                    };
                    let reach = sub(t2, centre);
                    let slack = slack1 + sides.slack(second.edge);
                    if (length(reach) - radius).abs() > TIGHT * (1.0 + radius) + slack
                        || dot(reach, n2) * side <= 0.0
                        || !sides.on_edge(second.edge, t2)
                    {
                        continue;
                    }
                    let (u1, u2) = (mul(sub(t1, centre), 1.0 / radius), mul(reach, 1.0 / radius));
                    let c = dot(u1, u2);
                    if !(-0.9999..=0.9999).contains(&c) {
                        continue;
                    }
                    // where the two tangents at the points of contact cross, then onto both faces
                    let start = add(centre, mul(add(u1, u2), radius / (1.0 + c)));
                    let Some(p) = meeting(&sides, first, second, start) else {
                        continue;
                    };
                    // still in the plane of the ball's centre and its points of contact
                    let Some(across) = unit(cross(u1, u2)) else {
                        continue;
                    };
                    if dot(sub(p, centre), across).abs() > 1e-6 * (1.0 + radius) + slack {
                        continue;
                    }
                    return Ok(p);
                }
            }
        }
    }
    Err("the two faces beside the round it left could not be worked out".into())
}

/// Whether `p` lies where the round `face` (a face a fillet left) took the place of the faces
/// it runs between: within one and a half radii of where the ball's centre ran. Nothing may
/// be picked on a face there. A round on a spline surface counts for the whole box around
/// its edges, widened by a third.
pub fn in_round(solid: &Solid, face: &Face, p: V3) -> bool {
    let surface = &solid.surfaces[face.surface];
    let radius = match surface {
        Surface::Cone { radius, sine, .. } if *sine == 0.0 => radius.abs(),
        Surface::Torus { minor, .. } => minor.abs(),
        Surface::Sphere { radius, .. } => radius.abs(),
        Surface::Spline(_) => {
            let mut points = Vec::new();
            for l in &face.loops {
                let Loop::Edges(uses) = l else { continue };
                for &(e, _) in uses {
                    points.push(solid.points[solid.edges[e].start]);
                    points.push(solid.points[solid.edges[e].end]);
                    points.extend(solid.inner.get(e).into_iter().flatten());
                }
            }
            let Some(first) = points.first().copied() else {
                return false;
            };
            let (lo, hi) = points.iter().fold((first, first), |(lo, hi), q| {
                (
                    [lo[0].min(q[0]), lo[1].min(q[1]), lo[2].min(q[2])],
                    [hi[0].max(q[0]), hi[1].max(q[1]), hi[2].max(q[2])],
                )
            });
            let more = length(sub(hi, lo)) / 3.0;
            return (0..3).all(|i| lo[i] - more <= p[i] && p[i] <= hi[i] + more);
        }
        _ => return false,
    };
    off_spine(surface, p).is_some_and(|d| d <= 1.5 * radius)
}

/// The point nearest to `p` of where the centre of the ball that rolled out the round
/// `surface` ran (the axis of a cylinder, the centre line of a ring torus' tube, the centre of
/// a sphere), when `surface` is a round of that `radius`.
fn spine_foot(surface: &Surface, radius: f64, p: V3) -> Option<V3> {
    match surface {
        Surface::Cone {
            centre,
            axis,
            radius: r,
            ratio,
            sine,
            ..
        } if *sine == 0.0 && (ratio - 1.0).abs() <= 1e-12 && close(*r, radius) => {
            let a = unit(*axis)?;
            Some(add(*centre, mul(a, dot(sub(p, *centre), a))))
        }
        Surface::Torus {
            centre,
            axis,
            major,
            minor,
            ..
        } if *major > minor.abs() && close(minor.abs(), radius) => {
            let a = unit(*axis)?;
            let d = sub(p, *centre);
            let r = unit(sub(d, mul(a, dot(d, a))))?;
            Some(add(*centre, mul(r, *major)))
        }
        Surface::Sphere {
            centre, radius: r, ..
        } if close(r.abs(), radius) => Some(*centre),
        _ => None,
    }
}

/// A point on the edge with name table key `key` that the fillet with index `feature` rounded
/// with `radius`, when the name of the edge says that it ran where the surfaces `a` and `b`
/// met (MAPPING.md "Edges", rule "by the two faces it names"), or why it cannot be given.
///
/// The round the fillet left for that edge must be in the final body, and a ball of the
/// radius with its centre where that round's ball ran must touch both surfaces. The faces
/// themselves need not be beside the round any more, nor in the body at all: a round as wide
/// as a face takes all of it.
pub fn rounded_between(
    solid: &Solid,
    feature: u32,
    key: u32,
    radius: f64,
    a: &Surface,
    b: &Surface,
) -> Result<V3, String> {
    let faces = left_by(solid, feature, key);
    if faces.is_empty() {
        return Err(none_left());
    }
    if !(radius > 0.0) {
        return Err("its radius is not positive".into());
    }
    // (where the ball's centre was, the point on the edge)
    let mut found: Vec<(V3, V3)> = Vec::new();
    for blend in faces {
        let own = &solid.surfaces[solid.faces[blend].surface];
        for l in &solid.faces[blend].loops {
            let Loop::Edges(uses) = l else { continue };
            for &(edge, _) in uses {
                let Some(inner) = solid.inner.get(edge) else {
                    continue;
                };
                let Some(centre) = spine_foot(own, radius, inner[1]) else {
                    continue;
                };
                let touch = |s: &Surface| -> Option<V3> {
                    let (at, _) = nearest(s, centre)?;
                    let reach = sub(at, centre);
                    ((length(reach) - radius).abs() <= TIGHT * (1.0 + radius))
                        .then(|| mul(reach, 1.0 / radius))
                };
                let (Some(u1), Some(u2)) = (touch(a), touch(b)) else {
                    continue;
                };
                let c = dot(u1, u2);
                if !(-0.9999..=0.9999).contains(&c) {
                    continue;
                }
                let start = add(centre, mul(add(u1, u2), radius / (1.0 + c)));
                let Some(p) = meeting_of(a, b, start) else {
                    continue;
                };
                let Some(across) = unit(cross(u1, u2)) else {
                    continue;
                };
                if dot(sub(p, centre), across).abs() > 1e-6 * (1.0 + radius) {
                    continue;
                }
                found.push((centre, p));
            }
        }
    }
    if found.is_empty() {
        return Err("the round it left does not lie against the two faces its name gives".into());
    }
    // the place nearest the middle of the round: its ends may reach past the ends of the edge
    let n = found.len() as f64;
    let mean = mul(found.iter().fold([0.0; 3], |m, (c, _)| add(m, *c)), 1.0 / n);
    let best = found
        .iter()
        .min_by(|x, y| length(sub(x.0, mean)).total_cmp(&length(sub(y.0, mean))))
        .expect("not empty");
    Ok(best.1)
}

/// A chamfered edge as the face the chamfer left shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    /// A point on the edge as it was.
    pub at: V3,
    /// For the two faces beside the cut: how far the cut reaches along the face from the
    /// edge, and the angle (radians) between the face and the cut.
    pub faces: [CutSide; 2],
    /// How much more the first of the two faces looks upwards than the second (z of its
    /// outward normal less that of the other's) along the edge as it was: the smallest and
    /// the largest value found at the places looked at. `None` when a normal cannot be told.
    pub lead: Option<(f64, f64)>,
    /// The edge went all the way round: the cut meets each of the two faces in a closed edge.
    pub whole: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutSide {
    pub distance: f64,
    pub angle: f64,
    /// The face, as an index into the faces of the solid.
    pub face: usize,
}

impl Cut {
    /// The edge as it was, between the two faces.
    pub fn between(&self) -> Between {
        Between {
            at: self.at,
            faces: [self.faces[0].face, self.faces[1].face],
            lead: self.lead,
            whole: self.whole,
        }
    }
}

/// An edge between two faces of a solid, with what tells which of the two SolidCraft takes
/// as the first when it cuts the edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    /// A point on the edge.
    pub at: V3,
    /// The two faces, as indices into the faces of the solid.
    pub faces: [usize; 2],
    /// As [`Cut::lead`].
    pub lead: Option<(f64, f64)>,
    /// The edge goes all the way round.
    pub whole: bool,
}

impl Between {
    /// Whether the first face looks upwards more than the second all along the edge
    /// (`Some(true)`), less all along it (`Some(false)`), or neither for certain. SolidCraft
    /// compares the two normals at one place of the edge that is not known here, so the
    /// answer must be the same everywhere: the difference has to keep its sign with as much
    /// to spare as it varies between the places looked at, and at least [`LEAD`].
    pub fn first_looks_up_more(&self) -> Option<bool> {
        let (low, high) = self.lead?;
        let spare = (high - low) + LEAD;
        if low > spare {
            Some(true)
        } else if high < -spare {
            Some(false)
        } else {
            None
        }
    }

    /// The same edge with the two faces in the other order.
    pub fn turned(&self) -> Between {
        Between {
            at: self.at,
            faces: [self.faces[1], self.faces[0]],
            lead: self.lead.map(|(low, high)| (-high, -low)),
            whole: self.whole,
        }
    }
}

/// The edge of `solid` whose middle is `at`, when it lies between exactly two faces.
pub fn edge_at(solid: &Solid, at: V3) -> Option<Between> {
    let edge = (0..solid.edges.len()).find(|&e| {
        solid
            .inner
            .get(e)
            .is_some_and(|m| length(sub(m[1], at)) <= 1e-9)
    })?;
    let users: Vec<usize> = (0..solid.faces.len())
        .filter(|&f| {
            solid.faces[f]
                .loops
                .iter()
                .any(|l| matches!(l, Loop::Edges(uses) if uses.iter().any(|&(e, _)| e == edge)))
        })
        .collect();
    let [first, second] = users[..] else {
        return None;
    };
    let e = &solid.edges[edge];
    let mut places = solid.inner[edge].to_vec();
    places.push(solid.points[e.start]);
    places.push(solid.points[e.end]);
    let lead = places
        .iter()
        .try_fold((f64::MAX, f64::MIN), |(low, high), &p| {
            let d = outward(solid, first, p)?[2] - outward(solid, second, p)?[2];
            Some((low.min(d), high.max(d)))
        });
    Some(Between {
        at,
        faces: [first, second],
        lead,
        whole: e.start == e.end,
    })
}

/// The least difference between the z of two outward normals that is taken as one.
pub const LEAD: f64 = 1e-6;

/// The edge with name table key `key` that the chamfer with index `feature` cut, as the face
/// it left shows it, or why it cannot be given.
///
/// The two faces beside the cut along its length are those for which every point of the edge
/// between the cut and the face has one distance from where the two faces meet. Every pair of
/// faces that fits is given (each in both orders): the caller knows the chamfer's distances.
pub fn cut_edge(solid: &Solid, feature: u32, key: u32) -> Result<Vec<Cut>, String> {
    let faces = left_by(solid, feature, key);
    if faces.is_empty() {
        return Err(none_left());
    }
    let sides = Sides::new(solid);
    let mut cuts = Vec::new();
    for blend in faces {
        let face = &solid.faces[blend];
        let own = &solid.surfaces[face.surface];
        if !matches!(own, Surface::Plane { .. } | Surface::Cone { .. }) {
            continue;
        }
        let beside = sides.beside(blend);
        for first in &beside {
            for second in &beside {
                if second.index == first.index {
                    continue;
                }
                // how far the points of `edge` lie from where the two faces meet, and those
                // places
                let reach = |b: &Beside| -> Option<(f64, Vec<V3>)> {
                    let e = &solid.edges[b.edge];
                    let mut found: Option<f64> = None;
                    let mut places = Vec::new();
                    let mut along: Vec<V3> = solid.inner[b.edge].to_vec();
                    along.swap(0, 1);
                    along.push(solid.points[e.start]);
                    along.push(solid.points[e.end]);
                    for p in along {
                        let at = meeting(&sides, first, second, p)?;
                        let d = length(sub(at, p));
                        match found {
                            None => found = Some(d),
                            Some(d0) if !close(d, d0) => return None,
                            _ => {}
                        }
                        places.push(at);
                    }
                    found.filter(|d| *d > TIGHT).map(|d| (d, places))
                };
                let (Some((d1, mut places)), Some((d2, more))) = (reach(first), reach(second))
                else {
                    continue;
                };
                let at = places[0];
                places.extend(more);
                let angle = |b: &Beside| -> Option<f64> {
                    let p = solid.inner[b.edge][1];
                    let (_, n) = sides.outward(b, p)?;
                    let (_, m) = nearest(own, p)?;
                    let m = if face.forward { m } else { mul(m, -1.0) };
                    Some(dot(n, m).clamp(-1.0, 1.0).acos())
                };
                let (Some(a1), Some(a2)) = (angle(first), angle(second)) else {
                    continue;
                };
                let lead = places
                    .iter()
                    .try_fold((f64::MAX, f64::MIN), |(low, high), &p| {
                        let (_, n1) = sides.outward(first, p)?;
                        let (_, n2) = sides.outward(second, p)?;
                        let d = n1[2] - n2[2];
                        Some((low.min(d), high.max(d)))
                    });
                let side = |b: &Beside, distance: f64, angle: f64| CutSide {
                    distance,
                    angle,
                    face: b.index,
                };
                cuts.push(Cut {
                    at,
                    faces: [side(first, d1, a1), side(second, d2, a2)],
                    lead,
                    whole: [first, second].iter().all(|b| {
                        let e = &solid.edges[b.edge];
                        e.start == e.end
                    }),
                });
            }
        }
    }
    if cuts.is_empty() {
        return Err("the two faces beside the cut it left could not be worked out".into());
    }
    Ok(cuts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Solid {
        let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        let data = std::fs::read(path).expect("fixture");
        crate::stored_solid(&data, None).expect("stored solid")
    }

    fn close_to(a: V3, b: V3) -> bool {
        length(sub(a, b)) < 1e-9
    }

    #[test]
    fn nearest_points_and_normals() {
        let z = [0.0, 0.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        let plane = Surface::Plane {
            origin: [0.0, 0.0, 2.0],
            normal: z,
            u: x,
        };
        let (at, n) = nearest(&plane, [3.0, 4.0, 7.0]).unwrap();
        assert!(close_to(at, [3.0, 4.0, 2.0]) && close_to(n, z));
        // a hole of radius 5 about Z: the normal points to the axis
        let hole = Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: x,
            radius: 5.0,
            ratio: 1.0,
            sine: 0.0,
            cosine: -1.0,
        };
        let (at, n) = nearest(&hole, [0.0, 2.0, 9.0]).unwrap();
        assert!(close_to(at, [0.0, 5.0, 9.0]) && close_to(n, [0.0, -1.0, 0.0]));
        assert!(nearest(&hole, [0.0, 0.0, 1.0]).is_none());
        // a cone widening by 1 per 1 of height: the point (h 0, rho 7) drops onto (1, 6)
        let s = 0.5f64.sqrt();
        let cone = Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: x,
            radius: 5.0,
            ratio: 1.0,
            sine: s,
            cosine: s,
        };
        let (at, n) = nearest(&cone, [7.0, 0.0, 0.0]).unwrap();
        assert!(close_to(at, [6.0, 0.0, 1.0]) && close_to(n, [s, 0.0, -s]));
        let ball = Surface::Sphere {
            centre: [1.0, 0.0, 0.0],
            pole: z,
            u: x,
            radius: 2.0,
            outward: false,
        };
        let (at, n) = nearest(&ball, [1.0, 0.0, 9.0]).unwrap();
        assert!(close_to(at, [1.0, 0.0, 2.0]) && close_to(n, [0.0, 0.0, -1.0]));
        let ring = Surface::Torus {
            centre: [0.0; 3],
            axis: z,
            u: x,
            major: 10.0,
            minor: 2.0,
            outward: true,
        };
        let (at, n) = nearest(&ring, [10.0, 0.0, 5.0]).unwrap();
        assert!(close_to(at, [10.0, 0.0, 2.0]) && close_to(n, z));
    }

    /// Which of two faces looks upwards more must hold all along the edge, with as much to
    /// spare as the difference varies.
    #[test]
    fn the_face_that_looks_up_more() {
        let edge = |lead| Between {
            at: [0.0; 3],
            faces: [3, 7],
            lead,
            whole: true,
        };
        // a level face against a wall, and the other way round
        assert_eq!(edge(Some((1.0, 1.0))).first_looks_up_more(), Some(true));
        assert_eq!(edge(Some((-1.0, -1.0))).first_looks_up_more(), Some(false));
        // two walls; a wall against a cylinder lying level (-1 to 1 round its rim)
        assert_eq!(edge(Some((0.0, 0.0))).first_looks_up_more(), None);
        assert_eq!(edge(Some((-1.0, 1.0))).first_looks_up_more(), None);
        // a face tilted by 60 degrees against a cylinder across it (0.37 to 1.37): no
        // sign change, but not enough to spare for the places between those looked at
        assert_eq!(edge(Some((0.37, 1.37))).first_looks_up_more(), None);
        assert_eq!(edge(Some((0.8, 1.1))).first_looks_up_more(), Some(true));
        assert_eq!(edge(None).first_looks_up_more(), None);
        let turned = edge(Some((0.8, 1.1))).turned();
        assert_eq!((turned.faces, turned.lead), ([7, 3], Some((-1.1, -0.8))));
        assert_eq!(turned.first_looks_up_more(), Some(false));
    }

    /// bar.ipt: the edge of the stored solid found by its middle lies between two faces.
    #[test]
    fn an_edge_by_its_middle() {
        let solid = fixture("bar.ipt");
        let users = |e: usize| {
            solid
                .faces
                .iter()
                .filter(|f| {
                    f.loops.iter().any(
                        |l| matches!(l, Loop::Edges(uses) if uses.iter().any(|&(x, _)| x == e)),
                    )
                })
                .count()
        };
        let e = (0..solid.edges.len())
            .find(|&e| users(e) == 2)
            .expect("an edge");
        let found = edge_at(&solid, solid.inner[e][1]).expect("found");
        assert_ne!(found.faces[0], found.faces[1]);
        assert_eq!(found.whole, solid.edges[e].start == solid.edges[e].end);
        assert_eq!(found.turned().turned(), found);
        assert!(edge_at(&solid, [1e6, 0.0, 0.0]).is_none());
    }

    /// bar.ipt (Inventor 2024, names in `ATTRIB_CUSTOM` records): Fillet2 (index 4067) rounds
    /// with 5 mm the rim of a hole of radius 7.5 about (-250, 96.983) through the 30 mm plate.
    #[test]
    fn round_of_a_hole_rim() {
        let solid = fixture("bar.ipt");
        assert!(solid.faces.iter().filter(|f| !f.blends.is_empty()).count() >= 20);
        let p = rounded_edge(&solid, 4067, 16966, 5.0).expect("located");
        let off = [p[0] + 250.0, p[1] - 96.98334190946949, 0.0];
        assert!(
            (length(off) - 7.5).abs() < 1e-9 && (p[2] + 15.0).abs() < 1e-9,
            "{p:?}"
        );
        // another radius than the round has, and an edge that left no face
        assert!(rounded_edge(&solid, 4067, 16966, 4.0).is_err());
        assert_eq!(rounded_edge(&solid, 4067, 1, 5.0), Err(none_left()));
        // the 15 mm rounds on both sides of the 30 mm plate left one half cylinder between
        // two parallel faces: the faces that were rounded are gone
        assert!(rounded_edge(&solid, 4067, 11733, 15.0).is_err());
        assert_eq!(cut_edge(&solid, 4067, 1), Err(none_left()));
    }

    /// The same round of bar.ipt, found from the two faces the name of its edge gives (the
    /// lower face of the plate and the wall of the hole), given as surfaces.
    #[test]
    fn round_between_two_named_faces() {
        let solid = fixture("bar.ipt");
        let z = [0.0, 0.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        let face = Surface::Plane {
            origin: [0.0, 0.0, -15.0],
            normal: z,
            u: x,
        };
        let hole = |radius: f64| Surface::Cone {
            centre: [-250.0, 96.98334190946949, 0.0],
            axis: z,
            major: mul(x, radius),
            radius,
            ratio: 1.0,
            sine: 0.0,
            cosine: 1.0,
        };
        let p = rounded_between(&solid, 4067, 16966, 5.0, &face, &hole(7.5)).expect("located");
        let by_sides = rounded_edge(&solid, 4067, 16966, 5.0).expect("located");
        let off = [p[0] + 250.0, p[1] - 96.98334190946949, 0.0];
        assert!(
            (length(off) - 7.5).abs() < 1e-9 && (p[2] + 15.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!((p[2] - by_sides[2]).abs() < 1e-9);
        // a wall the ball of the round does not touch, the other side of the plate, another
        // radius, an edge that left no round
        assert!(rounded_between(&solid, 4067, 16966, 5.0, &face, &hole(8.0)).is_err());
        let upper = Surface::Plane {
            origin: [0.0, 0.0, 15.0],
            normal: z,
            u: x,
        };
        assert!(rounded_between(&solid, 4067, 16966, 5.0, &upper, &hole(7.5)).is_err());
        assert!(rounded_between(&solid, 4067, 16966, 4.0, &face, &hole(7.5)).is_err());
        assert_eq!(
            rounded_between(&solid, 4067, 1, 5.0, &face, &hole(7.5)),
            Err(none_left())
        );
        // nothing may be picked on a face where the round took its place
        let round = &solid.faces[left_by(&solid, 4067, 16966)[0]];
        assert!(in_round(
            &solid,
            round,
            [-250.0 + 9.0, 96.98334190946949, -15.0]
        ));
        assert!(!in_round(
            &solid,
            round,
            [-250.0 + 30.0, 96.98334190946949, -15.0]
        ));
    }
}
