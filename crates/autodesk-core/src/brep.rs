//! Reads the solid stored in the file (docs/inventor/FORMAT.md section 6) into a neutral model in mm.
//!
//! The reader approximates nothing: a part with anything it cannot carry over as stored is
//! [`Blocked`], with every reason named after the record that was in the way. A spline surface
//! is the net the file stores for it, with the fit tolerance the file gives it.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use crate::geom::{dot, mul, sub, unit, V3};
use crate::helix;
use crate::layouts;

/// What a feature that is not carried over did to the solids of the part, as the history
/// kept with the stored solid shows it ([`effects_on_solids`]). Only the first
/// three are a proof that the solid is the same without the feature.
#[derive(Debug, Clone, PartialEq)]
pub enum SolidEffect {
    /// The history has no step of the feature, and none that could be its.
    NoStep,
    /// Its steps (or every step that could be its) left each solid of the part as it was:
    /// they made or changed other bodies, or hung names on faces.
    NoSolidChanged,
    /// Its steps divided faces of a solid of the part: the same surfaces with the same
    /// outlines before and after.
    FacesDivided,
    /// A step of it (or one that could be its) made or reshaped a solid of the part: what
    /// that step did.
    Changed(String),
    /// The history does not answer: why.
    NotKnown(String),
}

impl SolidEffect {
    /// Whether it is proven that the feature left every solid of the part as it was.
    pub fn unchanged(&self) -> bool {
        matches!(
            self,
            SolidEffect::NoStep | SolidEffect::NoSolidChanged | SolidEffect::FacesDivided
        )
    }

    /// As written in the reports (`solid`): `unchanged`, `changed` or `not known`.
    pub fn as_str(&self) -> &'static str {
        match self {
            SolidEffect::Changed(_) => "changed",
            SolidEffect::NotKnown(_) => "not known",
            _ => "unchanged",
        }
    }

    /// The finding in a few words (`history` in the reports): `no step`, `no part solid
    /// changed`, `faces divided only`, `changed the solid`, `not known`.
    pub fn finding(&self) -> &'static str {
        match self {
            SolidEffect::NoStep => "no step",
            SolidEffect::NoSolidChanged => "no part solid changed",
            SolidEffect::FacesDivided => "faces divided only",
            SolidEffect::Changed(_) => "changed the solid",
            SolidEffect::NotKnown(_) => "not known",
        }
    }

    /// The finding as a clause for a loss message.
    pub fn words(&self) -> String {
        match self {
            SolidEffect::NoStep => "it did not change the solid: the history kept with the stored solid has no step of it".into(),
            SolidEffect::NoSolidChanged => "it did not change the solid: in the history kept with the stored solid no step that is or may be its own changed a solid of the part".into(),
            SolidEffect::FacesDivided => "it did not change the solid: in the history kept with the stored solid its step only divided faces".into(),
            SolidEffect::Changed(what) => format!("it changed the solid: {what}"),
            SolidEffect::NotKnown(why) => format!("whether it changed the solid is not known: {why}"),
        }
    }
}

const MAGIC: &[u8] = b"ASM BinaryFile4";
const HISTORY: &str = "Begin-of-ASM-History-Data";
const HISTORY_END: &str = "End-of-ASM-History-Section";
const DATA_END: &str = "End-of-ASM-data";
/// The same four in the streams of releases 2011 to 2013 (FORMAT.md "The stream of releases
/// 2011 to 2013"): the text is as long, the three marker names say `ACIS` for `ASM`.
const MAGIC_OLD: &[u8] = b"ACIS BinaryFile";
const HISTORY_OLD: &str = "Begin-of-ACIS-History-Data";
const HISTORY_END_OLD: &str = "End-of-ACIS-History-Section";
const DATA_END_OLD: &str = "End-of-ACIS-data";
const STATE: &str = "delta_state";
/// The attributes that name a face as the round or cut of an edge (FORMAT.md "Names on
/// faces"): two record names, and the general record with the kind as its first text.
const EDGE_BLEND_TAG: &str = "NMx_edge_blend_tag-";
const BLEND_TAG: &str = "NMx_blend_tag-";
const CUSTOM_ATTRIBUTE: &str = "ATTRIB_CUSTOM-attrib";
const CUSTOM_BLEND_TAG: &[u8] = b"INV_NMX_BLEND_TAG";
/// Every name a fillet or chamfer gives to a face it makes: the two above and those of the
/// faces at corners and between two faces.
const BLEND_TAGS: [&str; 4] = [
    EDGE_BLEND_TAG,
    BLEND_TAG,
    "NMx_vertex_blend_tag-",
    "NMx_entity_entity_blend_tag-",
];
const CUSTOM_BLEND_TAGS: [&[u8]; 2] = [CUSTOM_BLEND_TAG, b"INV_NMX_EDGE_BLEND_TAG"];
/// The attribute that names a face by the sketch entity it was made from.
const GENERATED_TAG: &str = "NMx_Generated_Brep_tag-";
const SWEEP_GENERATED_TAG: &str = "NMx_Sweep_Generated_Brep_tag-";
const CUSTOM_GENERATED_TAG: &[u8] = b"INV_NMX_GEN_TAG";
const CUSTOM_SWEEP_GENERATED_TAG: &[u8] = b"INV_NMX_SWEEPGENERATED_TAG";
/// The attribute that ties a face to a face id of the design segment (FORMAT.md "Faces that a
/// feature refers to").
const MATCHED_TAG: &str = "NMx_Matched_Entity-";
const CUSTOM_MATCHED_TAG: &[u8] = b"INV_NMX_MATCHED_ATTRIB";
/// The attribute on the faces a shell feature made (FORMAT.md "Shell").
const SHELL_TAG: &str = "NMx_shell_face_tag-";
const CUSTOM_SHELL_TAG: &[u8] = b"INV_NMX_SHELL_TAG";

/// Why a part has no stored solid that can be written: every reason, sorted, each once.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocked {
    pub reasons: Vec<String>,
}

/// The reason when every body of the stored model was read and none is a solid of the part
/// (sketch-only parts, skeletons, surfaces only). `oracle::no_solid` tells it apart.
pub const NO_SOLID: &str = "no solid body";

impl Blocked {
    pub fn one(reason: impl Into<String>) -> Blocked {
        Blocked {
            reasons: vec![reason.into()],
        }
    }
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reasons.join(", "))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// Through `origin` along `direction` (unit).
    Line { origin: V3, direction: V3 },
    /// point(t) = centre + cos t · radius · major + sin t · radius · ratio · (normal × major);
    /// `normal` and `major` are unit vectors. A circle has ratio 1.
    Ellipse {
        centre: V3,
        normal: V3,
        major: V3,
        radius: f64,
        ratio: f64,
    },
    /// A B-spline. `knots` are the distinct knots with their `multiplicities` (degree + 1 at
    /// both ends); `weights` (one per point) make it rational. `tolerance`: how far (mm) the
    /// spline may be from the true curve it stands for, 0 when it is that curve.
    Spline {
        degree: usize,
        knots: Vec<f64>,
        multiplicities: Vec<usize>,
        points: Vec<V3>,
        weights: Option<Vec<f64>>,
        closed: bool,
        tolerance: f64,
    },
}

impl Curve {
    /// The point of a spline at parameter `t` (clamped to the knot range); `None` for other
    /// curves.
    pub fn spline_point(&self, t: f64) -> Option<V3> {
        let Curve::Spline {
            degree,
            knots,
            multiplicities,
            points,
            weights,
            ..
        } = self
        else {
            return None;
        };
        let d = *degree;
        let full: Vec<f64> = knots
            .iter()
            .zip(multiplicities)
            .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
            .collect();
        let n = points.len();
        if n <= d || full.len() != n + d + 1 {
            return None;
        }
        let t = t.clamp(full[d], full[n]);
        // the span with full[k] <= t < full[k + 1]
        let k = (d..n).rev().find(|&k| full[k] <= t).unwrap_or(d);
        let mut work: Vec<[f64; 4]> = (0..=d)
            .map(|j| {
                let i = j + k - d;
                let w = weights.as_ref().map_or(1.0, |w| w[i]);
                let p = points[i];
                [p[0] * w, p[1] * w, p[2] * w, w]
            })
            .collect();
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
        Some([p[0] / p[3], p[1] / p[3], p[2] / p[3]])
    }

    /// Points along a spline, `per_span` in every knot span, with both ends.
    pub fn spline_samples(&self, per_span: usize) -> Vec<V3> {
        let Curve::Spline { knots, .. } = self else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for pair in knots.windows(2) {
            for i in 0..per_span {
                let t = pair[0] + (pair[1] - pair[0]) * i as f64 / per_span as f64;
                out.extend(self.spline_point(t));
            }
        }
        out.extend(knots.last().and_then(|t| self.spline_point(*t)));
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Indices into [`Solid::points`].
    pub start: usize,
    pub end: usize,
    /// Index into [`Solid::curves`].
    pub curve: usize,
    /// Runs along the curve (start → end with rising parameter) or against it.
    pub forward: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    Plane {
        origin: V3,
        normal: V3,
        u: V3,
    },
    /// Cylinder (`sine` 0) or cone. At height h above `centre` along `axis` the radius is
    /// `radius` + h · sine / cosine. The surface normal points away from the axis when
    /// `cosine` > 0, towards it otherwise. `ratio` is 1 for a circular cross-section; with
    /// another one the cross-section at `centre` is the ellipse with the half-axes `radius`
    /// along `major` and `ratio` · `radius` along `axis` × `major`, and at height h that
    /// ellipse scaled about the axis by [`Surface::scale`] (an elliptical cone: every point
    /// on a line through its apex).
    Cone {
        centre: V3,
        axis: V3,
        major: V3,
        radius: f64,
        ratio: f64,
        sine: f64,
        cosine: f64,
    },
    /// The normal points away from `centre` when `outward`, towards it otherwise.
    Sphere {
        centre: V3,
        pole: V3,
        u: V3,
        radius: f64,
        outward: bool,
    },
    /// A tube of radius `minor` whose centre line is the circle of radius |`major`| about
    /// `axis`. `major` < 0: the face is on the inner part of a self-cutting torus (then
    /// `minor` > |`major`|); `minor` ≥ `major` > 0: on its outer part. The normal points away
    /// from the centre line of the tube when `outward`, towards it otherwise.
    Torus {
        centre: V3,
        axis: V3,
        u: V3,
        major: f64,
        minor: f64,
        outward: bool,
    },
    Spline(SplineSurface),
}

impl Surface {
    /// Of a cone: how much its cross-section at height `h` above `centre` along `axis` is
    /// larger than the one at `centre` (1 on a cylinder, 0 at the apex, below 0 beyond it).
    /// 1 for every other surface.
    pub fn scale(&self, h: f64) -> f64 {
        match *self {
            Surface::Cone {
                radius,
                sine,
                cosine,
                ..
            } => 1.0 + h * sine / cosine / radius.abs(),
            _ => 1.0,
        }
    }

    /// How far (mm) the point `p` lies from the surface, for the surfaces given by numbers;
    /// `None` for a spline surface (see [`SplineSurface::nearest`]). An elliptical cylinder or
    /// cone gets the first-order distance (its equation over the length of its gradient).
    pub fn distance(&self, p: V3) -> Option<f64> {
        let hypot = |a: f64, b: f64| (a * a + b * b).sqrt();
        match *self {
            Surface::Plane { origin, normal, .. } => Some(dot(sub(p, origin), normal).abs()),
            Surface::Cone {
                centre,
                axis,
                major,
                radius,
                ratio,
                sine,
                cosine,
            } => {
                let d = sub(p, centre);
                let h = dot(d, axis);
                let across = sub(d, mul(axis, h));
                if ratio != 1.0 {
                    // the ellipse at height h: half-axes a and b, both times s
                    let (x, y) = (
                        dot(across, major),
                        dot(across, crate::geom::cross(axis, major)),
                    );
                    let s = self.scale(h);
                    let (a, b) = (radius.abs() * s, (radius * ratio).abs() * s);
                    if !(a > 0.0 && b > 0.0) {
                        // at or beyond the apex (the reader takes no face there): its distance
                        let apex = -radius.abs() * cosine / sine;
                        return Some(hypot(hypot(x, y), h - apex));
                    }
                    let (fx, fy) = (x / a, y / b);
                    let value = fx * fx + fy * fy - 1.0;
                    // the gradient of value in (x, y, h); along h through the scale
                    let k = sine / cosine / radius.abs() / s;
                    let slope = 2.0 * hypot(hypot(fx / a, fy / b), (value + 1.0) * k);
                    return Some(if slope > 0.0 {
                        value.abs() / slope
                    } else {
                        a.min(b)
                    });
                }
                let length = hypot(sine, cosine);
                let at = radius.abs() + h * sine / cosine;
                Some((dot(across, across).sqrt() - at).abs() * cosine.abs() / length)
            }
            Surface::Sphere { centre, radius, .. } => {
                let d = sub(p, centre);
                Some((dot(d, d).sqrt() - radius.abs()).abs())
            }
            Surface::Torus {
                centre,
                axis,
                major,
                minor,
                ..
            } => {
                let d = sub(p, centre);
                let h = dot(d, axis);
                let across = sub(d, mul(axis, h));
                let rho = dot(across, across).sqrt();
                // a tube that crosses the axis comes back on the other side of it
                let near = (hypot(rho - major.abs(), h) - minor.abs()).abs();
                let far = (hypot(rho + major.abs(), h) - minor.abs()).abs();
                Some(near.min(far))
            }
            Surface::Spline(_) => None,
        }
    }
}

/// A B-spline surface: a net of `count[0]` × `count[1]` points, the one at (i, j) (i along u)
/// stored at index i · `count[1]` + j. Per direction: `knots` are the distinct knots with
/// their `multiplicities` (degree + 1 at both ends). `weights` (one per point) make it
/// rational. The surface normal is ∂/∂u × ∂/∂v when `forward`, the opposite otherwise.
/// `tolerance`: how far (mm) the net may be from the true surface it stands for, 0 when it is
/// that surface.
#[derive(Debug, Clone, PartialEq)]
pub struct SplineSurface {
    pub degree: [usize; 2],
    pub knots: [Vec<f64>; 2],
    pub multiplicities: [Vec<usize>; 2],
    pub count: [usize; 2],
    pub points: Vec<V3>,
    pub weights: Option<Vec<f64>>,
    pub closed: [bool; 2],
    pub forward: bool,
    pub tolerance: f64,
    /// Per direction: how many points of each knot span the grid for [`SplineSurface::nearest`]
    /// gets; 0 = the usual number. A net whose turns lie closer together than its knot spans
    /// are long needs more, or the search starts on the wrong turn.
    pub search: [usize; 2],
}

/// The basis functions of degree `p` that are not zero at `t` and their derivatives: the
/// index of the first one, values, derivatives. `full` is the whole knot vector for `n` points.
pub(crate) fn basis(full: &[f64], p: usize, n: usize, t: f64) -> (usize, Vec<f64>, Vec<f64>) {
    let t = t.clamp(full[p], full[n]);
    // the span with full[k] <= t < full[k + 1]: the last knot of p..n that is not above t,
    // found by halving (the knots rise; a thread's surface has thousands, and looking at
    // each of them for every point was most of the reading of such a body)
    let k = p + full[p..n].partition_point(|&knot| knot <= t).saturating_sub(1);
    let mut values = vec![0.0; p + 1];
    values[0] = 1.0;
    let mut lower = vec![1.0];
    let (mut left, mut right) = (vec![0.0; p + 1], vec![0.0; p + 1]);
    for j in 1..=p {
        if j == p {
            lower = values[..p].to_vec();
        }
        left[j] = t - full[k + 1 - j];
        right[j] = full[k + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let width = right[r + 1] + left[j - r];
            let share = if width > 0.0 { values[r] / width } else { 0.0 };
            values[r] = saved + right[r + 1] * share;
            saved = left[j - r] * share;
        }
        values[j] = saved;
    }
    let mut derivatives = vec![0.0; p + 1];
    for (j, d) in derivatives.iter_mut().enumerate() {
        let i = k - p + j;
        let part = |r: usize, width: f64| if width > 0.0 { lower[r] / width } else { 0.0 };
        let before = if j >= 1 {
            part(j - 1, full[i + p] - full[i])
        } else {
            0.0
        };
        let after = if j < p {
            part(j, full[i + p + 1] - full[i + 1])
        } else {
            0.0
        };
        *d = p as f64 * (before - after);
    }
    (k - p, values, derivatives)
}

/// What is needed to find the point of a spline surface nearest to a given one: its whole
/// knot vectors and a grid of its points.
pub struct SurfaceGrid {
    full: [Vec<f64>; 2],
    parameters: [Vec<f64>; 2],
    points: Vec<V3>,
}

impl SplineSurface {
    fn full(&self, d: usize) -> Vec<f64> {
        self.knots[d]
            .iter()
            .zip(&self.multiplicities[d])
            .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
            .collect()
    }

    /// The point at (u, v), clamped to the knot ranges, and the derivatives along u and v.
    fn at(&self, full: &[Vec<f64>; 2], u: f64, v: f64) -> [V3; 3] {
        let (i0, nu, du) = basis(&full[0], self.degree[0], self.count[0], u);
        let (j0, nv, dv) = basis(&full[1], self.degree[1], self.count[1], v);
        crate::budget::spend(nu.len() * nv.len());
        // homogeneous sums: value, along u, along v
        let mut sums = [[0.0; 4]; 3];
        for a in 0..nu.len() {
            for b in 0..nv.len() {
                let index = (i0 + a) * self.count[1] + j0 + b;
                let w = self.weights.as_ref().map_or(1.0, |w| w[index]);
                let p = self.points[index];
                let h = [p[0] * w, p[1] * w, p[2] * w, w];
                let factors = [nu[a] * nv[b], du[a] * nv[b], nu[a] * dv[b]];
                for (sum, factor) in sums.iter_mut().zip(factors) {
                    for i in 0..4 {
                        sum[i] += factor * h[i];
                    }
                }
            }
        }
        let w = sums[0][3];
        let point = [sums[0][0] / w, sums[0][1] / w, sums[0][2] / w];
        let derivative = |s: [f64; 4]| {
            [
                (s[0] - point[0] * s[3]) / w,
                (s[1] - point[1] * s[3]) / w,
                (s[2] - point[2] * s[3]) / w,
            ]
        };
        [point, derivative(sums[1]), derivative(sums[2])]
    }

    /// The whole knot vectors, or `None` when the net does not fit its knots.
    fn fitting(&self) -> Option<[Vec<f64>; 2]> {
        let full = [self.full(0), self.full(1)];
        for d in 0..2 {
            let n = self.count[d];
            if n <= self.degree[d] || full[d].len() != n + self.degree[d] + 1 {
                return None;
            }
        }
        if self.points.len() != self.count[0] * self.count[1] {
            return None;
        }
        Some(full)
    }

    /// What [`SplineSurface::point`] needs and no more: a grid without points, which finds
    /// no nearest point. `None` as [`SplineSurface::grid`] gives it.
    pub fn knots_alone(&self) -> Option<SurfaceGrid> {
        let full = self.fitting()?;
        Some(SurfaceGrid {
            full,
            parameters: [Vec::new(), Vec::new()],
            points: Vec::new(),
        })
    }

    /// `None` when the net does not fit its knots.
    pub fn grid(&self) -> Option<SurfaceGrid> {
        let full = self.fitting()?;
        let parameters = [0, 1].map(|d| {
            let spans = self.knots[d].len() - 1;
            let per_span = match self.search[d] {
                0 => (GRID_MOST / spans).clamp(1, self.degree[d].max(4)),
                n => n,
            };
            let mut out = Vec::new();
            for pair in self.knots[d].windows(2) {
                for i in 0..per_span {
                    out.push(pair[0] + (pair[1] - pair[0]) * i as f64 / per_span as f64);
                }
            }
            out.extend(self.knots[d].last());
            out
        });
        let mut points = Vec::with_capacity(parameters[0].len() * parameters[1].len());
        for &u in &parameters[0] {
            for &v in &parameters[1] {
                points.push(self.at(&full, u, v)[0]);
            }
        }
        Some(SurfaceGrid {
            full,
            parameters,
            points,
        })
    }

    /// The point at (u, v) (clamped to the knot ranges) and the derivatives along u and v.
    pub fn point(&self, grid: &SurfaceGrid, u: f64, v: f64) -> [V3; 3] {
        self.at(&grid.full, u, v)
    }

    /// How far `p` is from the surface and the parameters of the nearest point found: from
    /// each of the nearest grid points Newton steps that are shortened until they come closer.
    pub fn nearest(&self, grid: &SurfaceGrid, p: V3) -> (f64, [f64; 2]) {
        let distance = |q: V3| {
            let d = sub(p, q);
            dot(d, d).sqrt()
        };
        let columns = grid.parameters[1].len();
        crate::budget::spend(grid.points.len());
        let mut starts: Vec<(f64, [f64; 2])> = Vec::new();
        for (index, q) in grid.points.iter().enumerate() {
            let d = distance(*q);
            if starts.len() < GRID_STARTS || d < starts[starts.len() - 1].0 {
                let uv = [
                    grid.parameters[0][index / columns],
                    grid.parameters[1][index % columns],
                ];
                let at = starts.partition_point(|s| s.0 <= d);
                starts.insert(at, (d, uv));
                starts.truncate(GRID_STARTS);
            }
        }
        let range = |d: usize| (self.knots[d][0], self.knots[d][self.knots[d].len() - 1]);
        // past an end: on to the other end where the surface closes there, else stay
        let wrap = |d: usize, t: f64, other: f64| {
            let (lo, hi) = range(d);
            if t >= lo && t <= hi {
                return t;
            }
            let (near, far) = if t < lo { (lo, hi) } else { (hi, lo) };
            let at = |end: f64| {
                let (u, v) = if d == 0 { (end, other) } else { (other, end) };
                self.at(&grid.full, u, v)[0]
            };
            let (a, b) = (at(near), at(far));
            let gap = sub(a, b);
            let size = 1.0 + dot(a, a).sqrt();
            if dot(gap, gap).sqrt() <= 1e-9 * size && hi > lo {
                lo + (t - lo).rem_euclid(hi - lo)
            } else {
                near
            }
        };
        let mut best = (f64::INFINITY, [0.0; 2]);
        for &(_, [mut u, mut v]) in &starts {
            let [mut q, mut su, mut sv] = self.at(&grid.full, u, v);
            let mut d = distance(q);
            for _ in 0..40 {
                let r = sub(p, q);
                let (a, b, c) = (dot(su, su), dot(su, sv), dot(sv, sv));
                let (x, y) = (dot(su, r), dot(sv, r));
                let det = a * c - b * b;
                // on a degenerate edge only the direction that still moves the point is used
                let (step_u, step_v) = if det > 1e-12 * a * c && det > 0.0 {
                    ((x * c - y * b) / det, (y * a - x * b) / det)
                } else {
                    (
                        if a > 0.0 && a >= c { x / a } else { 0.0 },
                        if c > 0.0 && c > a { y / c } else { 0.0 },
                    )
                };
                let mut share = 1.0;
                let mut moved = false;
                for _ in 0..12 {
                    let (next_u, next_v) = (
                        wrap(0, u + share * step_u, v),
                        wrap(1, v + share * step_v, u),
                    );
                    let [next_q, next_su, next_sv] = self.at(&grid.full, next_u, next_v);
                    let next_d = distance(next_q);
                    if next_d < d {
                        (u, v, q, su, sv, d) = (next_u, next_v, next_q, next_su, next_sv, next_d);
                        moved = true;
                        break;
                    }
                    share /= 2.0;
                }
                if !moved {
                    break;
                }
            }
            if d < best.0 {
                best = (d, [u, v]);
            }
            if d <= 1e-9 {
                break;
            }
        }
        best
    }

    /// The same surface, a longer piece of it: `more[d]` is how far the first knot of
    /// direction `d` moves down and the last one up (docs/inventor/MAPPING.md "Border of a
    /// spline surface beside its faces"). Nothing inside the old range changes. `None` when an
    /// end to move is not clamped or a weight would not stay positive.
    pub fn longer(&self, more: [[f64; 2]; 2]) -> Option<SplineSurface> {
        let weight = |i: usize| self.weights.as_ref().map_or(1.0, |w| w[i]);
        // homogeneous: a point times its weight, and the weight
        let mut net: Vec<[f64; 4]> = (self.points.iter().enumerate())
            .map(|(i, p)| {
                [
                    p[0] * weight(i),
                    p[1] * weight(i),
                    p[2] * weight(i),
                    weight(i),
                ]
            })
            .collect();
        let mut out = self.clone();
        for d in 0..2 {
            if more[d] == [0.0; 2] {
                continue;
            }
            let (p, n) = (self.degree[d], self.count[d]);
            let old = self.full(d);
            let ends = [
                self.multiplicities[d].first(),
                self.multiplicities[d].last(),
            ];
            if n <= p || old.len() != n + p + 1 || ends != [Some(&(p + 1)); 2] {
                return None;
            }
            let mut new = old.clone();
            for i in 0..=p {
                new[i] -= more[d][0];
                new[n + i] += more[d][1];
            }
            for line in 0..self.count[1 - d] {
                let index = |i: usize| match d {
                    0 => i * self.count[1] + line,
                    _ => line * self.count[1] + i,
                };
                let row: Vec<[f64; 4]> = (0..n).map(|i| net[index(i)]).collect();
                // the first and the last `p` points: the end pieces at the new knots
                for (moved, span, points) in [(more[d][0], p, 0..p), (more[d][1], n - 1, n - p..n)]
                {
                    if moved != 0.0 {
                        for j in points {
                            net[index(j)] = blossom(&row, &old, p, span, &new[j + 1..=j + p]);
                        }
                    }
                }
            }
            let last = out.knots[d].len() - 1;
            out.knots[d][0] -= more[d][0];
            out.knots[d][last] += more[d][1];
        }
        if net.iter().any(|q| !(q[3] > 0.0)) {
            return None;
        }
        out.points = net
            .iter()
            .map(|q| [q[0] / q[3], q[1] / q[3], q[2] / q[3]])
            .collect();
        if let Some(weights) = &mut out.weights {
            *weights = net.iter().map(|q| q[3]).collect();
        }
        Some(out)
    }
}

/// The blossom of the piece of a B-spline (`points`, whole knot vector `full`, degree `p`) on
/// the knot span `span` at the arguments `at` (`p` of them): the piece's value when all are
/// equal, and at the `p` knots that follow a control point's index that control point, also
/// for knots outside the piece.
fn blossom(points: &[[f64; 4]], full: &[f64], p: usize, span: usize, at: &[f64]) -> [f64; 4] {
    let mut d: Vec<[f64; 4]> = points[span - p..=span].to_vec();
    for r in 1..=p {
        for i in (r..=p).rev() {
            let (lo, hi) = (full[span - p + i], full[span + 1 + i - r]);
            let a = (at[r - 1] - lo) / (hi - lo);
            for k in 0..4 {
                d[i][k] = (1.0 - a) * d[i - 1][k] + a * d[i][k];
            }
        }
    }
    d[p]
}

/// A ruled net for tests: degree 1 by 3 between two arcs of 45 degrees about z (radius 1 in
/// z = 0, radius 2.4 in z = 1.5), each arc two cubic pieces; u runs from 0 to 1 across, v
/// from 0 to 1 along.
#[cfg(test)]
pub(crate) fn ruled_between_arcs() -> SplineSurface {
    let arc = |r: f64, z: f64, a: f64, b: f64| {
        let k = 4.0 / 3.0 * ((b - a) / 4.0).tan() * r;
        let (p, q) = ([r * a.cos(), r * a.sin(), z], [r * b.cos(), r * b.sin(), z]);
        [
            p,
            [p[0] - k * a.sin(), p[1] + k * a.cos(), z],
            [q[0] + k * b.sin(), q[1] - k * b.cos(), z],
            q,
        ]
    };
    let quarter = std::f64::consts::FRAC_PI_4;
    let row = |r: f64, z: f64| {
        let (a, b) = (
            arc(r, z, 0.0, quarter / 2.0),
            arc(r, z, quarter / 2.0, quarter),
        );
        vec![a[0], a[1], a[2], b[1], b[2], b[3]]
    };
    SplineSurface {
        degree: [1, 3],
        knots: [vec![0.0, 1.0], vec![0.0, 0.5, 1.0]],
        multiplicities: [vec![2, 2], vec![4, 2, 4]],
        count: [2, 6],
        points: [row(1.0, 0.0), row(2.4, 1.5)].concat(),
        weights: None,
        closed: [false, false],
        forward: true,
        tolerance: 0.0,
        search: [0, 0],
    }
}

/// From how many of the nearest grid points the search for a nearest point starts.
const GRID_STARTS: usize = 4;

/// How much further than a vertex a point between the ends of an edge may lie from the
/// spline surface of its face (mm): curve and surface are fitted separately.
const SPLINE_EDGE: f64 = 0.01;

/// Into how many pieces an edge is cut to check that it lies on its face's spline surface.
const EDGE_SAMPLES: usize = 8;

/// Into how many pieces an edge is cut to measure how far it lies off a face given by numbers
/// (`Solid::edge_off`).
const OFF_SAMPLES: usize = 32;

/// Into how many pieces an edge is cut to measure the bands of its faces (`Solid::band`).
const BAND_SAMPLES: usize = 64;

/// The widest band (mm) looked for: the largest uncertainty written
/// ([`crate::step::UNCERTAINTY_MOST`]).
const BAND_REACH: f64 = 0.1;

/// Of how many knot spans of a spline edge points are taken to measure how far it lies off a
/// face given by numbers ([`Reader::edge_span_points`]).
const SPANS_MOST: usize = 32;

/// The most grid points per direction used to start the search for a nearest point.
const GRID_MOST: usize = 240;

#[derive(Debug, Clone, PartialEq)]
pub enum Loop {
    /// (index into [`Solid::edges`], along the edge) in loop order: the face lies on the left
    /// seen against its outward normal.
    Edges(Vec<(usize, bool)>),
    /// A boundary that is one point (index into [`Solid::points`]), e.g. the tip of a cone.
    Vertex(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Index into [`Solid::surfaces`].
    pub surface: usize,
    /// The outward normal is the surface normal (or its opposite).
    pub forward: bool,
    pub loops: Vec<Loop>,
    /// What rounded or cut an edge into this face, when its name says so: (the `index` of the
    /// fillet or chamfer feature, the name table key of the edge). FORMAT.md "Names on faces".
    pub blends: Vec<(u32, u32)>,
    /// The names that say which sketch entity of which feature made the face.
    pub made: Vec<FaceName>,
    /// The face ids of the design segment that stand for this face: (the `index` of the face
    /// id, the name table key of the face). FORMAT.md "Faces that a feature refers to".
    pub matched: Vec<(u32, u32)>,
}

/// The name of a face made from a sketch entity (FORMAT.md "Names on faces", kind
/// `NMx_Generated_Brep_tag`).
#[derive(Debug, Clone, PartialEq)]
pub struct FaceName {
    /// (the `index` of a feature, the number of its copy or -1): the features that copied the
    /// face, then the one that made it.
    pub makers: Vec<(u32, i32)>,
    /// The entity-attribute number in the maker's sketch (0 for a cap).
    pub entity: u32,
    /// 20 swept by a curve, 12 end cap, 4 start cap, ...
    pub kind: u32,
}

/// A name hung on a face.
enum Tag {
    Blend(u32, u32),
    Made(FaceName),
    Matched(u32, u32),
}

/// How far beyond its apex a face on an elliptical cone may reach, as the scale of the
/// cross-section there against the one at the surface's centre ([`Surface::scale`]): further
/// is the other half of the double cone, which the net written for it does not hold
/// (docs/inventor/MAPPING.md, `cone-surface (elliptical cone: a face beyond its apex)`).
pub const BEYOND_APEX: f64 = -1e-9;

/// The final bodies of a part. Lengths are mm.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solid {
    /// Version number of the stream (22900 for Inventor 2024).
    pub version: u32,
    /// Whether streams of this version are among those the layout was worked out on.
    pub version_known: bool,
    /// Vertex positions.
    pub points: Vec<V3>,
    pub curves: Vec<Curve>,
    pub edges: Vec<Edge>,
    /// For every edge of `edges` three points on it: a quarter, half and three quarters of the
    /// way along (in the parameter of its curve).
    pub inner: Vec<[V3; 3]>,
    pub surfaces: Vec<Surface>,
    pub faces: Vec<Face>,
    /// Each closed solid as indices into `faces`: its outer shell.
    pub solids: Vec<Vec<usize>>,
    /// For each solid its hollows: the shells of the voids inside it, as indices into `faces`.
    /// Their faces point out of the material like all others, that is into the void.
    pub voids: Vec<Vec<Vec<usize>>>,
    /// Bodies in the stream that are not solids of the part (surfaces, construction bodies):
    /// they are left out.
    pub other_bodies: usize,
    /// The largest tolerance (mm) of the tolerant vertices and edges used: how far an edge may
    /// end from its vertex or run from its faces. 0 when the model has none.
    pub gap: f64,
    /// The largest distance (mm) found between an edge and the surface of a face it bounds
    /// (docs/inventor/MAPPING.md "The uncertainty written"): the stored intersection curves are
    /// approximations. Measured at the edge's ends and, on a surface given by numbers, at 31
    /// points evenly between them and three in each knot span of a spline edge; on a spline
    /// surface at the seven points the reader checks anyway. 0 for a model whose edges all
    /// lie on their faces.
    pub edge_off: f64,
    /// The length (mm) of the shortest edge, along its ends and seven points between them;
    /// 0 when no edge was measured.
    pub shortest_edge: f64,
    /// The narrowest band of a face (mm): the smallest distance that two edges of one face
    /// that share no vertex keep along a stretch of the one (three points in a row of
    /// [`BAND_SAMPLES`] pieces), as between the two circles of a thin ring on a cylinder. A
    /// touch at one point (a circle tangent to a line) is not a band. 0 when no two such edges
    /// come within the uncertainty the STEP writer may give (at most [`BAND_REACH`]; nothing
    /// is measured for a solid whose edges lie on their faces; docs/inventor/MAPPING.md "The
    /// uncertainty written").
    pub band: f64,
}

impl Solid {
    /// The largest fit tolerance (mm) among the spline surfaces the faces lie on: how far a
    /// face may be from the true face of the part. 0 when every face is on an exact surface.
    pub fn surface_tolerance(&self) -> f64 {
        self.faces
            .iter()
            .map(|face| match &self.surfaces[face.surface] {
                Surface::Spline(net) => net.tolerance,
                _ => 0.0,
            })
            .fold(0.0, f64::max)
    }

    /// Points that show how far the bodies reach: the vertices, three points inside every
    /// edge and, for an edge on a circle or an ellipse, the corners of the box around the
    /// whole curve. An estimate from outside for round edges; a face that bulges beyond its
    /// edges (a sphere, a torus) can still reach further.
    pub fn reach(&self) -> Vec<V3> {
        let mut out = self.points.clone();
        out.extend(self.inner.iter().flatten().copied());
        for e in &self.edges {
            if let Some(Curve::Ellipse {
                centre,
                normal,
                major,
                radius,
                ratio,
            }) = self.curves.get(e.curve)
            {
                let along = crate::geom::mul(*major, *radius);
                let across = crate::geom::mul(crate::geom::cross(*normal, *major), radius * ratio);
                for (a, b) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    out.push([
                        centre[0] + a * along[0] + b * across[0],
                        centre[1] + a * along[1] + b * across[1],
                        centre[2] + a * along[2] + b * across[2],
                    ]);
                }
            }
        }
        out
    }

    /// The separate pieces of all solids: in the outer shell of each solid the groups of faces
    /// that hang together through edges they share. A solid whose pieces touch only along an
    /// edge written once per piece or at a vertex, or not at all, is one solid here and in
    /// its STEP, and more than one piece; SolidCraft's rebuild makes a body of each
    /// (docs/inventor/MAPPING.md "One body in several pieces").
    pub fn pieces(&self) -> usize {
        let mut count = 0;
        for shell in &self.solids {
            // union-find over the faces of the shell, joined by every edge they share
            let mut up: Vec<usize> = (0..shell.len()).collect();
            fn top(up: &mut [usize], mut i: usize) -> usize {
                while up[i] != i {
                    up[i] = up[up[i]];
                    i = up[i];
                }
                i
            }
            let mut owner: HashMap<usize, usize> = HashMap::new();
            for (k, &f) in shell.iter().enumerate() {
                for l in &self.faces[f].loops {
                    let Loop::Edges(uses) = l else { continue };
                    for &(e, _) in uses {
                        match owner.get(&e) {
                            Some(&other) => {
                                let (a, b) = (top(&mut up, k), top(&mut up, other));
                                up[a] = b;
                            }
                            None => {
                                owner.insert(e, k);
                            }
                        }
                    }
                }
            }
            count += (0..shell.len()).filter(|&k| top(&mut up, k) == k).count();
        }
        count
    }

    /// `[min, max]` of the vertices; `None` without vertices. Curved faces can reach further.
    pub fn vertex_box(&self) -> Option<[V3; 2]> {
        let first = *self.points.first()?;
        let mut b = [first, first];
        for p in &self.points {
            for i in 0..3 {
                b[0][i] = b[0][i].min(p[i]);
                b[1][i] = b[1][i].max(p[i]);
            }
        }
        Some(b)
    }
}

// ---- the tagged stream ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Value<'a> {
    Int(i32),
    Float(f64),
    Text(&'a [u8]),
    Flag(bool),
    Ref(i32),
    Name(&'a [u8], bool),
    Open,
    Close,
    End,
    Triple(V3),
    Enum(i32),
    Other,
}

fn f64_at(data: &[u8], at: usize) -> Option<f64> {
    Some(f64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn i32_at(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The value at `at` and the position after it. `Err` names the reason.
fn value(data: &[u8], at: usize) -> Result<(Value<'_>, usize), String> {
    let short = || "stream ends inside a value".to_string();
    let tag = *data.get(at).ok_or_else(short)?;
    let p = at + 1;
    let bytes = |from: usize, n: usize| data.get(from..from + n).ok_or_else(short);
    Ok(match tag {
        0x04 => (Value::Int(i32_at(data, p).ok_or_else(short)?), p + 4),
        0x06 => (Value::Float(f64_at(data, p).ok_or_else(short)?), p + 8),
        0x07 | 0x0d | 0x0e => {
            let n = *data.get(p).ok_or_else(short)? as usize;
            let text = bytes(p + 1, n)?;
            let v = match tag {
                0x07 => Value::Text(text),
                _ => Value::Name(text, tag == 0x0d),
            };
            (v, p + 1 + n)
        }
        0x08 => {
            let n = u16::from_le_bytes(bytes(p, 2)?.try_into().unwrap_or_default()) as usize;
            (Value::Text(bytes(p + 2, n)?), p + 2 + n)
        }
        // 09: the text of a T-spline (docs/fusion/FORMAT.md "The tag `09`"), counted as 12 is
        0x09 | 0x12 => {
            let n = u32::from_le_bytes(bytes(p, 4)?.try_into().unwrap_or_default()) as usize;
            (Value::Text(bytes(p + 4, n)?), p + 4 + n)
        }
        // 0B is the plain value of every flag (forward, unbounded, one-sided)
        0x0a => (Value::Flag(true), p),
        0x0b => (Value::Flag(false), p),
        0x0c => (Value::Ref(i32_at(data, p).ok_or_else(short)?), p + 4),
        0x0f => (Value::Open, p),
        0x10 => (Value::Close, p),
        0x11 => (Value::End, p),
        0x13 | 0x14 => {
            let mut v = [0.0; 3];
            for (i, x) in v.iter_mut().enumerate() {
                *x = f64_at(data, p + 8 * i).ok_or_else(short)?;
            }
            (Value::Triple(v), p + 24)
        }
        0x15 => (Value::Enum(i32_at(data, p).ok_or_else(short)?), p + 4),
        0x16 => (Value::Other, bytes(p, 16).map(|_| p + 16)?),
        0x17 => (Value::Other, bytes(p, 8).map(|_| p + 8)?),
        other => return Err(format!("unknown tag {other:02X}")),
    })
}

/// The name of a record. A solid has hundreds of thousands of records and a few dozen
/// names, so each name is kept once and shared: copying a record copies no text.
#[derive(Clone, Debug)]
struct Name(Rc<str>);

impl std::ops::Deref for Name {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Name) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl PartialEq<str> for Name {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for Name {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}

impl From<Name> for String {
    fn from(name: Name) -> String {
        name.0.as_ref().to_string()
    }
}

/// One record of the current model: its name and where its fields lie.
#[derive(Clone)]
struct Record {
    name: Name,
    fields: std::ops::Range<usize>,
}

struct Stream<'a> {
    data: &'a [u8],
    version: u32,
    records: Vec<Record>,
    /// Where each definition group that is not a reference starts (after its open tag), in
    /// stream order: what `ref` numbers count.
    definitions: Vec<usize>,
}

/// One step of the history kept behind the current model: what it changed, as pairs (record
/// before, record after) in the order written. A record that was made has no "before", one
/// that was removed no "after"; for a changed record "before" is a copy of it as it was.
struct State {
    changes: Vec<(Option<usize>, Option<usize>)>,
}

/// What lies behind the history marker of a solid node.
struct Behind {
    records: Vec<Record>,
    definitions: Vec<usize>,
    /// The history's steps, the newest first.
    history: Vec<State>,
}

/// A solid node split into its records, once for every question asked of it: the records of
/// the current model at once, those behind the history marker and the history's steps when
/// the first question needs them. Every function that takes a `Parsed` must be given the
/// node it was made of.
pub struct Parsed {
    version: u32,
    records: Vec<Record>,
    definitions: Vec<usize>,
    /// Where the history's own fields start (after the marker's name).
    behind_at: usize,
    names: RefCell<HashMap<String, Name>>,
    behind: OnceCell<Result<Behind, Blocked>>,
}

impl Parsed {
    /// Splits `node` into the records of the current model (everything before the history).
    pub fn of(node: &[u8]) -> Result<Parsed, Blocked> {
        Parsed::of_stream(node, false, true)
    }

    /// As [`Parsed::of`] for a stream that may hold the current model alone, with no history
    /// behind it: what asks for the history is then refused.
    pub fn of_model(stream: &[u8]) -> Result<Parsed, Blocked> {
        Parsed::of_stream(stream, true, true)
    }

    /// As [`Parsed::of_model`] for a solid blob of a Fusion design that has a history
    /// (`.smbh`): the first number of its header is not the millimetres per unit, which are
    /// [`layouts::SOLID_MM_PER_UNIT`] all the same (docs/fusion/FORMAT.md "The solids").
    pub fn of_history_blob(stream: &[u8]) -> Result<Parsed, Blocked> {
        Parsed::of_stream(stream, true, false)
    }

    fn of_stream(node: &[u8], may_end: bool, unit_given: bool) -> Result<Parsed, Blocked> {
        let malformed = |what: &str| Blocked::one(format!("malformed stream ({what})"));
        let at = node
            .windows(MAGIC.len())
            .take(64)
            .position(|w| w == MAGIC || w == MAGIC_OLD)
            .ok_or_else(|| malformed("no ASM BinaryFile4 text"))?;
        let mut p = at + MAGIC.len();
        let version = i32_at(node, p).ok_or_else(|| malformed("short header"))? as u32;
        p += 16;
        // three texts, then mm per unit and two tolerances
        for i in 0..6 {
            match value(node, p) {
                Ok((Value::Text(_), next)) if i < 3 => p = next,
                Ok((Value::Float(scale), next)) if i >= 3 => {
                    if i == 3 && unit_given && scale != layouts::SOLID_MM_PER_UNIT {
                        return Err(Blocked::one(format!("unit scale {scale}")));
                    }
                    p = next;
                }
                _ => return Err(malformed("header values")),
            }
        }
        let mut names = HashMap::new();
        let (records, definitions, _) = scan_to(node, &mut p, false, may_end, &mut names)?;
        Ok(Parsed {
            version,
            records,
            definitions,
            behind_at: p,
            names: RefCell::new(names),
            behind: OnceCell::new(),
        })
    }

    /// The records of the current model.
    fn stream<'a>(&self, node: &'a [u8]) -> Stream<'a> {
        Stream {
            data: node,
            version: self.version,
            records: self.records.clone(),
            definitions: self.definitions.clone(),
        }
    }

    /// As [`Parsed::stream`], with the records kept behind the history marker too (numbered
    /// on from those of the current model) and the history's steps, the newest first.
    fn with_history<'a>(&self, node: &'a [u8]) -> Result<(Stream<'a>, &[State]), Blocked> {
        let behind = self.behind.get_or_init(|| {
            let mut p = self.behind_at;
            let (records, definitions, history) =
                scan(node, &mut p, true, &mut self.names.borrow_mut())?;
            Ok(Behind {
                records,
                definitions,
                history,
            })
        });
        let behind = behind.as_ref().map_err(Blocked::clone)?;
        let mut stream = Stream {
            data: node,
            version: self.version,
            records: Vec::with_capacity(self.records.len() + behind.records.len()),
            definitions: Vec::with_capacity(self.definitions.len() + behind.definitions.len()),
        };
        stream.records.extend_from_slice(&self.records);
        stream.records.extend_from_slice(&behind.records);
        stream.definitions.extend_from_slice(&self.definitions);
        stream.definitions.extend_from_slice(&behind.definitions);
        Ok((stream, &behind.history))
    }
}

/// Splits the node into the records of the current model (everything before the history).
#[cfg(test)]
fn records(node: &[u8]) -> Result<Stream<'_>, Blocked> {
    Ok(Parsed::of(node)?.stream(node))
}

/// As [`records`], with the records kept behind the history marker too (numbered on from
/// those of the current model) and the history's steps, the newest first.
#[cfg(test)]
fn records_and_history(node: &[u8]) -> Result<(Stream<'_>, Vec<State>), Blocked> {
    let parsed = Parsed::of(node)?;
    let stream = parsed.with_history(node)?.0;
    let history = parsed
        .behind
        .into_inner()
        .and_then(Result::ok)
        .map(|b| b.history);
    Ok((stream, history.unwrap_or_default()))
}

/// The fields of the `history_stream` at `p` (the state the model is in) and of the
/// `delta_state` records after it; `p` is left at the record that follows them.
fn states(node: &[u8], p: &mut usize) -> Result<Vec<State>, String> {
    let bad = || "malformed history".to_string();
    let next = |p: &mut usize| -> Result<Value<'_>, String> {
        let (v, after) = value(node, *p)?;
        *p = after;
        Ok(v)
    };
    let reference = |v: Value| match v {
        Value::Ref(r) => Ok(usize::try_from(r).ok()),
        _ => Err(bad()),
    };
    // history_stream: 4 numbers, 4 references; the second is the state the model is in
    if !matches!(next(p)?, Value::Name(b"history_stream", true)) {
        return Err(bad());
    }
    let mut current = None;
    for i in 0..8 {
        match (i, next(p)?) {
            (0..=3, Value::Int(_)) => {}
            (5, v) => current = reference(v)?,
            (4 | 6 | 7, Value::Ref(_)) => {}
            _ => return Err(bad()),
        }
    }
    if next(p)? != Value::End {
        return Err(bad());
    }
    // (the state before, what it changed) for every delta_state, in stream order
    let mut all: Vec<(Option<usize>, State)> = Vec::new();
    loop {
        let at = *p;
        if !matches!(next(p)?, Value::Name(name, true) if name == STATE.as_bytes()) {
            *p = at;
            break;
        }
        let mut before = None;
        for i in 0..9 {
            match (i, next(p)?) {
                (0..=2, Value::Int(_)) | (8, Value::Flag(_)) => {}
                (4, v) => before = reference(v)?,
                (3 | 5 | 6 | 7, Value::Ref(_)) => {}
                _ => return Err(bad()),
            }
        }
        let mut changes = Vec::new();
        // boards of changes, each ended by a 0; a 0 ends the boards
        while next(p)? == Value::Int(1) {
            if !matches!((next(p)?, next(p)?), (Value::Ref(_), Value::Int(_))) {
                return Err(bad());
            }
            while next(p)? == Value::Int(1) {
                changes.push((reference(next(p)?)?, reference(next(p)?)?));
            }
        }
        if (next(p)?, next(p)?) != (Value::Int(0), Value::End) {
            return Err(bad());
        }
        all.push((before, State { changes }));
    }
    let mut order = Vec::new();
    let mut slots: Vec<Option<(Option<usize>, State)>> = all.into_iter().map(Some).collect();
    while let Some((before, state)) = current.and_then(|c| slots.get_mut(c)?.take()) {
        order.push(state);
        current = before;
    }
    Ok(order)
}

/// The records from `p` on, where each definition group among them that is not a reference
/// starts, and the history's steps. With `behind` false `p` is at the first record of the
/// node and is left where the history's own fields start (after the marker's name); with
/// `behind` true it is there, and everything up to the end of the node is read.
#[allow(clippy::type_complexity)]
fn scan(
    node: &[u8],
    p: &mut usize,
    behind: bool,
    names: &mut HashMap<String, Name>,
) -> Result<(Vec<Record>, Vec<usize>, Vec<State>), Blocked> {
    scan_to(node, p, behind, false, names)
}

/// As [`scan`]; with `may_end` the records of the current model may run to the end of the
/// data with no history behind them (a Fusion `.smb`, docs/fusion/FORMAT.md "The solids").
#[allow(clippy::type_complexity)]
fn scan_to(
    node: &[u8],
    p: &mut usize,
    behind: bool,
    may_end: bool,
    names: &mut HashMap<String, Name>,
) -> Result<(Vec<Record>, Vec<usize>, Vec<State>), Blocked> {
    let malformed = |what: &str| Blocked::one(format!("malformed stream ({what})"));
    let mut out = Vec::new();
    let mut definitions = Vec::new();
    let mut history = Vec::new();
    if behind {
        history = states(node, p).map_err(Blocked::one)?;
    }
    let mut name = String::new();
    loop {
        name.clear();
        // name parts
        let fields_start = loop {
            match value(node, *p).map_err(Blocked::one)? {
                (Value::Name(part, last), next) => {
                    if !name.is_empty() {
                        name.push('-');
                    }
                    name.push_str(&String::from_utf8_lossy(part));
                    *p = next;
                    if last {
                        break *p;
                    }
                }
                _ => return Err(malformed("a record without a name")),
            }
        };
        if name == HISTORY || name == HISTORY_OLD {
            if !behind {
                break;
            }
            history = states(node, p).map_err(Blocked::one)?;
            continue;
        }
        if name == DATA_END || name == DATA_END_OLD {
            if behind || may_end {
                break;
            }
            return Err(malformed("no history marker"));
        }
        if (name == HISTORY_END || name == HISTORY_END_OLD) && behind {
            continue;
        }
        let mut opened = false;
        loop {
            let (v, next) = value(node, *p).map_err(Blocked::one)?;
            if v == Value::End {
                let name = match names.get(name.as_str()) {
                    Some(known) => known.clone(),
                    None => {
                        let new = Name(Rc::from(name.as_str()));
                        names.insert(name.clone(), new.clone());
                        new
                    }
                };
                out.push(Record {
                    name,
                    fields: fields_start..*p,
                });
                *p = next;
                break;
            }
            if opened && !matches!(v, Value::Name(b"ref", _)) {
                definitions.push(*p);
            }
            opened = v == Value::Open;
            *p = next;
        }
    }
    Ok((out, definitions, history))
}

/// Reads the fields of one record in order. Any surprise is `Err(())`: the record is malformed.
struct Fields<'a> {
    data: &'a [u8],
    at: usize,
    end: usize,
}

type Field<T> = Result<T, ()>;

impl<'a> Fields<'a> {
    fn next(&mut self) -> Field<Value<'a>> {
        if self.at >= self.end {
            return Err(());
        }
        let (v, next) = value(self.data, self.at).map_err(|_| ())?;
        self.at = next;
        Ok(v)
    }

    fn reference(&mut self) -> Field<Option<usize>> {
        match self.next()? {
            Value::Ref(-1) => Ok(None),
            Value::Ref(n) if n >= 0 => Ok(Some(n as usize)),
            _ => Err(()),
        }
    }

    fn int(&mut self) -> Field<i32> {
        match self.next()? {
            Value::Int(n) => Ok(n),
            _ => Err(()),
        }
    }

    fn float(&mut self) -> Field<f64> {
        match self.next()? {
            Value::Float(v) if v.is_finite() => Ok(v),
            _ => Err(()),
        }
    }

    /// `true` for tag 0A (reversed, bounded, surface body), `false` for 0B.
    fn flag(&mut self) -> Field<bool> {
        match self.next()? {
            Value::Flag(v) => Ok(v),
            _ => Err(()),
        }
    }

    fn enumeration(&mut self) -> Field<i32> {
        match self.next()? {
            Value::Enum(n) => Ok(n),
            _ => Err(()),
        }
    }

    fn name(&mut self) -> Field<&'a [u8]> {
        match self.next()? {
            Value::Name(text, _) => Ok(text),
            _ => Err(()),
        }
    }

    fn open(&mut self) -> Field<()> {
        match self.next()? {
            Value::Open => Ok(()),
            _ => Err(()),
        }
    }

    /// The B-spline of a curve definition (FORMAT.md "Spline curves"), starting at the name
    /// `nubs` or `nurbs`, up to and with the fit tolerance. Lengths become mm.
    fn spline(&mut self) -> Field<Curve> {
        let rational = match self.name()? {
            b"nubs" => false,
            b"nurbs" => true,
            _ => return Err(()),
        };
        let degree = usize::try_from(self.int()?).map_err(|_| ())?;
        let closed = match self.enumeration()? {
            0 => false,
            1 | 2 => true,
            _ => return Err(()),
        };
        let count = usize::try_from(self.int()?).map_err(|_| ())?;
        let (knots, multiplicities, n) = self.knots(degree, count)?;
        let mut points = Vec::with_capacity(n);
        let mut weights = Vec::new();
        for _ in 0..n {
            points.push(mul([self.float()?, self.float()?, self.float()?], MM));
            if rational {
                let w = self.float()?;
                if w <= 0.0 {
                    return Err(());
                }
                weights.push(w);
            }
        }
        let tolerance = self.float()?;
        if tolerance < 0.0 {
            return Err(());
        }
        Ok(Curve::Spline {
            degree,
            knots,
            multiplicities,
            points,
            weights: rational.then_some(weights),
            closed,
            tolerance: tolerance * MM,
        })
    }

    /// `count` knots with their multiplicities, as (knots, full multiplicities, number of
    /// points in that direction).
    fn knots(&mut self, degree: usize, count: usize) -> Field<(Vec<f64>, Vec<usize>, usize)> {
        if degree == 0 || degree > 25 || count < 2 || count > (self.end - self.at) / 14 {
            return Err(());
        }
        let mut knots = Vec::with_capacity(count);
        let mut multiplicities = Vec::with_capacity(count);
        for _ in 0..count {
            let knot = self.float()?;
            let m = usize::try_from(self.int()?).map_err(|_| ())?;
            if m == 0 || m > degree || knots.last().is_some_and(|last| knot <= *last) {
                return Err(());
            }
            knots.push(knot);
            multiplicities.push(m);
        }
        // the ends are stored with one less than the full knot vector has
        if multiplicities[0] != degree || multiplicities[count - 1] != degree {
            return Err(());
        }
        let total: usize = multiplicities.iter().sum();
        multiplicities[0] += 1;
        multiplicities[count - 1] += 1;
        Ok((knots, multiplicities, total + 1 - degree))
    }

    /// The net of a surface definition (FORMAT.md "Spline surfaces"), starting at the name
    /// `nubs` or `nurbs`, up to and with the fit tolerance. Lengths become mm.
    fn net(&mut self) -> Field<SplineSurface> {
        let rational = match self.name()? {
            b"nubs" => false,
            b"nurbs" => true,
            _ => return Err(()),
        };
        let degree = [0, 1].map(|_| self.int().ok().and_then(|d| usize::try_from(d).ok()));
        let (Some(degree_u), Some(degree_v)) = (degree[0], degree[1]) else {
            return Err(());
        };
        if rational {
            // in which directions it is rational: `both`, `u` or `v`
            self.name()?;
        }
        let mut closed = [false; 2];
        for c in &mut closed {
            *c = match self.enumeration()? {
                0 => false,
                1 | 2 => true,
                _ => return Err(()),
            };
        }
        // where the surface shrinks to a point
        for _ in 0..2 {
            if !(0..=3).contains(&self.enumeration()?) {
                return Err(());
            }
        }
        let counts = [self.int()?, self.int()?].map(|n| usize::try_from(n).unwrap_or(0));
        let (knots_u, multiplicities_u, nu) = self.knots(degree_u, counts[0])?;
        let (knots_v, multiplicities_v, nv) = self.knots(degree_v, counts[1])?;
        let total = nu.checked_mul(nv).ok_or(())?;
        if total > (self.end - self.at) / 27 {
            return Err(());
        }
        let mut points = vec![[0.0; 3]; total];
        let mut weights = vec![1.0; if rational { total } else { 0 }];
        // stored with u running fastest
        for j in 0..nv {
            for i in 0..nu {
                let index = i * nv + j;
                points[index] = mul([self.float()?, self.float()?, self.float()?], MM);
                if rational {
                    let w = self.float()?;
                    if w <= 0.0 {
                        return Err(());
                    }
                    weights[index] = w;
                }
            }
        }
        let tolerance = self.float()?;
        if tolerance < 0.0 {
            return Err(());
        }
        Ok(SplineSurface {
            degree: [degree_u, degree_v],
            knots: [knots_u, knots_v],
            multiplicities: [multiplicities_u, multiplicities_v],
            count: [nu, nv],
            points,
            weights: rational.then_some(weights),
            closed,
            forward: true,
            tolerance: tolerance * MM,
            search: [0; 2],
        })
    }

    /// Looks through the rest of a surface definition (not into its nested groups) for its
    /// net. `None`: the definition closes without one.
    fn find_net(&mut self) -> Field<Option<SplineSurface>> {
        let mut depth = 0usize;
        loop {
            let at = self.at;
            match self.next()? {
                Value::Open => depth += 1,
                Value::Close if depth == 0 => return Ok(None),
                Value::Close => depth -= 1,
                Value::End => return Err(()),
                Value::Name(b"nubs" | b"nurbs", _) if depth == 0 => {
                    let after = self.at;
                    self.at = at;
                    match self.net() {
                        Ok(net) => return Ok(Some(net)),
                        // a curve of the recipe
                        Err(()) => self.at = after,
                    }
                }
                _ => {}
            }
        }
    }

    /// A range end that must be bounded: its value.
    fn bound(&mut self) -> Field<f64> {
        if self.flag()? {
            self.float()
        } else {
            Err(())
        }
    }

    /// The numbers of a helix (FORMAT.md "Helix curves and surfaces"), from its range on.
    fn helix(&mut self) -> Field<helix::Stored> {
        let stored = helix::Stored {
            range: (self.bound()?, self.bound()?),
            centre: self.triple()?,
            major: self.triple()?,
            minor: self.triple()?,
            pitch: self.triple()?,
            taper: self.float()?,
            axis: self.triple()?,
        };
        // nothing it was made from: no surfaces, no curves in their parameters
        for name in [&b"null_surface"[..], b"null_surface", b"nullbs", b"nullbs"] {
            if self.name()? != name {
                return Err(());
            }
        }
        Ok(stored)
    }

    fn close(&mut self) -> Field<()> {
        match self.next()? {
            Value::Close => Ok(()),
            _ => Err(()),
        }
    }

    fn triple(&mut self) -> Field<V3> {
        match self.next()? {
            Value::Triple(v) if v.iter().all(|x| x.is_finite()) => Ok(v),
            _ => Err(()),
        }
    }

    fn text(&mut self) -> Field<()> {
        match self.next()? {
            Value::Text(_) => Ok(()),
            _ => Err(()),
        }
    }

    /// A range end: unbounded, or bounded with its value.
    fn range_end(&mut self) -> Field<()> {
        if self.flag()? {
            self.float()?;
        }
        Ok(())
    }

    fn common(&mut self) -> Field<()> {
        self.reference()?;
        self.int()?;
        self.reference()?;
        Ok(())
    }

    fn done(&self) -> Field<()> {
        if self.at == self.end {
            Ok(())
        } else {
            Err(())
        }
    }
}

// ---- from records to the model ----------------------------------------------------------

struct Coedge {
    /// Its loop.
    owner: Option<usize>,
    next: usize,
    partner: Option<usize>,
    edge: usize,
    reversed: bool,
}

struct Reader<'a> {
    stream: Stream<'a>,
    out: Solid,
    reasons: BTreeSet<String>,
    vertices: HashMap<usize, usize>,
    curves: HashMap<usize, usize>,
    /// By the record and, for an edge that is taken once per piece of material it bounds
    /// (`Reader::wedge`), the piece.
    edges: HashMap<(usize, Option<usize>), usize>,
    surfaces: HashMap<usize, usize>,
    /// For the spline surfaces met (index into `Solid::surfaces`): what finds nearest points.
    grids: HashMap<usize, Option<SurfaceGrid>>,
    /// For every edge of `Solid::edges` the parameters of its curve at its start and end.
    spans: Vec<(f64, f64)>,
    /// For every point of `Solid::points` and every edge of `Solid::edges` its tolerance (mm),
    /// 0 for a plain vertex or edge.
    point_gaps: Vec<f64>,
    edge_gaps: Vec<f64>,
}

/// A step that could not be done; the reason is already in `Reader::reasons`.
struct Stop;

const MM: f64 = layouts::SOLID_MM_PER_UNIT;

impl<'a> Reader<'a> {
    fn stop<T>(&mut self, reason: impl Into<String>) -> Result<T, Stop> {
        self.reasons.insert(reason.into());
        Err(Stop)
    }

    /// The fields of record `number`, which must be named `name` (after the common fields).
    fn fields(&mut self, number: usize, name: &str) -> Result<Fields<'a>, Stop> {
        let Some(record) = self.stream.records.get(number) else {
            return self.stop(format!("malformed {name} (reference outside the model)"));
        };
        if record.name != name {
            let other = record.name.clone();
            return self.stop(other);
        }
        let mut f = Fields {
            data: self.stream.data,
            at: record.fields.start,
            end: record.fields.end,
        };
        if f.common().is_err() {
            return self.stop(format!("malformed {name}"));
        }
        Ok(f)
    }

    /// Runs `read` on the record's fields; a field that is not as documented is a reason.
    fn decode<T>(
        &mut self,
        number: usize,
        name: &str,
        read: impl FnOnce(&mut Fields<'a>) -> Field<T>,
    ) -> Result<T, Stop> {
        let mut f = self.fields(number, name)?;
        match read(&mut f).and_then(|v| f.done().map(|()| v)) {
            Ok(v) => Ok(v),
            Err(()) => self.stop(format!("malformed {name}")),
        }
    }

    /// As [`Reader::decode`] for a record that is `plain` or its tolerant variant; `read` is
    /// told which.
    fn decode_either<T>(
        &mut self,
        number: usize,
        plain: &str,
        tolerant: &str,
        read: impl FnOnce(&mut Fields<'a>, bool) -> Field<T>,
    ) -> Result<T, Stop> {
        let is_tolerant = self.stream.records.get(number).map(|r| &*r.name) == Some(tolerant);
        let name = if is_tolerant { tolerant } else { plain };
        self.decode(number, name, |f| read(f, is_tolerant))
    }

    fn vertex(&mut self, number: usize) -> Result<usize, Stop> {
        if let Some(&i) = self.vertices.get(&number) {
            return Ok(i);
        }
        let (point, gap) =
            self.decode_either(number, "vertex", "tvertex-vertex", |f, tolerant| {
                f.reference()?;
                f.int()?;
                let point = f.reference()?.ok_or(())?;
                let mut gap = 0.0;
                if tolerant {
                    f.float()?;
                    gap = f.float()?.max(f.float()?);
                    if f.at < f.end {
                        f.int()?;
                    }
                }
                Ok((point, gap))
            })?;
        let p = self.decode(point, "point", |f| f.triple())?;
        if gap < 0.0 {
            return self.stop("malformed tvertex-vertex");
        }
        self.out.gap = self.out.gap.max(gap * MM);
        self.point_gaps.push(gap * MM);
        self.out.points.push(mul(p, MM));
        let i = self.out.points.len() - 1;
        self.vertices.insert(number, i);
        Ok(i)
    }

    fn curve(&mut self, number: usize) -> Result<usize, Stop> {
        if let Some(&i) = self.curves.get(&number) {
            return Ok(i);
        }
        let name = self.name(number);
        let curve = match name.as_str() {
            "straight-curve" => {
                let (origin, direction) = self.decode(number, &name, |f| {
                    let v = (f.triple()?, f.triple()?);
                    f.range_end()?;
                    f.range_end()?;
                    Ok(v)
                })?;
                let Some(direction) = unit(direction) else {
                    return self.stop("malformed straight-curve");
                };
                Curve::Line {
                    origin: mul(origin, MM),
                    direction,
                }
            }
            "ellipse-curve" => {
                let (centre, normal, major, ratio) = self.decode(number, &name, |f| {
                    let v = (f.triple()?, f.triple()?, f.triple()?, f.float()?);
                    f.range_end()?;
                    f.range_end()?;
                    Ok(v)
                })?;
                let (Some(normal), Some(direction)) = (unit(normal), unit(major)) else {
                    return self.stop("malformed ellipse-curve");
                };
                if ratio <= 0.0 || dot(normal, direction).abs() > 1e-6 {
                    return self.stop("malformed ellipse-curve");
                }
                Curve::Ellipse {
                    centre: mul(centre, MM),
                    normal,
                    major: direction,
                    radius: dot(major, major).sqrt() * MM,
                    ratio,
                }
            }
            "intcurve-curve" => self.spline_curve(number)?,
            _ => return self.stop(name),
        };
        self.out.curves.push(curve);
        let i = self.out.curves.len() - 1;
        self.curves.insert(number, i);
        Ok(i)
    }

    /// An `intcurve-curve`: its spline, turned round when the curve runs against it.
    fn spline_curve(&mut self, number: usize) -> Result<Curve, Stop> {
        const NAME: &str = "intcurve-curve";
        let (reversed, mut f, kind) = self.definition(number, NAME)?;
        if !kind.ends_with(b"int_cur") {
            return self.stop("malformed intcurve-curve (reference)");
        }
        if kind == b"helix_int_cur" {
            // no points: the helix itself, written as a spline that stays near it
            let mut body = || -> Field<helix::Stored> {
                f.int()?;
                let stored = f.helix()?;
                f.close()?;
                Ok(stored)
            };
            let Ok(stored) = body() else {
                return self.stop("malformed intcurve-curve");
            };
            let curve = match stored.helix(MM) {
                Ok(h) => helix::curve(&h),
                Err(why) => return self.stop(format!("intcurve-curve (helix_int_cur: {why})")),
            };
            return Ok(if reversed { reverse(curve) } else { curve });
        }
        let mut body = || -> Field<Curve> {
            f.int()?;
            f.enumeration()?;
            f.spline()
        };
        let Ok(curve) = body() else {
            // a kind that is not a spline with points
            let kind = String::from_utf8_lossy(kind).into_owned();
            return self.stop(format!("intcurve-curve ({kind})"));
        };
        Ok(if reversed { reverse(curve) } else { curve })
    }

    /// The head of a record with a definition group (`intcurve-curve`, `spline-surface`): its
    /// `sense` is reversed, the fields after the definition's name, that name. A `ref` is
    /// followed to the definition it stands for.
    fn definition(
        &mut self,
        number: usize,
        name: &str,
    ) -> Result<(bool, Fields<'a>, &'a [u8]), Stop> {
        let mut f = self.fields(number, name)?;
        let mut head = || -> Field<(bool, Option<usize>)> {
            let reversed = f.flag()?;
            f.open()?;
            let at = f.at;
            if f.name()? == b"ref" {
                let n = usize::try_from(f.int()?).map_err(|_| ())?;
                return Ok((reversed, Some(n)));
            }
            f.at = at;
            Ok((reversed, None))
        };
        let Ok((reversed, reference)) = head() else {
            return self.stop(format!("malformed {name}"));
        };
        if let Some(n) = reference {
            // the same definition as an earlier one, which may lie in another record
            match self.stream.definitions.get(n) {
                Some(&at) if at < f.at => {
                    f = Fields {
                        data: self.stream.data,
                        at,
                        end: self.stream.data.len(),
                    }
                }
                _ => return self.stop(format!("malformed {name} (reference)")),
            }
        }
        match f.name() {
            Ok(kind) => Ok((reversed, f, kind)),
            Err(()) => self.stop(format!("malformed {name}")),
        }
    }

    /// A `spline-surface`: the net stored in its definition.
    fn spline_surface(&mut self, number: usize) -> Result<Surface, Stop> {
        const NAME: &str = "spline-surface";
        let (reversed, mut f, kind) = self.definition(number, NAME)?;
        if kind.ends_with(b"_cur") {
            return self.stop("malformed spline-surface (reference)");
        }
        let mut forward = !reversed;
        if kind == b"helix_spl_line" || kind == b"helix_spl_circ" {
            // no net: a line or a circle carried along a helix, written as a net near it
            let circle = kind == b"helix_spl_circ";
            let kind = String::from_utf8_lossy(kind).into_owned();
            let mut body = || -> Field<_> {
                f.int()?;
                let u = (f.bound()?, f.bound()?);
                let v = (f.bound()?, f.bound()?);
                let angle = if circle { f.float()? } else { 0.0 };
                let stored = f.helix()?;
                let profile = if circle {
                    helix::Profile::Circle {
                        radius: f.float()? * MM,
                        angle,
                    }
                } else {
                    let line = f.triple()?;
                    // the line lies in the plane through the axis in every record seen
                    let radius = dot(stored.major, stored.major).sqrt();
                    if (line[1] * radius).abs() > 1e-9 {
                        return Ok(Err("line out of the plane through the axis"));
                    }
                    helix::Profile::Line {
                        x: line[0],
                        z: line[2] * MM,
                    }
                };
                f.close()?;
                Ok(stored
                    .helix(MM)
                    .and_then(|h| helix::surface(&h, profile, u, v)))
            };
            return match body() {
                Ok(Ok(net)) => Ok(Surface::Spline(SplineSurface { forward, ..net })),
                Ok(Err(why)) => self.stop(format!("spline-surface ({kind}: {why})")),
                Err(()) => self.stop("malformed spline-surface"),
            };
        }
        if kind == b"off_spl_sur" {
            // the net runs as the surface this one is an offset of, without that one's sense
            let at = f.at;
            if let (Ok(_), Ok(b"spline"), Ok(true)) = (f.int(), f.name(), f.flag()) {
                forward = !forward;
            }
            f.at = at;
        }
        match f.find_net() {
            Ok(Some(net)) => Ok(Surface::Spline(SplineSurface { forward, ..net })),
            // a kind without a net and without a rule of its own, e.g. VBL_SURF
            Ok(None) => {
                let kind = String::from_utf8_lossy(kind).into_owned();
                self.stop(format!("spline-surface ({kind})"))
            }
            Err(()) => self.stop("malformed spline-surface"),
        }
    }

    fn name(&self, number: usize) -> String {
        self.stream
            .records
            .get(number)
            .map_or_else(|| "malformed reference".to_string(), |r| r.name.to_string())
    }

    /// The edge as (index, vertex); the index is `None` for an edge that is only a point.
    /// `wedge` names the piece of material the edge is wanted for where the body touches
    /// itself along it ([`Reader::wedge`]): each piece gets an edge of its own on the same
    /// curve and vertices.
    fn edge(
        &mut self,
        number: usize,
        wedge: Option<usize>,
    ) -> Result<(Option<usize>, usize), Stop> {
        if let Some(&i) = self.edges.get(&(number, wedge)) {
            return Ok((Some(i), self.out.edges[i].start));
        }
        let (start, from, end, to, curve, reversed, gap) =
            self.decode_either(number, "edge", "tedge-edge", |f, tolerant| {
                let start = f.reference()?.ok_or(())?;
                let from = f.float()?;
                let end = f.reference()?.ok_or(())?;
                let to = f.float()?;
                f.reference()?;
                let curve = f.reference()?;
                let reversed = f.flag()?;
                f.text()?;
                let mut gap = 0.0;
                if tolerant {
                    gap = f.float()?;
                    f.int()?;
                    if f.at < f.end {
                        f.int()?;
                    }
                }
                Ok((start, from, end, to, curve, reversed, gap * MM))
            })?;
        if gap < 0.0 {
            return self.stop("malformed tedge-edge");
        }
        let (a, b) = (self.vertex(start)?, self.vertex(end)?);
        let Some(curve) = curve else {
            if start != end {
                return self.stop("malformed edge (no curve between two vertices)");
            }
            return Ok((None, a));
        };
        let curve = self.curve(curve)?;
        if let Curve::Spline {
            knots,
            closed,
            tolerance,
            ..
        } = &self.out.curves[curve]
        {
            // both vertices must lie on the spline at the edge's parameters
            let (first, last) = (knots[0], knots[knots.len() - 1]);
            let mut off: f64 = 0.0;
            for (t, vertex) in [(from, a), (to, b)] {
                let mut t = if reversed { -t } else { t };
                if *closed {
                    t = first + (t - first).rem_euclid(last - first);
                }
                let outside = t < first - 1e-9 || t > last + 1e-9;
                let p = self.out.curves[curve].spline_point(t);
                off = off.max(match p {
                    Some(p) if !outside => {
                        let d = sub(p, self.out.points[vertex]);
                        dot(d, d).sqrt()
                    }
                    _ => f64::INFINITY,
                });
            }
            let gaps = gap + self.point_gaps[a].max(self.point_gaps[b]);
            if off > SPLINE_END + 3.0 * tolerance + gaps {
                return self.stop("intcurve-curve (vertex off the curve)");
            }
        }
        self.out.edges.push(Edge {
            start: a,
            end: b,
            curve,
            forward: !reversed,
        });
        self.spans
            .push(if reversed { (-from, -to) } else { (from, to) });
        self.out.gap = self.out.gap.max(gap);
        self.edge_gaps.push(gap);
        let i = self.out.edges.len() - 1;
        let along = self.edge_points(i).0;
        let start = self.out.points[a];
        let at = |k: usize| along.get(k).copied().unwrap_or(start);
        self.out.inner.push([at(1), at(3), at(5)]);
        // its length, along the points
        let mut length = 0.0;
        let mut last = start;
        for p in along.iter().copied().chain([self.out.points[b]]) {
            let d = sub(p, last);
            length += dot(d, d).sqrt();
            last = p;
        }
        let length = f64::max(length, f64::MIN_POSITIVE);
        if self.out.shortest_edge == 0.0 || length < self.out.shortest_edge {
            self.out.shortest_edge = length;
        }
        self.edges.insert((number, wedge), i);
        Ok((Some(i), a))
    }

    /// Points along edge `e` between its ends, and how far its curve may be off (mm).
    fn edge_points(&self, e: usize) -> (Vec<V3>, f64) {
        self.edge_points_in(e, EDGE_SAMPLES)
    }

    /// As [`Reader::edge_points`], with the edge cut into `pieces` pieces.
    fn edge_points_in(&self, e: usize, pieces: usize) -> (Vec<V3>, f64) {
        let edge = &self.out.edges[e];
        let (from, to) = self.spans[e];
        let steps = (1..pieces).map(|i| i as f64 / pieces as f64);
        match &self.out.curves[edge.curve] {
            Curve::Line { .. } => {
                let (a, b) = (self.out.points[edge.start], self.out.points[edge.end]);
                (
                    steps
                        .map(|s| crate::geom::add(a, mul(sub(b, a), s)))
                        .collect(),
                    0.0,
                )
            }
            Curve::Ellipse {
                centre,
                normal,
                major,
                radius,
                ratio,
            } => {
                let minor = crate::geom::cross(*normal, *major);
                let point = |s: f64| {
                    let t = from + (to - from) * s;
                    let x = mul(*major, radius * t.cos());
                    let y = mul(minor, radius * ratio * t.sin());
                    crate::geom::add(*centre, crate::geom::add(x, y))
                };
                (steps.map(point).collect(), 0.0)
            }
            curve @ Curve::Spline {
                knots,
                closed,
                tolerance,
                ..
            } => {
                let (first, last) = (knots[0], knots[knots.len() - 1]);
                let point = |s: f64| {
                    let mut t = from + (to - from) * s;
                    if *closed {
                        t = first + (t - first).rem_euclid(last - first);
                    }
                    curve.spline_point(t)
                };
                (steps.filter_map(point).collect(), *tolerance)
            }
        }
    }

    /// [`Solid::band`] of the faces read, looked for only up to the uncertainty the STEP
    /// writer may give for the edges' distance from their faces (`step::uncertainty`, at most
    /// [`BAND_REACH`]): with edges on their faces nothing is measured.
    fn bands(&mut self) {
        let reach = (crate::step::GAP_PER_DISTANCE * self.out.edge_off * 1.1).min(BAND_REACH);
        if !(reach > crate::step::UNCERTAINTY) {
            return;
        }
        // per edge, when first needed: its points and the box around them, widened by how far
        // the straight pieces between them may be off the curve and by the reach
        let mut along: HashMap<usize, (Vec<V3>, [V3; 2])> = HashMap::new();
        let mut best = f64::INFINITY;
        for f in 0..self.out.faces.len() {
            let mut edges: Vec<usize> = Vec::new();
            for l in &self.out.faces[f].loops {
                if let Loop::Edges(uses) = l {
                    for &(e, _) in uses {
                        if !edges.contains(&e) {
                            edges.push(e);
                        }
                    }
                }
            }
            if edges.len() < 2 {
                continue;
            }
            for &e in &edges {
                along.entry(e).or_insert_with(|| {
                    let edge = &self.out.edges[e];
                    let mut points = vec![self.out.points[edge.start]];
                    points.extend(self.edge_points_in(e, BAND_SAMPLES).0);
                    points.push(self.out.points[edge.end]);
                    let sag = band_sag(&points, &self.out.curves[edge.curve]);
                    let (mut lo, mut hi) = (points[0], points[0]);
                    for p in &points {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                    let wide = sag + reach;
                    (
                        points,
                        [
                            [lo[0] - wide, lo[1] - wide, lo[2] - wide],
                            [hi[0] + wide, hi[1] + wide, hi[2] + wide],
                        ],
                    )
                });
            }
            for &i in &edges {
                for &j in &edges {
                    let (a, b) = (&self.out.edges[i], &self.out.edges[j]);
                    if i == j
                        || [a.start, a.end]
                            .iter()
                            .any(|v| *v == b.start || *v == b.end)
                    {
                        continue;
                    }
                    let ((pa, ba), (pb, bb)) = (&along[&i], &along[&j]);
                    if (0..3).any(|k| ba[1][k] < bb[0][k] || bb[1][k] < ba[0][k]) {
                        continue;
                    }
                    best = best.min(band_between(pa, pb, &self.out.curves[b.curve], reach));
                }
            }
        }
        if best <= reach && (self.out.band == 0.0 || best < self.out.band) {
            self.out.band = best;
        }
    }

    /// Points of edge `e` inside the knot spans of its spline curve (a quarter, half and three
    /// quarters of each span's part within the edge; of at most [`SPANS_MOST`] spans, spread
    /// evenly): a spline through points of the true curve is furthest from it between its
    /// knots, where [`Reader::edge_points`] may never look. Empty for other curves.
    fn edge_span_points(&self, e: usize) -> Vec<V3> {
        let edge = &self.out.edges[e];
        let (from, to) = self.spans[e];
        let curve = &self.out.curves[edge.curve];
        let Curve::Spline { knots, closed, .. } = curve else {
            return Vec::new();
        };
        let (first, last) = (knots[0], knots[knots.len() - 1]);
        let (lo, hi) = (from.min(to), from.max(to));
        let period = last - first;
        if !(period > 0.0 && hi > lo && (hi - lo).is_finite()) {
            return Vec::new();
        }
        // the knots inside the edge, on a closed curve those of the next turns too
        let turn = |t: f64| {
            if *closed {
                ((t - first) / period).floor()
            } else {
                0.0
            }
        };
        let mut breaks = vec![lo, hi];
        let mut k = turn(lo);
        while k <= turn(hi) && breaks.len() < 4 * knots.len() + 2 {
            breaks.extend(
                knots
                    .iter()
                    .map(|t| t + k * period)
                    .filter(|t| *t > lo && *t < hi),
            );
            k += 1.0;
        }
        breaks.sort_by(f64::total_cmp);
        let spans: Vec<(f64, f64)> = breaks
            .windows(2)
            .map(|w| (w[0], w[1]))
            .filter(|(a, b)| b > a)
            .collect();
        let stride = spans.len().div_ceil(SPANS_MOST).max(1);
        let mut out = Vec::new();
        for (a, b) in spans.into_iter().step_by(stride) {
            for s in [0.25, 0.5, 0.75] {
                let mut t = a + (b - a) * s;
                if *closed {
                    t = first + (t - first).rem_euclid(period);
                }
                out.extend(curve.spline_point(t));
            }
        }
        out
    }

    fn coedge(&mut self, number: usize) -> Result<Coedge, Stop> {
        // the number before the pcurve, and what follows a tolerant coedge's curve, came
        // with a later release
        let numbered = layouts::solid_coedge_numbered(self.stream.version);
        self.decode_either(number, "coedge", "tcoedge-coedge", |f, tolerant| {
            let next = f.reference()?.ok_or(())?;
            f.reference()?;
            let partner = f.reference()?;
            let edge = f.reference()?.ok_or(())?;
            let reversed = f.flag()?;
            let owner = f.reference()?;
            if numbered {
                f.int()?;
            }
            f.reference()?;
            if tolerant {
                // its own range and curve: not needed, the edge has the curve
                f.float()?;
                f.float()?;
                f.reference()?;
                if numbered {
                    f.int()?;
                    f.at = f.end;
                }
            }
            Ok(Coedge {
                owner,
                next,
                partner,
                edge,
                reversed,
            })
        })
    }

    fn surface(&mut self, number: usize) -> Result<usize, Stop> {
        if let Some(&i) = self.surfaces.get(&number) {
            return Ok(i);
        }
        let name = self.name(number);
        let surface = match name.as_str() {
            "plane-surface" => {
                let (origin, normal, u) = self.decode(number, &name, |f| {
                    let v = (f.triple()?, f.triple()?, f.triple()?);
                    f.flag()?;
                    for _ in 0..4 {
                        f.range_end()?;
                    }
                    Ok(v)
                })?;
                let Some(normal) = unit(normal) else {
                    return self.stop("malformed plane-surface");
                };
                Surface::Plane {
                    origin: mul(origin, MM),
                    normal,
                    u,
                }
            }
            "cone-surface" => {
                let (centre, axis, major, ratio, sine, cosine) =
                    self.decode(number, &name, |f| {
                        let v = (f.triple()?, f.triple()?, f.triple()?, f.float()?);
                        f.range_end()?;
                        f.range_end()?;
                        let (sine, cosine) = (f.float()?, f.float()?);
                        f.float()?;
                        f.flag()?;
                        for _ in 0..4 {
                            f.range_end()?;
                        }
                        Ok((v.0, v.1, v.2, v.3, sine, cosine))
                    })?;
                let (Some(axis), Some(direction)) = (unit(axis), unit(major)) else {
                    return self.stop("malformed cone-surface");
                };
                if cosine == 0.0 || dot(axis, direction).abs() > 1e-6 {
                    return self.stop("malformed cone-surface");
                }
                let round = (ratio - 1.0).abs() <= 1e-12;
                if ratio <= 0.0 {
                    return self.stop("malformed cone-surface");
                }
                Surface::Cone {
                    centre: mul(centre, MM),
                    axis,
                    major: direction,
                    radius: dot(major, major).sqrt() * MM,
                    ratio: if round { 1.0 } else { ratio },
                    sine: if sine.abs() < 1e-14 { 0.0 } else { sine },
                    cosine,
                }
            }
            "sphere-surface" => {
                let (centre, radius, u, pole) = self.decode(number, &name, |f| {
                    let v = (f.triple()?, f.float()?, f.triple()?, f.triple()?);
                    f.flag()?;
                    for _ in 0..4 {
                        f.range_end()?;
                    }
                    Ok(v)
                })?;
                let (Some(pole), Some(u)) = (unit(pole), unit(u)) else {
                    return self.stop("malformed sphere-surface");
                };
                if radius == 0.0 || dot(pole, u).abs() > 1e-6 {
                    return self.stop("malformed sphere-surface");
                }
                Surface::Sphere {
                    centre: mul(centre, MM),
                    pole,
                    u,
                    radius: radius.abs() * MM,
                    outward: radius > 0.0,
                }
            }
            "torus-surface" => {
                let (centre, axis, major, minor, u) = self.decode(number, &name, |f| {
                    let v = (
                        f.triple()?,
                        f.triple()?,
                        f.float()?,
                        f.float()?,
                        f.triple()?,
                    );
                    f.flag()?;
                    for _ in 0..4 {
                        f.range_end()?;
                    }
                    Ok(v)
                })?;
                let (Some(axis), Some(u)) = (unit(axis), unit(u)) else {
                    return self.stop("malformed torus-surface");
                };
                // an inner part exists only where the tube reaches across the axis
                if major == 0.0
                    || minor == 0.0
                    || dot(axis, u).abs() > 1e-6
                    || (major < 0.0 && minor.abs() <= -major)
                {
                    return self.stop("malformed torus-surface");
                }
                Surface::Torus {
                    centre: mul(centre, MM),
                    axis,
                    u,
                    major: major * MM,
                    minor: minor.abs() * MM,
                    outward: minor > 0.0,
                }
            }
            "spline-surface" => self.spline_surface(number)?,
            _ => return self.stop(name),
        };
        self.out.surfaces.push(surface);
        let i = self.out.surfaces.len() - 1;
        self.surfaces.insert(number, i);
        Ok(i)
    }

    /// Whether the edge record `number` reads as one with a curve.
    fn has_curve(&self, number: usize) -> bool {
        let Some(record) = self.stream.records.get(number) else {
            return false;
        };
        let mut f = Fields {
            data: self.stream.data,
            at: record.fields.start,
            end: record.fields.end,
        };
        let mut curve = || -> Field<Option<usize>> {
            f.common()?;
            f.reference()?;
            f.float()?;
            f.reference()?;
            f.float()?;
            f.reference()?;
            f.reference()
        };
        matches!(curve(), Ok(Some(_)))
    }

    /// For coedge `at` (read as `c`) on an edge where the body touches itself, so that four
    /// faces meet there: which of the two edges written for it this use belongs to, named
    /// by a coedge number (docs/inventor/FORMAT.md "Edges where the body touches itself"). The
    /// partners form a ring of four that goes round the edge with alternating senses; the
    /// material lies between a reversed coedge and its partner, a gap between a forward
    /// one and its partner. The two faces of a piece of material share an edge, unless one
    /// loop holds both sides of a gap: then the faces on either side of each gap do, so
    /// that the loop runs there and back along one edge and not along two that enclose
    /// nothing. `None` for any other ring.
    fn wedge(&mut self, at: usize, c: &Coedge) -> Result<Option<usize>, Stop> {
        let mut ring = vec![(at, c.reversed, c.owner)];
        let mut next = c.partner;
        loop {
            let Some(n) = next else { return Ok(None) };
            if n == at {
                break;
            }
            if ring.len() == 4 {
                return Ok(None);
            }
            let k = self.coedge(n)?;
            if k.edge != c.edge {
                return Ok(None);
            }
            ring.push((n, k.reversed, k.owner));
            next = k.partner;
        }
        if ring.len() != 4 || (0..4).any(|i| ring[i].1 == ring[(i + 1) % 4].1) {
            return Ok(None);
        }
        // from a reversed coedge on: material, gap, material, gap; `at` is then at `place`
        let place = if c.reversed { 0 } else { 1 };
        ring.rotate_right(place);
        let across_gap = ring[1].2 == ring[2].2 || ring[3].2 == ring[0].2;
        // a piece of material is named by its reversed coedge, a gap by its forward one
        let pair = match (across_gap, place) {
            (false, _) => 0,
            (true, 1) => 1,
            (true, _) => 3,
        };
        Ok(Some(ring[pair].0))
    }

    /// One loop; `sheet` is set when a coedge on a curve has no partner (a free edge).
    fn face_loop(&mut self, first: usize, sheet: &mut bool) -> Result<Loop, Stop> {
        let mut edges = Vec::new();
        let mut point = None;
        let mut broken = false;
        let mut at = first;
        let limit = self.stream.records.len();
        for _ in 0..=limit {
            let c = self.coedge(at)?;
            // an edge with a curve separates two faces of a solid
            let mut wedge = None;
            if let (Some(p), true) = (c.partner, self.has_curve(c.edge)) {
                let back = self.coedge(p)?;
                if back.partner != Some(at) {
                    wedge = self.wedge(at, &c)?;
                    if wedge.is_none() {
                        self.reasons
                            .insert("edge shared by more than two faces".into());
                        broken = true;
                    }
                } else if back.reversed == c.reversed {
                    self.reasons
                        .insert("malformed coedge (partners run the same way)".into());
                    broken = true;
                }
            }
            match self.edge(c.edge, wedge)? {
                (Some(i), _) => {
                    edges.push((i, !c.reversed));
                    if c.partner.is_none() {
                        *sheet = true;
                    }
                }
                (None, vertex) => point = Some(vertex),
            }
            at = c.next;
            if at == first {
                if broken {
                    return Err(Stop);
                }
                return Ok(match (edges.is_empty(), point) {
                    (true, Some(vertex)) => Loop::Vertex(vertex),
                    _ => Loop::Edges(edges),
                });
            }
        }
        self.stop("malformed loop (does not close)")
    }

    fn face(&mut self, number: usize, sheet: &mut bool) -> Result<(Face, Option<usize>), Stop> {
        let (next, first_loop, subshell, surface, reversed, two_sided) =
            self.decode(number, "face", |f| {
                let next = f.reference()?;
                let first_loop = f.reference()?;
                f.reference()?;
                let subshell = f.reference()?;
                let surface = f.reference()?;
                let reversed = f.flag()?;
                let two_sided = f.flag()?;
                if two_sided {
                    f.flag()?;
                }
                Ok((next, first_loop, subshell, surface, reversed, two_sided))
            })?;
        if two_sided {
            *sheet = true;
        }
        // keep going after a reason so that the part's other reasons are found too
        let mut failed = false;
        if subshell.is_some() {
            self.reasons.insert("subshell".into());
            failed = true;
        }
        let surface = match surface {
            Some(s) => self.surface(s).ok(),
            None => {
                self.reasons.insert("face without surface".into());
                None
            }
        };
        let mut loops = Vec::new();
        let mut at = first_loop;
        let limit = self.stream.records.len();
        while let Some(l) = at {
            if loops.len() > limit {
                return self.stop("malformed face (loops do not end)");
            }
            let (next_loop, coedge) = self.decode(l, "loop", |f| {
                let v = (f.reference()?, f.reference()?.ok_or(())?);
                f.reference()?;
                Ok(v)
            })?;
            match self.face_loop(coedge, sheet) {
                Ok(l) => loops.push(l),
                Err(Stop) => failed = true,
            }
            at = next_loop;
            if at.is_none() {
                break;
            }
            // a count of loops beyond the number of records means a cycle
            if loops.len() + 1 > limit {
                return self.stop("malformed face (loops do not end)");
            }
        }
        // how far the edges of a face on a surface given by numbers lie off it
        if let Some(index) = surface {
            let surface = &self.out.surfaces[index];
            let mut off: f64 = 0.0;
            // an elliptical cone is written as a net on one side of its apex (docs/inventor/MAPPING.md):
            // the smallest scale of its cross-section the face reaches
            let apex = match *surface {
                Surface::Cone {
                    centre,
                    axis,
                    ratio,
                    sine,
                    ..
                } if ratio != 1.0 && sine != 0.0 => Some((centre, axis)),
                _ => None,
            };
            let mut least = f64::INFINITY;
            if !matches!(surface, Surface::Spline(_)) {
                for l in &loops {
                    let Loop::Edges(uses) = l else {
                        if let (Loop::Vertex(v), Some((centre, axis))) = (l, apex) {
                            let h = dot(sub(self.out.points[*v], centre), axis);
                            least = least.min(surface.scale(h));
                        }
                        continue;
                    };
                    for &(e, _) in uses {
                        let edge = &self.out.edges[e];
                        let ends = [self.out.points[edge.start], self.out.points[edge.end]];
                        for p in ends
                            .into_iter()
                            .chain(self.edge_points_in(e, OFF_SAMPLES).0)
                            .chain(self.edge_span_points(e))
                        {
                            off = off.max(surface.distance(p).unwrap_or(0.0));
                            if let Some((centre, axis)) = apex {
                                least = least.min(surface.scale(dot(sub(p, centre), axis)));
                            }
                        }
                    }
                }
            }
            if apex.is_some() && !(least >= BEYOND_APEX) {
                self.reasons
                    .insert("cone-surface (elliptical cone: a face beyond its apex)".into());
                failed = true;
            } else if off.is_finite() {
                self.out.edge_off = self.out.edge_off.max(off);
            }
        }
        // the vertices and edges of a face on a spline surface must lie on its net
        if let Some(index) = surface {
            if let Surface::Spline(net) = &self.out.surfaces[index] {
                let mut vertices = Vec::new();
                let mut along = Vec::new();
                for l in &loops {
                    match l {
                        Loop::Vertex(v) => {
                            vertices.push((self.out.points[*v], self.point_gaps[*v]))
                        }
                        Loop::Edges(uses) => {
                            for &(e, _) in uses {
                                let start = self.out.edges[e].start;
                                let gap = self.point_gaps[start];
                                vertices.push((self.out.points[start], gap));
                                let (points, curve) = self.edge_points(e);
                                let end = self.out.edges[e].end;
                                let gaps = self.edge_gaps[e] + gap.max(self.point_gaps[end]);
                                along.push((points, curve, gaps));
                            }
                        }
                    }
                }
                let grid = self.grids.entry(index).or_insert_with(|| net.grid());
                // the largest distance met, for `Solid::edge_off`
                let furthest = std::cell::Cell::new(0.0_f64);
                let off = |p: V3| {
                    let d = grid.as_ref().map_or(f64::INFINITY, |g| net.nearest(g, p).0);
                    furthest.set(furthest.get().max(d));
                    d
                };
                let limit = |curve: f64| SPLINE_END + 3.0 * (net.tolerance + curve);
                if !vertices.iter().all(|(p, gap)| off(*p) <= limit(0.0) + gap) {
                    self.reasons
                        .insert("spline-surface (vertex off the surface)".into());
                    failed = true;
                } else if !along.iter().all(|(points, curve, gaps)| {
                    points
                        .iter()
                        .all(|p| off(*p) <= SPLINE_EDGE + limit(*curve) + gaps)
                }) {
                    self.reasons
                        .insert("spline-surface (edge off the surface)".into());
                    failed = true;
                }
                if !failed && furthest.get().is_finite() {
                    self.out.edge_off = self.out.edge_off.max(furthest.get());
                }
            }
        }
        // a whole ring or ball is written as a face without bounds; SolidCraft refuses that
        // on any other surface (docs/inventor/MAPPING.md, `face without edge loop`)
        let edged = loops.iter().any(|l| matches!(l, Loop::Edges(_)));
        let whole = surface.is_some_and(|s| match self.out.surfaces[s] {
            Surface::Sphere { .. } => true,
            Surface::Torus { major, minor, .. } => major >= minor,
            _ => false,
        });
        if !edged && !whole && !failed && !*sheet && surface.is_some() {
            self.reasons.insert("face without edge loop".into());
            failed = true;
        }
        let tags = self.tags(number);
        match (surface, failed) {
            (Some(surface), false) => Ok((
                Face {
                    surface,
                    forward: !reversed,
                    loops,
                    blends: tags
                        .iter()
                        .filter_map(|t| match t {
                            Tag::Blend(feature, key) => Some((*feature, *key)),
                            _ => None,
                        })
                        .collect(),
                    matched: tags
                        .iter()
                        .filter_map(|t| match t {
                            Tag::Matched(id, key) => Some((*id, *key)),
                            _ => None,
                        })
                        .collect(),
                    made: tags
                        .into_iter()
                        .filter_map(|t| match t {
                            Tag::Made(name) => Some(name),
                            _ => None,
                        })
                        .collect(),
                },
                next,
            )),
            _ => Err(Stop),
        }
    }

    /// The names hung on record `number` (FORMAT.md "Names on faces"): for each attribute
    /// that names the face as the round or cut of one edge by one feature, (feature index,
    /// edge key); for each that names it by a sketch entity, that name. Attributes are not
    /// needed for the shape, so one that reads differently is passed over.
    fn tags(&self, number: usize) -> Vec<Tag> {
        let fields = |n: usize| {
            self.stream.records.get(n).map(|r| Fields {
                data: self.stream.data,
                at: r.fields.start,
                end: r.fields.end,
            })
        };
        let mut out = Vec::new();
        let mut at = fields(number).and_then(|mut f| f.reference().ok().flatten());
        let mut seen = 0;
        while let Some(a) = at {
            seen += 1;
            let (Some(record), Some(mut f)) = (self.stream.records.get(a), fields(a)) else {
                break;
            };
            if seen > self.stream.records.len() || !record.name.ends_with("attrib") {
                break;
            }
            let mut read = || -> Field<(Option<usize>, Option<Tag>)> {
                f.reference()?;
                f.int()?;
                let next = f.reference()?;
                f.reference()?;
                let owner = f.reference()?;
                let none = Ok((next, None));
                // the kind of name: in the record's name, or as a text in a general record
                let mut generated = false;
                let mut matched = false;
                let edge_tag = if record.name == CUSTOM_ATTRIBUTE {
                    let Ok(Value::Text(kind)) = f.next() else {
                        return none;
                    };
                    generated = kind == CUSTOM_GENERATED_TAG || kind == CUSTOM_SWEEP_GENERATED_TAG;
                    matched = kind == CUSTOM_MATCHED_TAG;
                    if (kind != CUSTOM_BLEND_TAG && !generated && !matched) || f.int().is_err() {
                        return none;
                    }
                    false
                } else if record.name.starts_with(MATCHED_TAG) {
                    matched = true;
                    false
                } else if record.name.starts_with(EDGE_BLEND_TAG) {
                    true
                } else if record.name.starts_with(BLEND_TAG) {
                    false
                } else if record.name.starts_with(GENERATED_TAG)
                    || record.name.starts_with(SWEEP_GENERATED_TAG)
                {
                    generated = true;
                    false
                } else {
                    return none;
                };
                if owner != Some(number) {
                    return none;
                }
                if matched {
                    // one maker, the face id; then the key of the face's name
                    let read_matched = |f: &mut Fields<'a>| -> Field<Option<Tag>> {
                        f.int()?;
                        let (makers, id, instance, key) = (f.int()?, f.int()?, f.int()?, f.int()?);
                        Ok((makers == 1 && instance == -1 && id >= 0 && key >= 0)
                            .then_some(Tag::Matched(id as u32, key as u32)))
                    };
                    return Ok((next, read_matched(&mut f).unwrap_or(None)));
                }
                if generated {
                    let read_made = |f: &mut Fields<'a>| -> Field<Option<Tag>> {
                        f.int()?;
                        let n = f.int()?;
                        if !(1..=16).contains(&n) {
                            return Ok(None);
                        }
                        let mut makers = Vec::new();
                        for _ in 0..n {
                            let (feature, instance) = (f.int()?, f.int()?);
                            if feature < 0 {
                                return Ok(None);
                            }
                            makers.push((feature as u32, instance));
                        }
                        let (entity, zero, kind) = (f.int()?, f.int()?, f.int()?);
                        if entity < 0 || zero != 0 || kind < 0 {
                            return Ok(None);
                        }
                        Ok(Some(Tag::Made(FaceName {
                            makers,
                            entity: entity as u32,
                            kind: kind as u32,
                        })))
                    };
                    return Ok((next, read_made(&mut f).unwrap_or(None)));
                }
                let read_name = |f: &mut Fields<'a>| -> Field<Option<(u32, u32)>> {
                    f.int()?;
                    let (makers, feature, instance) = (f.int()?, f.int()?, f.int()?);
                    if makers != 1 || instance != -1 {
                        return Ok(None);
                    }
                    let key = if edge_tag {
                        let key = f.int()?;
                        f.done()?;
                        key
                    } else {
                        // one edge blended along its length
                        if (f.int()?, f.int()?) != (1, 1) {
                            return Ok(None);
                        }
                        f.int()?
                    };
                    Ok((feature >= 0 && key >= 0).then_some((feature as u32, key as u32)))
                };
                let blend = read_name(&mut f).unwrap_or(None);
                Ok((next, blend.map(|(feature, key)| Tag::Blend(feature, key))))
            };
            match read() {
                Ok((next, blend)) => {
                    out.extend(blend);
                    at = next;
                }
                Err(()) => break,
            }
        }
        out
    }

    fn identity(&mut self, number: usize) -> Result<(), Stop> {
        let Some(record) = self.stream.records.get(number) else {
            return self.stop("malformed transform");
        };
        if record.name != "transform" {
            let other = record.name.clone();
            return self.stop(other);
        }
        let mut f = Fields {
            data: self.stream.data,
            at: record.fields.start,
            end: record.fields.end,
        };
        let mut read = || -> Field<bool> {
            // the transform has no third common field
            f.reference()?;
            f.int()?;
            let mut same = true;
            for row in 0..3 {
                let v = f.triple()?;
                same &= (0..3).all(|i| v[i] == if i == row { 1.0 } else { 0.0 });
            }
            same &= f.triple()? == [0.0; 3];
            same &= f.float()? == 1.0;
            for _ in 0..3 {
                same &= !f.flag()?;
            }
            f.done()?;
            Ok(same)
        };
        match read() {
            Ok(true) => Ok(()),
            Ok(false) => self.stop("transform (not identity)"),
            Err(()) => self.stop("malformed transform"),
        }
    }

    /// One solid body of the part: its solids are added to the model, or its reasons.
    fn body(&mut self, number: usize) {
        let before = self.reasons.len();
        let mut sheet = false;
        let mut solids = Vec::new();
        let result = self.body_solids(number, &mut sheet, &mut solids);
        if sheet {
            self.reasons.insert("solid body is not closed".into());
        } else if result.is_ok() && self.reasons.len() == before {
            for shells in solids {
                let mut ranges = Vec::new();
                for faces in shells {
                    let from = self.out.faces.len();
                    self.out.faces.extend(faces);
                    ranges.push((from..self.out.faces.len()).collect());
                }
                let mut ranges = ranges.into_iter();
                self.out.solids.push(ranges.next().unwrap_or_default());
                self.out.voids.push(ranges.collect());
            }
        }
    }

    /// The faces of one shell and the next shell of its lump.
    fn shell(
        &mut self,
        number: usize,
        sheet: &mut bool,
    ) -> Result<(Option<usize>, Vec<Face>), Stop> {
        let limit = self.stream.records.len();
        let (next_shell, subshell, first_face, wire) = self.decode(number, "shell", |f| {
            let v = (
                f.reference()?,
                f.reference()?,
                f.reference()?,
                f.reference()?,
            );
            f.reference()?;
            Ok(v)
        })?;
        if subshell.is_some() {
            self.reasons.insert("subshell".into());
        }
        if wire.is_some() {
            self.reasons.insert("wire".into());
        }
        let mut faces = Vec::new();
        let mut face = first_face;
        let mut seen = 0;
        while let Some(f) = face {
            seen += 1;
            if seen > limit {
                return self.stop("malformed shell (faces do not end)");
            }
            // a face that cannot be carried over still names the next one
            match self.face(f, sheet) {
                Ok((decoded, next_face)) => {
                    faces.push(decoded);
                    face = next_face;
                }
                Err(Stop) => {
                    face = self
                        .fields(f, "face")
                        .ok()
                        .and_then(|mut fields| fields.reference().ok().flatten());
                }
            }
        }
        if seen == 0 {
            self.reasons.insert("shell without face".into());
        }
        Ok((next_shell, faces))
    }

    /// `[min, max]` of the vertices of `faces`; `None` without vertices.
    fn vertex_box(&self, faces: &[Face]) -> Option<[V3; 2]> {
        let mut b: Option<[V3; 2]> = None;
        let mut take = |p: V3| {
            let b = b.get_or_insert([p, p]);
            for i in 0..3 {
                b[0][i] = b[0][i].min(p[i]);
                b[1][i] = b[1][i].max(p[i]);
            }
        };
        for face in faces {
            for l in &face.loops {
                match l {
                    Loop::Vertex(v) => take(self.out.points[*v]),
                    Loop::Edges(edges) => {
                        for &(e, _) in edges {
                            take(self.out.points[self.out.edges[e].start]);
                            take(self.out.points[self.out.edges[e].end]);
                        }
                    }
                }
            }
        }
        b
    }

    fn body_solids(
        &mut self,
        number: usize,
        sheet: &mut bool,
        solids: &mut Vec<Vec<Vec<Face>>>,
    ) -> Result<(), Stop> {
        let (first_lump, wire, transform) = self.decode(number, "body", |f| {
            Ok((f.reference()?, f.reference()?, f.reference()?))
        })?;
        if wire.is_some() {
            self.reasons.insert("wire".into());
        }
        if let Some(t) = transform {
            let _ = self.identity(t);
        }
        if first_lump.is_none() {
            return self.stop("body without lump");
        }
        let limit = self.stream.records.len();
        let mut lump = first_lump;
        let mut count = 0;
        while let Some(l) = lump {
            count += 1;
            if count > limit {
                return self.stop("malformed body (lumps do not end)");
            }
            let (next, first_shell) = self.decode(l, "lump", |f| {
                let v = (f.reference()?, f.reference()?.ok_or(())?);
                f.reference()?;
                Ok(v)
            })?;
            let mut shells = Vec::new();
            let mut shell = Some(first_shell);
            while let Some(sh) = shell {
                if shells.len() > limit {
                    return self.stop("malformed lump (shells do not end)");
                }
                let (next_shell, faces) = self.shell(sh, sheet)?;
                shells.push(faces);
                shell = next_shell;
            }
            // the outer shell first; the others are voids inside it
            if shells.len() > 1 {
                let boxes: Vec<_> = shells.iter().map(|f| self.vertex_box(f)).collect();
                let outer = (0..shells.len()).find(|&i| {
                    (0..shells.len()).all(|j| i == j || strictly_inside(boxes[j], boxes[i]))
                });
                match outer {
                    Some(i) => shells.swap(0, i),
                    None => {
                        self.reasons.insert("lump with several shells".into());
                    }
                }
            }
            solids.push(shells);
            lump = next;
        }
        Ok(())
    }
}

/// The same spline run the other way: point(t) of the result = point(−t) of `curve`.
pub(crate) fn reverse(curve: Curve) -> Curve {
    match curve {
        Curve::Spline {
            degree,
            mut knots,
            mut multiplicities,
            mut points,
            mut weights,
            closed,
            tolerance,
        } => {
            knots.reverse();
            for k in &mut knots {
                *k = -*k;
            }
            multiplicities.reverse();
            points.reverse();
            if let Some(w) = &mut weights {
                w.reverse();
            }
            Curve::Spline {
                degree,
                knots,
                multiplicities,
                points,
                weights,
                closed,
                tolerance,
            }
        }
        other => other,
    }
}

/// How far a vertex may lie from the spline of its edge or of its face, beyond three times the
/// spline's own tolerance (mm).
const SPLINE_END: f64 = 1e-3;

/// Whether box `a` lies inside box `b` with room on every side. A missing box is never inside.
fn strictly_inside(a: Option<[V3; 2]>, b: Option<[V3; 2]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (0..3).all(|i| a[0][i] > b[0][i] + 1e-6 && a[1][i] < b[1][i] - 1e-6),
        _ => false,
    }
}

/// The text a stream starts with when its integers and references are 8 bytes wide: the
/// solid blobs of a Fusion design (docs/fusion/FORMAT.md "The solids").
const MAGIC_WIDE: &[u8] = b"ASM BinaryFile8";

/// Whether `stream` starts with [`MAGIC_WIDE`].
pub fn is_wide(stream: &[u8]) -> bool {
    stream.starts_with(MAGIC_WIDE)
}

/// A stream that starts with [`MAGIC_WIDE`] written as the stream this reader takes: the
/// four numbers of its header, its integers, references and enumerations in 4 bytes, all
/// else as it is. Refused when a number does not fit.
pub fn narrowed(wide: &[u8]) -> Result<Vec<u8>, Blocked> {
    let malformed = |what: &str| Blocked::one(format!("malformed stream ({what})"));
    if !wide.starts_with(MAGIC_WIDE) {
        return Err(malformed("no ASM BinaryFile8 text"));
    }
    let eight = |at: usize| -> Result<i64, Blocked> {
        let bytes = wide.get(at..at + 8).ok_or_else(|| malformed("short"))?;
        Ok(i64::from_le_bytes(bytes.try_into().unwrap_or_default()))
    };
    let four = |v: i64| -> Result<[u8; 4], Blocked> {
        i32::try_from(v)
            .map(i32::to_le_bytes)
            .map_err(|_| Blocked::one(format!("a number of the stream is too large ({v})")))
    };
    let mut out = Vec::with_capacity(wide.len());
    out.extend_from_slice(MAGIC);
    let mut p = MAGIC_WIDE.len();
    for _ in 0..4 {
        out.extend_from_slice(&four(eight(p)?)?);
        p += 8;
    }
    while p < wide.len() {
        let tag = wide[p];
        let plain = |n: usize| -> Result<usize, Blocked> {
            (p + 1 + n <= wide.len())
                .then_some(1 + n)
                .ok_or_else(|| malformed("short"))
        };
        let length = |n: usize| -> Result<usize, Blocked> {
            let bytes = wide
                .get(p + 1..p + 1 + n)
                .ok_or_else(|| malformed("short"))?;
            let mut le = [0u8; 8];
            le[..n].copy_from_slice(bytes);
            plain(n + u64::from_le_bytes(le) as usize)
        };
        let n = match tag {
            0x04 | 0x0c | 0x15 => {
                out.push(tag);
                out.extend_from_slice(&four(eight(p + 1)?)?);
                p += 9;
                continue;
            }
            0x06 | 0x17 => plain(8)?,
            0x07 | 0x0d | 0x0e => length(1)?,
            0x08 => length(2)?,
            0x09 | 0x12 => length(4)?,
            0x0a | 0x0b | 0x0f | 0x10 | 0x11 => 1,
            0x13 | 0x14 => plain(24)?,
            0x16 => plain(16)?,
            other => return Err(Blocked::one(format!("unknown tag {other:02X}"))),
        };
        out.extend_from_slice(&wide[p..p + n]);
        p += n;
    }
    Ok(out)
}

/// The record numbers of the `body` records of the current model, in stream order.
pub fn body_records(parsed: &Parsed) -> Vec<usize> {
    let bodies = parsed.records.iter().enumerate();
    bodies
        .filter(|(_, r)| r.name == "body")
        .map(|(i, _)| i)
        .collect()
}

/// As [`read_in`] for the bodies at the record numbers `bodies` ([`body_records`]), for a
/// stream whose bodies carry no identifier (a Fusion blob: every one is -1).
pub fn read_bodies(parsed: &Parsed, node: &[u8], bodies: &[usize]) -> Result<Solid, Blocked> {
    let all = body_records(parsed);
    if bodies.iter().any(|b| !all.contains(b)) {
        return Err(Blocked::one("malformed body"));
    }
    model(parsed.stream(node), bodies, all.len() - bodies.len())
}

/// The records of a stream kept to read its bodies one at a time ([`Parsed::into_bodies`]):
/// [`read_bodies`] copies the list of the records for each call, which for a blob of a
/// Fusion design, hundreds of bodies in one stream, is most of the work.
pub struct Bodies {
    version: u32,
    records: Vec<Record>,
    definitions: Vec<usize>,
    /// [`body_records`], in stream order.
    bodies: Vec<usize>,
}

impl Parsed {
    /// The records of the current model, to read its bodies one at a time.
    pub fn into_bodies(self) -> Bodies {
        Bodies {
            version: self.version,
            bodies: body_records(&self),
            records: self.records,
            definitions: self.definitions,
        }
    }
}

impl Bodies {
    /// As [`read_bodies`] for the one body at the record number `body`; `node` is the
    /// stream the records were made of.
    pub fn read(&mut self, node: &[u8], body: usize) -> Result<Solid, Blocked> {
        if self.bodies.binary_search(&body).is_err() {
            return Err(Blocked::one("malformed body"));
        }
        let mut stream = Stream {
            data: node,
            version: self.version,
            records: std::mem::take(&mut self.records),
            definitions: std::mem::take(&mut self.definitions),
        };
        let read = body_at(&mut stream, body);
        self.records = stream.records;
        self.definitions = stream.definitions;
        match read {
            Ok(mut solid) => {
                solid.other_bodies = self.bodies.len() - 1;
                Ok(solid)
            }
            Err(reasons) => Err(Blocked { reasons }),
        }
    }
}

/// The `body` records of the current model with their identifiers, in stream order
/// ([`body_records`]); `None` where the record has none to read. `node` is the stream
/// `parsed` was made of.
pub fn body_identifiers(parsed: &Parsed, node: &[u8]) -> Vec<(usize, Option<i32>)> {
    let bodies = parsed.records.iter().enumerate();
    bodies
        .filter(|(_, r)| r.name == "body")
        .map(|(i, r)| (i, body_id(node, r)))
        .collect()
}

/// The identifier of a `body` record: the second of its common fields.
fn body_id(data: &[u8], record: &Record) -> Option<i32> {
    if record.name != "body" {
        return None;
    }
    let (_, next) = value(data, record.fields.start).ok()?;
    match value(data, next).ok()?.0 {
        Value::Int(id) => Some(id),
        _ => None,
    }
}

/// The curve with the number `id` of its own in a store of sketch curves: a node of the type
/// [`SOLID_NODE`] in the segment of the features (docs/inventor/FORMAT.md "Ellipses and splines").
/// Lengths in mm, in the frame the store keeps it in.
pub fn stored_curve(parsed: &Parsed, node: &[u8], id: i32) -> Result<Curve, Blocked> {
    let stream = parsed.stream(node);
    let own = |r: &Record| {
        let (_, next) = value(stream.data, r.fields.start).ok()?;
        match value(stream.data, next).ok()?.0 {
            Value::Int(id) => Some(id),
            _ => None,
        }
    };
    let found = stream
        .records
        .iter()
        .position(|r| r.name.ends_with("-curve") && own(r) == Some(id));
    let Some(number) = found else {
        return Err(Blocked::one("the curve is not in the store"));
    };
    let mut reader = reader_of(stream, 0);
    match reader.curve(number) {
        Ok(i) => Ok(reader.out.curves.swap_remove(i)),
        Err(Stop) => Err(Blocked {
            reasons: reader.reasons.into_iter().collect(),
        }),
    }
}

/// Reads the node of type [`SOLID_NODE`] into the model. Only the bodies whose identifier is
/// in `solid_ids` are the part's solids; other bodies are counted and left out.
pub fn read(node: &[u8], solid_ids: &[i32]) -> Result<Solid, Blocked> {
    read_in(&Parsed::of(node)?, node, solid_ids)
}

/// As [`read`], of a node that is already split (`parsed`).
pub fn read_in(parsed: &Parsed, node: &[u8], solid_ids: &[i32]) -> Result<Solid, Blocked> {
    let stream = parsed.stream(node);
    let mut bodies = Vec::new();
    let mut found = Vec::new();
    let mut other_bodies = 0;
    for (i, r) in stream.records.iter().enumerate() {
        if r.name != "body" {
            continue;
        }
        match body_id(stream.data, r) {
            Some(id) if solid_ids.contains(&id) => {
                bodies.push(i);
                found.push(id);
            }
            Some(_) => other_bodies += 1,
            None => return Err(Blocked::one("malformed body")),
        }
    }
    if solid_ids.iter().any(|id| !found.contains(id)) {
        return Err(Blocked::one("solid body is not in the stream"));
    }
    model(stream, &bodies, other_bodies)
}

/// The body with the identifier `id` as it was when it came into the part, before later
/// features changed it (docs/inventor/FORMAT.md "The history behind the model"): the records are put
/// back to what they were at the end of the history step that made the body.
pub fn read_as_made(node: &[u8], id: i32) -> Result<Solid, Blocked> {
    read_as_made_in(&Parsed::of(node)?, node, id)
}

/// As [`read_as_made`], of a node that is already split (`parsed`).
pub fn read_as_made_in(parsed: &Parsed, node: &[u8], id: i32) -> Result<Solid, Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    // the newest step that made a body with this identifier
    let made = history.iter().enumerate().find_map(|(i, state)| {
        state.changes.iter().find_map(|&change| match change {
            (None, Some(n))
                if stream.records.get(n).and_then(|r| body_id(stream.data, r)) == Some(id) =>
            {
                Some((i, n))
            }
            _ => None,
        })
    });
    let Some((at, body)) = made else {
        return Err(Blocked::one(
            "the history kept with the stored solid does not say when the body was made",
        ));
    };
    let own = stream.records.clone();
    for state in &history[..at] {
        for &change in state.changes.iter().rev() {
            if let (Some(before), Some(after)) = change {
                let (Some(copy), Some(slot)) = (own.get(before), stream.records.get_mut(after))
                else {
                    return Err(Blocked::one(
                        "malformed history (record outside the stream)",
                    ));
                };
                *slot = copy.clone();
            }
        }
    }
    model(stream, &[body], 0)
}

/// The shell feature (its `index`) that made the owner of the attribute `record`, when the
/// attribute is the name a shell gives to the faces it makes.
fn shelled_by(stream: &Stream<'_>, record: &Record) -> Option<u32> {
    let custom = record.name == CUSTOM_ATTRIBUTE;
    if !custom && !record.name.starts_with(SHELL_TAG) {
        return None;
    }
    let mut f = Fields {
        data: stream.data,
        at: record.fields.start,
        end: record.fields.end,
    };
    let mut read = || -> Field<Option<u32>> {
        f.reference()?;
        f.int()?;
        for _ in 0..3 {
            f.reference()?;
        }
        if custom {
            if !matches!(f.next()?, Value::Text(kind) if kind == CUSTOM_SHELL_TAG) {
                return Ok(None);
            }
            f.int()?;
        }
        f.int()?;
        let n = f.int()?;
        if !(1..=16).contains(&n) {
            return Ok(None);
        }
        // the last maker made the face; those before it copied it
        let mut last = (-1, 0);
        for _ in 0..n {
            last = (f.int()?, f.int()?);
        }
        Ok((last.0 >= 0 && last.1 == -1).then_some(last.0 as u32))
    };
    read().unwrap_or(None)
}

/// The bodies as they were just before the shell feature with the `index` `feature` hollowed
/// one of them: before the oldest step of the history in which a face got that shell's name
/// (docs/inventor/FORMAT.md "Shell" and "The history behind the model"). One [`Solid`] for each body
/// that can be carried over; bodies that cannot (surfaces, faces the reader stops at) are
/// left out.
pub fn read_before_shell(
    parsed: &Parsed,
    node: &[u8],
    feature: u32,
) -> Result<Vec<Solid>, Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    let at = history.iter().rposition(|state| {
        state.changes.iter().any(|&change| match change {
            (None, Some(n)) => stream
                .records
                .get(n)
                .is_some_and(|r| shelled_by(&stream, r) == Some(feature)),
            _ => false,
        })
    });
    let Some(at) = at else {
        return Err(Blocked::one(
            "the history kept with the stored solid has no step of this feature",
        ));
    };
    let own = stream.records.clone();
    for state in &history[..=at] {
        for &change in state.changes.iter().rev() {
            if let (Some(before), Some(after)) = change {
                let (Some(copy), Some(slot)) = (own.get(before), stream.records.get_mut(after))
                else {
                    return Err(Blocked::one(
                        "malformed history (record outside the stream)",
                    ));
                };
                *slot = copy.clone();
            }
        }
    }
    // the bodies of that model: made in an older step and not removed in one
    let mut bodies = BTreeSet::new();
    for state in history[at + 1..].iter().rev() {
        for &change in &state.changes {
            let is_body = |n: usize| own.get(n).is_some_and(|r| r.name == "body");
            match change {
                (None, Some(n)) if is_body(n) => {
                    bodies.insert(n);
                }
                (Some(n), None) if is_body(n) => {
                    bodies.remove(&n);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    let mut reasons = BTreeSet::new();
    for body in bodies {
        let one = Stream {
            data: stream.data,
            version: stream.version,
            records: stream.records.clone(),
            definitions: stream.definitions.clone(),
        };
        match model(one, &[body], 0) {
            Ok(solid) => out.push(solid),
            Err(blocked) => reasons.extend(blocked.reasons),
        }
    }
    if out.is_empty() {
        reasons.insert("no solid body before the feature".into());
        return Err(Blocked {
            reasons: reasons.into_iter().collect(),
        });
    }
    Ok(out)
}

/// The solid bodies as they were just before and just after the step of the feature with
/// the `index` `feature`: the oldest step of the history in which a face got a name with
/// that feature as its only maker (docs/inventor/FORMAT.md "The history behind the model" and "What
/// an extrude's step shows"). Bodies that cannot be carried over (surfaces, faces the reader
/// stops at) are left out, with the reasons; `before` is empty for the first feature.
pub struct Around {
    pub before: Vec<Solid>,
    pub after: Vec<Solid>,
    /// Why bodies are missing from `before` or `after`.
    pub left_out: Vec<String>,
}

pub fn read_around(parsed: &Parsed, node: &[u8], feature: u32) -> Result<Around, Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    let at = history.iter().rposition(|state| {
        state.changes.iter().any(|&change| match change {
            (None, Some(n)) => stream
                .records
                .get(n)
                .is_some_and(|r| named_by(&stream, r) == Some(feature)),
            _ => false,
        })
    });
    let Some(at) = at else {
        return Err(Blocked::one(
            "the history kept with the stored solid has no step of this feature",
        ));
    };
    let own = stream.records.clone();
    let is_body = |n: usize| own.get(n).is_some_and(|r| r.name == "body");
    let mut out = Around {
        before: Vec::new(),
        after: Vec::new(),
        left_out: Vec::new(),
    };
    let mut reasons = BTreeSet::new();
    // undo the newer steps, read the model after the step; undo the step, read the one before
    for (undone, after) in [(at, true), (at + 1, false)] {
        let from = if after { 0 } else { at };
        for state in &history[from..undone] {
            for &change in state.changes.iter().rev() {
                if let (Some(before), Some(now)) = change {
                    let (Some(copy), Some(slot)) = (own.get(before), stream.records.get_mut(now))
                    else {
                        return Err(Blocked::one(
                            "malformed history (record outside the stream)",
                        ));
                    };
                    *slot = copy.clone();
                }
            }
        }
        let mut bodies = BTreeSet::new();
        for state in history[undone..].iter().rev() {
            for &change in &state.changes {
                match change {
                    (None, Some(n)) if is_body(n) => {
                        bodies.insert(n);
                    }
                    (Some(n), None) if is_body(n) => {
                        bodies.remove(&n);
                    }
                    _ => {}
                }
            }
        }
        for body in bodies {
            let one = Stream {
                data: stream.data,
                version: stream.version,
                records: stream.records.clone(),
                definitions: stream.definitions.clone(),
            };
            match model(one, &[body], 0) {
                Ok(solid) if after => out.after.push(solid),
                Ok(solid) => out.before.push(solid),
                Err(blocked) => reasons.extend(blocked.reasons),
            }
        }
    }
    out.left_out = reasons.into_iter().collect();
    Ok(out)
}

/// The solid bodies of the part as they were just after the step of the feature with the
/// `index` `feature`, each read on its own, and why bodies of that moment are missing. The
/// step is the one [`read_around`] takes; a feature that made no face alone (a pattern or a
/// mirror of features: the faces of its copies name it before the feature they copy) has
/// the oldest step in which a name lists it among its makers (docs/inventor/FORMAT.md "The history
/// behind the model": a feature is named as a maker for the first time in its own step).
/// A body that is still in the model at the end and is no solid of the part there (its
/// identifier is not in `solid_ids`: a surface, a construction body) is not one of the
/// bodies; a body that a later step took away (joined into another) is.
pub fn read_after(
    parsed: &Parsed,
    node: &[u8],
    feature: u32,
    solid_ids: &[i32],
) -> Result<(Vec<Solid>, Vec<String>), Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    let oldest = |names: &dyn Fn(&Record) -> bool| {
        history.iter().rposition(|state| {
            state.changes.iter().any(|&change| match change {
                (None, Some(n)) => stream.records.get(n).is_some_and(names),
                _ => false,
            })
        })
    };
    let at = oldest(&|r| named_by(&stream, r) == Some(feature))
        .or_else(|| oldest(&|r| makers_of(&stream, r).contains(&feature)));
    let Some(at) = at else {
        return Err(Blocked::one(
            "the history kept with the stored solid has no step of this feature",
        ));
    };
    let own = stream.records.clone();
    let is_body = |n: usize| own.get(n).is_some_and(|r| r.name == "body");
    // the body records of the model after the steps from `undone` on were undone
    let bodies_at = |undone: usize| {
        let mut bodies = BTreeSet::new();
        for state in history[undone..].iter().rev() {
            for &change in &state.changes {
                match change {
                    (None, Some(n)) if is_body(n) => {
                        bodies.insert(n);
                    }
                    (Some(n), None) if is_body(n) => {
                        bodies.remove(&n);
                    }
                    _ => {}
                }
            }
        }
        bodies
    };
    let data = stream.data;
    let at_end = bodies_at(0);
    let aside = |n: usize| {
        at_end.contains(&n)
            && !own
                .get(n)
                .and_then(|r| body_id(data, r))
                .is_some_and(|id| solid_ids.contains(&id))
    };
    for state in &history[..at] {
        for &change in state.changes.iter().rev() {
            if let (Some(before), Some(now)) = change {
                let (Some(copy), Some(slot)) = (own.get(before), stream.records.get_mut(now))
                else {
                    return Err(Blocked::one(
                        "malformed history (record outside the stream)",
                    ));
                };
                *slot = copy.clone();
            }
        }
    }
    let (mut out, mut reasons) = (Vec::new(), BTreeSet::new());
    for body in bodies_at(at).into_iter().filter(|&n| !aside(n)) {
        let one = Stream {
            data: stream.data,
            version: stream.version,
            records: stream.records.clone(),
            definitions: stream.definitions.clone(),
        };
        match model(one, &[body], 0) {
            Ok(solid) => out.push(solid),
            Err(blocked) => reasons.extend(blocked.reasons),
        }
    }
    Ok((out, reasons.into_iter().collect()))
}

/// An edge that a fillet or chamfer was given, as it was in the model just before the
/// feature's step (docs/inventor/FORMAT.md "Edges that a feature refers to").
#[derive(Debug, Clone, PartialEq)]
pub struct GivenEdge {
    /// The `index` of the edge id of the design segment that stands for the edge.
    pub id: u32,
    /// The name table key the edge id ends with.
    pub key: u32,
    /// The point half-way along the edge (mm).
    pub at: V3,
    /// Whether the feature's step removed or changed the edge. An edge it left as it was has
    /// not been rounded or cut in the file.
    pub worked: bool,
}

/// The fillet or chamfer (its `index`) that made the owner of the attribute `record`, when
/// the attribute is one of the names such a feature gives to the faces it makes and the
/// owner is a face.
fn blended_by(stream: &Stream<'_>, record: &Record) -> Option<u32> {
    let custom = record.name == CUSTOM_ATTRIBUTE;
    if !custom && !BLEND_TAGS.iter().any(|tag| record.name.starts_with(tag)) {
        return None;
    }
    let mut f = Fields {
        data: stream.data,
        at: record.fields.start,
        end: record.fields.end,
    };
    let mut read = || -> Field<Option<u32>> {
        f.reference()?;
        f.int()?;
        f.reference()?;
        f.reference()?;
        let owner = f.reference()?;
        if owner.and_then(|o| stream.records.get(o)).map(|r| &*r.name) != Some("face") {
            return Ok(None);
        }
        if custom {
            if !matches!(f.next()?, Value::Text(kind) if CUSTOM_BLEND_TAGS.contains(&kind)) {
                return Ok(None);
            }
            f.int()?;
        }
        f.int()?;
        let (makers, feature, instance) = (f.int()?, f.int()?, f.int()?);
        Ok((makers == 1 && feature >= 0 && instance == -1).then_some(feature as u32))
    };
    read().unwrap_or(None)
}

/// The attribute `record` as a link from an edge id of the design segment: (the `index` of
/// the id, its name table key, the record that carries the attribute).
fn matched_by(stream: &Stream<'_>, record: &Record) -> Option<(u32, u32, usize)> {
    let custom = record.name == CUSTOM_ATTRIBUTE;
    if !custom && !record.name.starts_with(MATCHED_TAG) {
        return None;
    }
    let mut f = Fields {
        data: stream.data,
        at: record.fields.start,
        end: record.fields.end,
    };
    let mut read = || -> Field<Option<(u32, u32, usize)>> {
        f.reference()?;
        f.int()?;
        f.reference()?;
        f.reference()?;
        let owner = f.reference()?;
        if custom {
            if !matches!(f.next()?, Value::Text(kind) if kind == CUSTOM_MATCHED_TAG) {
                return Ok(None);
            }
            f.int()?;
        }
        f.int()?;
        let (makers, id, instance, key) = (f.int()?, f.int()?, f.int()?, f.int()?);
        Ok(match owner {
            Some(owner) if makers == 1 && instance == -1 && id >= 0 && key >= 0 => {
                Some((id as u32, key as u32, owner))
            }
            _ => None,
        })
    };
    read().unwrap_or(None)
}

/// The feature (its `index`) that made the owner of the attribute `record`, when the
/// attribute is a name of any kind on a face and that feature is its only maker (FORMAT.md
/// "Names on faces": every kind starts alike).
fn named_by(stream: &Stream<'_>, record: &Record) -> Option<u32> {
    let custom = record.name == CUSTOM_ATTRIBUTE;
    if !custom && (!record.name.starts_with("NMx_") || record.name.starts_with(MATCHED_TAG)) {
        return None;
    }
    let mut f = Fields {
        data: stream.data,
        at: record.fields.start,
        end: record.fields.end,
    };
    let mut read = || -> Field<Option<u32>> {
        f.reference()?;
        f.int()?;
        f.reference()?;
        f.reference()?;
        let owner = f.reference()?;
        if owner.and_then(|o| stream.records.get(o)).map(|r| &*r.name) != Some("face") {
            return Ok(None);
        }
        if custom {
            match f.next()? {
                Value::Text(kind)
                    if kind.starts_with(b"INV_NMX_") && kind != CUSTOM_MATCHED_TAG => {}
                _ => return Ok(None),
            }
            f.int()?;
        }
        f.int()?;
        let (makers, feature, instance) = (f.int()?, f.int()?, f.int()?);
        Ok((makers == 1 && feature >= 0 && instance == -1).then_some(feature as u32))
    };
    read().unwrap_or(None)
}

/// An edge that carries an edge id of the design segment, as it was in one state of the
/// model (docs/inventor/FORMAT.md "Edges that a sketch projects").
#[derive(Debug, Clone, PartialEq)]
pub struct IdEdge {
    /// The `index` of the edge id of the design segment that stands for the edge.
    pub id: u32,
    /// The name table key the edge id ends with.
    pub key: u32,
    /// The two ends (mm); the same point for a closed edge.
    pub start: V3,
    pub end: V3,
    pub curve: Curve,
    /// Runs along the curve (start → end with rising parameter) or against it.
    pub forward: bool,
    /// The point half-way along the edge (mm).
    pub middle: V3,
}

/// A Fusion input selection recovered from its FPM marker at its creation state.
/// A face is returned as a single face's geometry and boundaries, not a solid body.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackedSelection {
    Edge { start: V3, end: V3, middle: V3, curve: Curve },
    Face(Solid),
}

/// One exact Fusion generic face name; a recipe group can contain several aliases.
#[derive(Debug,Clone,PartialEq,Eq,PartialOrd,Ord)]
pub struct FusionFaceName {pub key:String,pub makers:Vec<u32>,pub instance:u32}

fn fusion_face_names(stream:&Stream<'_>,face:usize)->Result<Vec<FusionFaceName>,Blocked> {
    let malformed=||Blocked::one("malformed Fusion face name attribute chain");
    let fields=|id:usize|stream.records.get(id).map(|r|Fields {data:stream.data,at:r.fields.start,end:r.fields.end});
    let mut f=fields(face).ok_or_else(malformed)?;
    let mut at=f.reference().map_err(|_|malformed())?;
    let mut seen=BTreeSet::new();let mut names=Vec::new();
    while let Some(id)=at {
        if !seen.insert(id) {return Err(malformed());}
        let record=stream.records.get(id).ok_or_else(malformed)?;
        let mut f=fields(id).ok_or_else(malformed)?;
        let mut read=||->Field<(Option<usize>,Vec<FusionFaceName>)> {
            f.reference()?;f.int()?;let next=f.reference()?;f.reference()?;let owner=f.reference()?;
            if record.name!=CUSTOM_ATTRIBUTE || !matches!(f.next()?,Value::Text(b"generic_tag_attrib_def")) {
                return Ok((next,vec![]));
            }
            if owner!=Some(face) || f.int()?!=3 || f.int()?!=3 || f.int()? != -1
                || !matches!(f.next()?,Value::Text(b"generic_tag_attrib_def ")) {return Err(());}
            let count=usize::try_from(f.int()?).map_err(|_|())?;
            if count>stream.records.len() {return Err(());}
            let mut names=Vec::new();
            for _ in 0..count {
                if !matches!(f.int()?,1..=3) {return Err(());}
                let Value::Text(key)=f.next()? else{return Err(())};
                if f.int()?!=0 {return Err(());}
                let n=usize::try_from(f.int()?).map_err(|_|())?;
                if n==0 || n>stream.records.len() {return Err(());}
                let mut makers=Vec::new();
                for _ in 0..n {makers.push(u32::try_from(f.int()?).map_err(|_|())?);}
                let instance=u32::try_from(f.int()?).map_err(|_|())?;
                names.push(FusionFaceName {key:String::from_utf8(key.to_vec()).map_err(|_|())?,makers,instance});
            }
            Ok((next,names))
        };
        let (next,mut found)=read().map_err(|_|malformed())?;names.append(&mut found);at=next;
    }
    Ok(names)
}

/// Read the newest surviving input face named by an exact Fusion alias group.
/// The body is identified in the current catalogue, then followed through history.
pub fn read_fusion_named_face(parsed:&Parsed,node:&[u8],body_key:u64,aliases:&[FusionFaceName])->Result<Solid,Blocked> {
    if aliases.is_empty(){return Err(Blocked::one("empty Fusion face name group"));}
    let candidates:Vec<_>=body_identifiers(parsed,node).into_iter()
        .filter(|(_,id)|id.is_some_and(|id|i64::from(id)==body_key as i64)).collect();
    let [(body,_)]=candidates.as_slice()else{return Err(Blocked::one("Fusion selected body missing or ambiguous"));};
    let (mut stream,history)=parsed.with_history(node)?;let originals=stream.records.clone();
    for undone in 0..=history.len() {
        let links=Links::of(&stream);let holds:Vec<_>=(0..stream.records.len()).collect();
        let reachable=links.reach(&holds,*body);let mut matches=Vec::new();
        for (id,record) in stream.records.iter().enumerate() {
            if !reachable.get(id).copied().unwrap_or(false) || record.name!="face" {continue;}
            let names=fusion_face_names(&stream,id)?;
            if names.iter().any(|n|aliases.contains(n)){matches.push(id);}
        }
        if matches.len()>1 {return Err(Blocked::one("Fusion face name group is ambiguous in its latest matching state"));}
        if let [face]=matches.as_slice() {
            let transforms:Vec<_>=stream.records.iter().enumerate().filter_map(|(id,r)|
                (reachable.get(id)==Some(&true) && r.name=="transform").then_some(id)).collect();
            let mut reader=reader_of(stream,0);
            for transform in transforms {reader.identity(transform).map_err(|_|Blocked::one("Fusion selected body transform is not identity"))?;}
            let (face,_)=reader.face(*face,&mut false).map_err(|_|Blocked {reasons:reader.reasons.iter().cloned().collect()})?;
            reader.out.faces.push(face);return Ok(reader.out);
        }
        let Some(state)=history.get(undone)else{break};
        for &(before,after) in state.changes.iter().rev() {
            match (before,after) {
                (None,Some(id)) if id==*body=>return Err(Blocked::one("Fusion selected face is absent before its body was created")),
                (Some(before),Some(after))=>{
                    let (Some(record),Some(slot))=(originals.get(before),stream.records.get_mut(after))else{
                        return Err(Blocked::one("malformed Fusion face selection history"));};
                    *slot=record.clone();
                },_=>{},
            }
        }
    }
    Err(Blocked::one("Fusion selected face name not found in the selected body's history"))
}

fn fusion_marker(stream: &Stream<'_>, record: &Record) -> Option<(u32, usize)> {
    if record.name != CUSTOM_ATTRIBUTE { return None; }
    let mut f = Fields { data: stream.data, at: record.fields.start, end: record.fields.end };
    let mut read = || -> Field<Option<(u32, usize)>> {
        f.reference()?; f.int()?; f.reference()?; f.reference()?;
        let owner = f.reference()?;
        if !matches!(f.next()?, Value::Text(b"FPM_tracked_attrib_def")) || f.int()? != 1 { return Ok(None); }
        let id = f.int()?;
        Ok(owner.filter(|_| id >= 0).map(|owner| (id as u32, owner)))
    };
    read().ok().flatten()
}

/// Resolve the exact selection object id in a Fusion component's history blob.
/// No selection is inferred by proximity, equal body volumes or a current cache body.
fn fusion_selection_reader<'a>(parsed: &Parsed, node: &'a [u8], selection: u32) -> Result<(Reader<'a>,usize), Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    let markers: Vec<_> = history.iter().enumerate().flat_map(|(at, state)| {
        state.changes.iter().filter_map(|change| match *change {
            (None, Some(n)) => {
                let (id, owner) = fusion_marker(&stream, stream.records.get(n)?)?;
                (id == selection).then_some((at, owner))
            },
            _ => None,
        }).collect::<Vec<_>>()
    }).collect();
    let [(at, owner)] = markers.as_slice() else {
        return Err(Blocked::one(if markers.is_empty() {
            "Fusion input selection marker missing"
        } else { "Fusion input selection marker ambiguous" }));
    };
    let originals = stream.records.clone();
    // The marker-add step itself is retained: its owner is the selected input entity.
    for state in &history[..*at] {
        for &(before, after) in state.changes.iter().rev() {
            if let (Some(before), Some(after)) = (before, after) {
                let (Some(record), Some(slot)) = (originals.get(before), stream.records.get_mut(after)) else {
                    return Err(Blocked::one("malformed Fusion selection history"));
                };
                *slot = record.clone();
            }
        }
    }
    let transforms: Vec<_> = stream.records.iter().enumerate()
        .filter_map(|(i, r)| (r.name == "transform").then_some(i)).collect();
    let mut reader = reader_of(stream, 0);
    // The current public topology interface uses component coordinates. Unknown
    // historical body transforms must not be silently interpreted as identity.
    for transform in transforms {
        if reader.identity(transform).is_err() {
            return Err(Blocked { reasons: reader.reasons.into_iter().collect() });
        }
    }
    Ok((reader,*owner))
}

/// Resolve the geometry of the exact marked input entity.
pub fn read_fusion_selection(parsed: &Parsed, node: &[u8], selection: u32) -> Result<TrackedSelection, Blocked> {
    let (mut reader,owner)=fusion_selection_reader(parsed,node,selection)?;
    match reader.stream.records.get(owner).map(|r| &*r.name) {
        Some("edge" | "tedge-edge") => {
            let (Some(edge), _) = reader.edge(owner, None).map_err(|_| Blocked {
                reasons: reader.reasons.iter().cloned().collect(),
            })? else { return Err(Blocked::one("Fusion selected edge has no geometry")); };
            let e = &reader.out.edges[edge];
            Ok(TrackedSelection::Edge { start: reader.out.points[e.start], end: reader.out.points[e.end],
                middle: reader.out.inner[edge][1], curve: reader.out.curves[e.curve].clone() })
        },
        Some("face") => {
            let (face, _) = reader.face(owner, &mut false).map_err(|_| Blocked {
                reasons: reader.reasons.iter().cloned().collect(),
            })?;
            reader.out.faces.push(face);
            Ok(TrackedSelection::Face(reader.out))
        },
        _ => Err(Blocked::one("Fusion input marker does not identify an edge or face")),
    }
}

/// Oriented supporting surfaces incident to one marked edge at its input state.
#[derive(Debug,Clone,PartialEq)]
pub struct FusionEdgeSide {pub surface:Surface,pub forward:bool,pub coedge_reversed:bool}

pub fn read_fusion_edge_sides(parsed:&Parsed,node:&[u8],selection:u32)->Result<[FusionEdgeSide;2],Blocked> {
    let (mut r,owner)=fusion_selection_reader(parsed,node,selection)?;
    let malformed=||Blocked::one("Fusion selected edge adjacency is not a reciprocal manifold pair");
    r.edge(owner,None).map_err(|_|malformed())?; // validate the complete record before reading its coedge link
    let record=r.stream.records.get(owner).ok_or_else(malformed)?;
    let mut fields=Fields {data:r.stream.data,at:record.fields.start,end:record.fields.end};
    // The common entity header precedes every edge's topology fields.
    fields.common().map_err(|_|malformed())?;
    let first=(||->Field<usize>{fields.reference()?;fields.float()?;fields.reference()?;fields.float()?;fields.reference()?.ok_or(())})().map_err(|_|malformed())?;
    let a=r.coedge(first).map_err(|_|malformed())?;
    let partner=a.partner.ok_or_else(malformed)?;
    let b=r.coedge(partner).map_err(|_|malformed())?;
    if first==partner || b.partner!=Some(first) || a.edge!=owner || b.edge!=owner || a.reversed==b.reversed {
        return Err(malformed());
    }
    let mut result=Vec::new();
    for coedge in [a,b] {
        let loop_=coedge.owner.ok_or_else(malformed)?;
        let face=r.decode(loop_,"loop",|f|{f.reference()?;f.reference()?;f.reference()?.ok_or(())}).map_err(|_|malformed())?;
        let (surface,forward)=r.decode(face,"face",|f| {
            f.reference()?;f.reference()?;f.reference()?;f.reference()?;
            let surface=f.reference()?.ok_or(())?;let forward=!f.flag()?;
            if f.flag()? {f.flag()?;return Err(());}
            Ok((surface,forward))
        }).map_err(|_|malformed())?;
        let surface=r.surface(surface).map_err(|_|malformed())?;
        result.push(FusionEdgeSide {surface:r.out.surfaces[surface].clone(),forward,coedge_reversed:coedge.reversed});
    }
    result.try_into().map_err(|_|malformed())
}

/// The edges that carry an edge id of the design segment in the model as it was just before
/// the fillet or chamfer with the `index` `feature` worked on it: before the oldest step of
/// the history in which a face got a name of that feature (docs/inventor/FORMAT.md "Edges that a
/// feature refers to" and "The history behind the model"). Edges of every feature's ids are
/// given; the caller knows which ids are the feature's.
pub fn read_given_edges(node: &[u8], feature: u32) -> Result<Vec<GivenEdge>, Blocked> {
    read_given_edges_in(&Parsed::of(node)?, node, feature)
}

/// As [`read_given_edges`], of a node that is already split (`parsed`).
pub fn read_given_edges_in(
    parsed: &Parsed,
    node: &[u8],
    feature: u32,
) -> Result<Vec<GivenEdge>, Blocked> {
    let own = |stream: &Stream<'_>, r: &Record| blended_by(stream, r) == Some(feature);
    Ok(edges_with_ids(parsed, node, Some(&own))?
        .into_iter()
        .map(|(edge, worked)| GivenEdge {
            id: edge.id,
            key: edge.key,
            at: edge.middle,
            worked,
        })
        .collect())
}

/// The edges that carry an edge id of the design segment in the model as it was just before
/// the feature with the `index` `feature` changed the body: before the oldest step of the
/// history in which a face got a name with that feature as its only maker. Without a feature:
/// in the model as it is at the end (docs/inventor/FORMAT.md "Edges that a sketch projects").
pub fn read_edges_before(node: &[u8], feature: Option<u32>) -> Result<Vec<IdEdge>, Blocked> {
    read_edges_before_in(&Parsed::of(node)?, node, feature)
}

/// As [`read_edges_before`], of a node that is already split (`parsed`).
pub fn read_edges_before_in(
    parsed: &Parsed,
    node: &[u8],
    feature: Option<u32>,
) -> Result<Vec<IdEdge>, Blocked> {
    let found = match feature {
        Some(feature) => {
            let own = |stream: &Stream<'_>, r: &Record| named_by(stream, r) == Some(feature);
            edges_with_ids(parsed, node, Some(&own))?
        }
        None => edges_with_ids(parsed, node, None)?,
    };
    Ok(found.into_iter().map(|(edge, _)| edge).collect())
}

/// The edges with an edge id in the model before the oldest step in which a record that
/// `own` accepts was made (without `own`: in the current model), each with whether that step
/// removed or changed the edge.
#[allow(clippy::type_complexity)]
fn edges_with_ids(
    parsed: &Parsed,
    node: &[u8],
    own: Option<&dyn Fn(&Stream<'_>, &Record) -> bool>,
) -> Result<Vec<(IdEdge, bool)>, Blocked> {
    let (mut stream, history) = parsed.with_history(node)?;
    let at = match own {
        Some(own) => {
            let at = history.iter().rposition(|state| {
                state.changes.iter().any(|&change| match change {
                    (None, Some(n)) => stream.records.get(n).is_some_and(|r| own(&stream, r)),
                    _ => false,
                })
            });
            let Some(at) = at else {
                return Err(Blocked::one(
                    "the history kept with the stored solid has no step of this feature",
                ));
            };
            Some(at)
        }
        None if history.is_empty() => {
            return Err(Blocked::one("the stored solid has no history"));
        }
        None => None,
    };
    // the steps to undo, and the older ones
    let undone = at.map_or(0, |at| at + 1);
    let own = stream.records.clone();
    for state in &history[..undone] {
        for &change in state.changes.iter().rev() {
            if let (Some(before), Some(after)) = change {
                let (Some(copy), Some(slot)) = (own.get(before), stream.records.get_mut(after))
                else {
                    return Err(Blocked::one(
                        "malformed history (record outside the stream)",
                    ));
                };
                *slot = copy.clone();
            }
        }
    }
    // the links of that model: made in an older step and not removed in one
    let mut links = BTreeSet::new();
    for state in history[undone..].iter().rev() {
        for &change in &state.changes {
            let is_link = |n: usize| {
                own.get(n)
                    .is_some_and(|r| r.name == CUSTOM_ATTRIBUTE || r.name.starts_with(MATCHED_TAG))
            };
            match change {
                (None, Some(n)) if is_link(n) => {
                    links.insert(n);
                }
                (Some(n), None) if is_link(n) => {
                    links.remove(&n);
                }
                _ => {}
            }
        }
    }
    // what the feature's step did to a record
    let mut worked = BTreeSet::new();
    for &change in at.map_or(&[][..], |at| &history[at].changes) {
        match change {
            (Some(n), None) | (Some(_), Some(n)) => {
                worked.insert(n);
            }
            _ => {}
        }
    }
    let found: Vec<(u32, u32, usize)> = links
        .into_iter()
        .filter_map(|n| matched_by(&stream, stream.records.get(n)?))
        .filter(|&(_, _, owner)| {
            stream
                .records
                .get(owner)
                .is_some_and(|r| r.name == "edge" || r.name == "tedge-edge")
        })
        .collect();
    let transforms: Vec<usize> = (0..stream.records.len())
        .filter(|&n| stream.records[n].name == "transform")
        .collect();
    let mut reader = reader_of(stream, 0);
    // points are given as the records have them: no body may stand elsewhere
    if transforms.into_iter().any(|n| reader.identity(n).is_err()) {
        return Err(Blocked {
            reasons: reader.reasons.into_iter().collect(),
        });
    }
    let mut out = Vec::new();
    for (id, key, owner) in found {
        // an edge that cannot be read is not given: the caller has no edge for that id
        if let Ok((Some(edge), _)) = reader.edge(owner, None) {
            let e = &reader.out.edges[edge];
            out.push((
                IdEdge {
                    id,
                    key,
                    start: reader.out.points[e.start],
                    end: reader.out.points[e.end],
                    curve: reader.out.curves[e.curve].clone(),
                    forward: e.forward,
                    middle: reader.out.inner[edge][1],
                },
                worked.contains(&owner),
            ));
        }
    }
    Ok(out)
}

/// One feature of the part, in the order of the features in its history, for
/// [`effects_on_solids`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The `index` of its node in the design segment; `None` when it could not be read.
    pub index: Option<u32>,
    /// Whether its place among the others is its place in the history (not so for a feature
    /// the browser does not list).
    pub listed: bool,
    /// Whether the answer is wanted for it.
    pub wanted: bool,
}

/// The features (their `index`) that the attribute `record` names as makers, when it is a
/// name of any kind (FORMAT.md "Names on faces": every kind starts alike): those that copied
/// what carries the name, then the one that made it. A link from an id of the design segment
/// is no name.
fn makers_of(stream: &Stream<'_>, record: &Record) -> Vec<u32> {
    let custom = record.name == CUSTOM_ATTRIBUTE;
    if !custom && (!record.name.starts_with("NMx_") || record.name.starts_with(MATCHED_TAG)) {
        return Vec::new();
    }
    let mut f = Fields {
        data: stream.data,
        at: record.fields.start,
        end: record.fields.end,
    };
    let mut read = || -> Field<Vec<u32>> {
        f.reference()?;
        f.int()?;
        for _ in 0..3 {
            f.reference()?;
        }
        if custom {
            match f.next()? {
                Value::Text(kind)
                    if kind.starts_with(b"INV_NMX_") && kind != CUSTOM_MATCHED_TAG => {}
                _ => return Ok(Vec::new()),
            }
            f.int()?;
        }
        f.int()?;
        let n = f.int()?;
        if !(1..=16).contains(&n) {
            return Ok(Vec::new());
        }
        let mut makers = Vec::new();
        for _ in 0..n {
            let (feature, _) = (f.int()?, f.int()?);
            if feature >= 0 {
                makers.push(feature as u32);
            }
        }
        Ok(makers)
    };
    read().unwrap_or_default()
}

/// The body at the record `body` of the model as `stream` has it now, when it is a closed
/// solid the reader can carry over; else the reasons.
fn body_at(stream: &mut Stream<'_>, body: usize) -> Result<Solid, Vec<String>> {
    let taken = Stream {
        data: stream.data,
        version: stream.version,
        records: std::mem::take(&mut stream.records),
        definitions: std::mem::take(&mut stream.definitions),
    };
    let mut reader = reader_of(taken, 0);
    reader.body(body);
    reader.bands();
    stream.records = std::mem::take(&mut reader.stream.records);
    stream.definitions = std::mem::take(&mut reader.stream.definitions);
    if !reader.reasons.is_empty() {
        return Err(reader.reasons.into_iter().collect());
    }
    if reader.out.solids.is_empty() {
        return Err(vec![NO_SOLID.into()]);
    }
    Ok(reader.out)
}

/// Whether two readings of a body are the same points, curves, edges, surfaces and faces in
/// the same order: nothing but names on its faces can differ.
fn same_records(a: &Solid, b: &Solid) -> bool {
    a.points == b.points
        && a.curves == b.curves
        && a.edges == b.edges
        && a.surfaces == b.surfaces
        && a.solids == b.solids
        && a.voids == b.voids
        && a.faces.len() == b.faces.len()
        && a.faces
            .iter()
            .zip(&b.faces)
            .all(|(x, y)| x.surface == y.surface && x.forward == y.forward && x.loops == y.loops)
}

/// A point or vector in whole steps of [`OUTLINE_MM`] or [`OUTLINE_DIRECTION`].
type Q3 = [i64; 3];
/// Lengths of an outline are compared in steps of this size (mm), unit vectors in steps of
/// [`OUTLINE_DIRECTION`].
const OUTLINE_MM: f64 = 1e-7;
const OUTLINE_DIRECTION: f64 = 1e-9;

fn steps(v: f64, size: f64) -> i64 {
    (v / size).round() as i64
}

fn steps3(v: V3, size: f64) -> Q3 {
    v.map(|c| steps(c, size))
}

/// A surface with the side the material is on, written so that two records of the same
/// surface give the same text. A plane is its outward normal and its distance from the
/// origin; any other surface is its values as stored.
fn surface_key(surface: &Surface, forward: bool) -> String {
    match surface {
        Surface::Plane { origin, normal, .. } => {
            let n = if forward { *normal } else { mul(*normal, -1.0) };
            format!(
                "plane {:?} {}",
                steps3(n, OUTLINE_DIRECTION),
                steps(dot(n, *origin), OUTLINE_MM)
            )
        }
        other => format!("{other:?} {forward}"),
    }
}

/// A curve as a set of points with a direction, written so that two records of the same
/// curve give the same text, and whether that direction is against the record's. A line is
/// its direction (the first component that is not 0 positive) and the point on it nearest to
/// the origin; a circle its centre, normal (likewise) and radius; any other curve its values
/// as stored.
fn curve_key(curve: &Curve) -> (String, bool) {
    let against = |v: &V3| {
        v.iter()
            .find(|c| steps(**c, OUTLINE_DIRECTION) != 0)
            .is_some_and(|c| *c < 0.0)
    };
    match curve {
        Curve::Line { origin, direction } => {
            let turned = against(direction);
            let d = if turned {
                mul(*direction, -1.0)
            } else {
                *direction
            };
            let foot = sub(*origin, mul(d, dot(*origin, d)));
            (
                format!(
                    "line {:?} {:?}",
                    steps3(d, OUTLINE_DIRECTION),
                    steps3(foot, OUTLINE_MM)
                ),
                turned,
            )
        }
        Curve::Ellipse {
            centre,
            normal,
            radius,
            ratio,
            ..
        } if *ratio == 1.0 => {
            let turned = against(normal);
            let n = if turned { mul(*normal, -1.0) } else { *normal };
            (
                format!(
                    "circle {:?} {:?} {}",
                    steps3(*centre, OUTLINE_MM),
                    steps3(n, OUTLINE_DIRECTION),
                    steps(*radius, OUTLINE_MM)
                ),
                turned,
            )
        }
        other => (format!("{other:?}"), false),
    }
}

/// For every surface of a body, with the side its material is on: the outline of all its
/// faces on that surface taken together. Per curve and direction along it, the ends of the
/// runs of edges that bound those faces: +n where n runs start, −n where they end. An edge
/// between two faces on the same surface is used once each way and is no part of the
/// outline; edges that follow each other on one curve are one run, so an outline does not
/// change when a face is divided or an edge gets a vertex. A boundary that is one point (the
/// tip of a cone) stands under the point.
///
/// Two closed bodies with the same outlines are the same solid: on each surface the faces
/// cover the region that lies to the left of the outline, and edges of a valid body do not
/// lie on each other, so the runs are told by their ends (a run without ends is a whole
/// closed curve).
type Outline =
    std::collections::BTreeMap<String, std::collections::BTreeMap<(String, bool), Vec<(Q3, i32)>>>;

fn outline(s: &Solid) -> Outline {
    use std::collections::BTreeMap;
    let curves: Vec<(String, bool)> = s.curves.iter().map(curve_key).collect();
    let mut surfaces: HashMap<(usize, bool), String> = HashMap::new();
    // surface → (curve, rising along it, from, to) → how often
    let mut uses: BTreeMap<String, BTreeMap<(String, bool, Q3, Q3), i32>> = BTreeMap::new();
    for face in &s.faces {
        let class = surfaces
            .entry((face.surface, face.forward))
            .or_insert_with(|| surface_key(&s.surfaces[face.surface], face.forward))
            .clone();
        let of = uses.entry(class).or_default();
        for l in &face.loops {
            match l {
                Loop::Vertex(p) => {
                    let at = steps3(s.points[*p], OUTLINE_MM);
                    *of.entry((format!("point {at:?}"), true, at, at))
                        .or_default() += 1;
                }
                Loop::Edges(edges) => {
                    for &(e, along) in edges {
                        let edge = &s.edges[e];
                        let (key, turned) = &curves[edge.curve];
                        let rising = (along == edge.forward) != *turned;
                        let (from, to) = if along {
                            (edge.start, edge.end)
                        } else {
                            (edge.end, edge.start)
                        };
                        let ends = (
                            steps3(s.points[from], OUTLINE_MM),
                            steps3(s.points[to], OUTLINE_MM),
                        );
                        *of.entry((key.clone(), rising, ends.0, ends.1)).or_default() += 1;
                    }
                }
            }
        }
    }
    let mut out = Outline::new();
    for (class, of) in uses {
        let mut runs: BTreeMap<(String, bool), BTreeMap<Q3, i32>> = BTreeMap::new();
        for ((key, rising, from, to), &n) in &of {
            // the same piece of the curve walked the other way: an edge inside the region
            let back = of
                .get(&(key.clone(), !rising, *to, *from))
                .copied()
                .unwrap_or(0);
            if n <= back {
                continue;
            }
            let run = runs.entry((key.clone(), *rising)).or_default();
            *run.entry(*from).or_default() += n - back;
            *run.entry(*to).or_default() -= n - back;
        }
        let runs = runs
            .into_iter()
            .map(|(k, ends)| (k, ends.into_iter().filter(|&(_, n)| n != 0).collect()))
            .collect();
        out.insert(class, runs);
    }
    out
}

const CHANGED_SHAPE: &str =
    "a step that is or may be its own changed the shape of a solid of the part";

/// What the features marked as `wanted` did to the solids of the part (the bodies whose
/// identifier is in `solid_ids`, as they are at the end), as far as the history kept with
/// the stored solid proves it (docs/inventor/FORMAT.md "The history behind the model", docs/inventor/MAPPING.md
/// "A lost feature that left the solid as it was"). `features` are all features of the part
/// in the order of its history; the result has an entry for each wanted one.
///
/// A step belongs to the feature that a name made in it lists as a maker for the first time
/// (the oldest such step is the feature's own). A wanted feature answers for that step and
/// for every newer step that names it and is no other feature's first; a feature that no
/// name lists answers for every step between the first steps of its neighbours in the
/// history, since any of them may be its own (every step that is nobody's first when its
/// place is not known). Each of those steps is looked at:
///
/// - it changed nothing but attributes (records `…attrib` made, removed or changed; other
///   records changed only in their first field, the attribute they carry): no body changed;
/// - it made the body of a solid of the part: a change;
/// - no record it made or changed is one a solid of the part consists of after it
///   ([`Links::reach`]): no solid of the part changed, whatever it did to other bodies;
/// - it removed a face or a point of such a solid: a change;
/// - else each solid of the part it touched is read before and after it: another shape
///   after it (other [`outline`]s) is a change, the same outlines with other records a
///   division of faces; a body that cannot be read at either moment leaves the answer open.
///
/// Bodies that are no solid of the part at the end are not looked at.
pub fn effects_on_solids(
    node: &[u8],
    solid_ids: &[i32],
    features: &[Placed],
) -> Vec<Option<SolidEffect>> {
    effects_on_solids_in(Parsed::of(node).as_ref(), node, solid_ids, features)
}

/// As [`effects_on_solids`], of a node that is already split (`parsed`, or why it cannot be).
pub fn effects_on_solids_in(
    parsed: Result<&Parsed, &Blocked>,
    node: &[u8],
    solid_ids: &[i32],
    features: &[Placed],
) -> Vec<Option<SolidEffect>> {
    let all = |why: String| -> Vec<Option<SolidEffect>> {
        let answer = |f: &Placed| f.wanted.then(|| SolidEffect::NotKnown(why.clone()));
        features.iter().map(answer).collect()
    };
    if !features.iter().any(|f| f.wanted) {
        return vec![None; features.len()];
    }
    let (mut stream, history) = match parsed
        .map_err(Blocked::clone)
        .and_then(|p| p.with_history(node))
    {
        Ok(found) => found,
        Err(blocked) => {
            return all(format!(
                "the history kept with the stored solid cannot be read ({})",
                blocked.reasons.join(", ")
            ))
        }
    };
    if history.iter().all(|state| state.changes.is_empty()) {
        return all("the file keeps no history of its solid".into());
    }
    let own = stream.records.clone();
    let links = Links::of(&stream);
    // which record each place of the model holds: its own, until steps are put back
    let mut holds: Vec<usize> = (0..own.len()).collect();
    // the features each step names, and the oldest step that names each feature
    let makers: Vec<BTreeSet<u32>> = history
        .iter()
        .map(|state| {
            let made = state.changes.iter().filter_map(|&change| match change {
                (None, Some(n)) => own.get(n),
                _ => None,
            });
            made.flat_map(|r| makers_of(&stream, r)).collect()
        })
        .collect();
    let mut first: HashMap<u32, usize> = HashMap::new();
    for (i, named) in makers.iter().enumerate() {
        for &feature in named {
            first.insert(feature, i);
        }
    }
    let mut begins = vec![false; history.len()];
    for &i in first.values() {
        begins[i] = true;
    }
    // the solids of the part: the record of each body and the step that made it
    let is_body = |n: usize| own.get(n).is_some_and(|r| r.name == "body");
    let mut made: HashMap<usize, usize> = HashMap::new();
    let mut removed: BTreeSet<usize> = BTreeSet::new();
    for (i, state) in history.iter().enumerate() {
        for &change in &state.changes {
            match change {
                (None, Some(n)) if is_body(n) => {
                    made.insert(n, i);
                }
                (Some(n), None) if is_body(n) => {
                    removed.insert(n);
                }
                _ => {}
            }
        }
    }
    let mut solids: Vec<(usize, usize)> = Vec::new();
    for &id in solid_ids {
        let found = made
            .iter()
            .find(|&(n, _)| !removed.contains(n) && body_id(stream.data, &own[*n]) == Some(id));
        match found {
            Some((&n, &at)) => solids.push((n, at)),
            None => {
                return all(
                    "the history kept with the stored solid does not say when a solid of the \
                     part was made"
                        .into(),
                )
            }
        }
    }
    solids.sort_unstable();
    // the steps each wanted feature answers for
    let step_of = |f: &Placed| f.index.and_then(|i| first.get(&i)).copied();
    let mut asked: Vec<Option<Result<Vec<usize>, String>>> = Vec::new();
    for (place, f) in features.iter().enumerate() {
        if !f.wanted {
            asked.push(None);
            continue;
        }
        let nobodys = |i: &usize| !begins[*i];
        asked.push(Some(match (f.index, step_of(f)) {
            (None, _) => Err(
                "the feature could not be read far enough to find it in the \
                              history kept with the stored solid"
                    .into(),
            ),
            (Some(index), Some(own_step)) => {
                let mut steps: Vec<usize> = (0..own_step)
                    .filter(|i| makers[*i].contains(&index))
                    .filter(nobodys)
                    .collect();
                steps.push(own_step);
                Ok(steps)
            }
            (Some(_), None) if !f.listed => Ok((0..history.len()).filter(nobodys).collect()),
            (Some(_), None) => {
                // newer than the first step of the feature before it, older than that of
                // the feature after it (the newest step is number 0)
                let listed = |f: &&Placed| f.listed;
                let before = features[..place]
                    .iter()
                    .rev()
                    .filter(listed)
                    .find_map(step_of);
                let after = features[place + 1..]
                    .iter()
                    .filter(listed)
                    .find_map(step_of);
                let (from, to) = (after.map_or(0, |i| i + 1), before.unwrap_or(history.len()));
                if after.is_some_and(|a| a >= to) {
                    Err(
                        "the steps of the features around it do not stand in the order of \
                         the history"
                            .into(),
                    )
                } else {
                    Ok((from..to).collect())
                }
            }
        }));
    }
    let needed: BTreeSet<usize> = asked
        .iter()
        .flatten()
        .flat_map(|steps| steps.iter().flatten().copied())
        .collect();
    // what each of those steps did, from the newest: the model is put back step by step
    let rank = |e: &SolidEffect| match e {
        SolidEffect::NoStep => 0,
        SolidEffect::NoSolidChanged => 1,
        SolidEffect::FacesDivided => 2,
        SolidEffect::NotKnown(_) => 3,
        SolidEffect::Changed(_) => 4,
    };
    let worse = |a: SolidEffect, b: SolidEffect| if rank(&b) > rank(&a) { b } else { a };
    let attribute = |n: usize| own.get(n).is_some_and(|r| r.name.ends_with("attrib"));
    let mut did: HashMap<usize, SolidEffect> = HashMap::new();
    let mut undone = 0;
    // a body as read with `undone` steps put back, for the step that comes next
    let mut read: HashMap<(usize, usize), Result<Solid, Vec<String>>> = HashMap::new();
    for &step in &needed {
        while undone < step {
            if undo(&mut stream, &own, &mut holds, &history[undone]).is_none() {
                return all("the history kept with the stored solid is malformed".into());
            }
            undone += 1;
        }
        // everything but the attribute a record carries
        let data = stream.data;
        let rest = |r: &Record| match value(data, r.fields.start) {
            Ok((Value::Ref(_), next)) => data.get(next..r.fields.end),
            _ => None,
        };
        // the records that are new or other than before, attributes aside
        let new: Vec<usize> = history[step]
            .changes
            .iter()
            .filter_map(|&change| match change {
                (Some(b), Some(n)) if !attribute(n) => {
                    let same = match (own.get(b), stream.records.get(n)) {
                        (Some(was), Some(is)) => {
                            was.name == is.name && rest(was).is_some() && rest(was) == rest(is)
                        }
                        _ => false,
                    };
                    (!same).then_some(n)
                }
                (None, Some(n)) if !attribute(n) => Some(n),
                _ => None,
            })
            .collect();
        let names_only = new.is_empty()
            && history[step].changes.iter().all(|&change| match change {
                (Some(n), None) => attribute(n),
                _ => true,
            });
        if names_only {
            did.insert(step, SolidEffect::NoSolidChanged);
            continue;
        }
        if solids.iter().any(|&(_, at)| at == step) {
            let what = "a step that is or may be its own made a solid of the part";
            did.insert(step, SolidEffect::Changed(what.into()));
            continue;
        }
        // the solids of the part with such a record
        let mut touched = Vec::new();
        for &(body, _) in solids.iter().filter(|&&(_, at)| at > step) {
            let of = links.reach(&holds, body);
            if new.iter().any(|&n| of.get(n) == Some(&true)) {
                touched.push(body);
            }
        }
        if touched.is_empty() {
            did.insert(step, SolidEffect::NoSolidChanged);
            continue;
        }
        // the model before the step: a face or a point of such a solid that the step
        // removed is a change, without reading the body
        let Some(after) = undo(&mut stream, &own, &mut holds, &history[step]) else {
            return all("the history kept with the stored solid is malformed".into());
        };
        let gone: Vec<usize> = history[step]
            .changes
            .iter()
            .filter_map(|&change| match change {
                (Some(n), None)
                    if own
                        .get(n)
                        .is_some_and(|r| r.name == "face" || r.name == "point") =>
                {
                    Some(n)
                }
                _ => None,
            })
            .collect();
        let lost_some = !gone.is_empty()
            && touched.iter().any(|&body| {
                let of = links.reach(&holds, body);
                gone.iter().any(|&n| of.get(n) == Some(&true))
            });
        if lost_some {
            undone = step + 1;
            read.clear();
            let what =
                "a step that is or may be its own removed faces or vertices of a solid of the part";
            did.insert(step, SolidEffect::Changed(what.into()));
            continue;
        }
        // else the solids are read as they were after the step and before it
        redo(&mut stream, &own, &mut holds, after);
        let mut solids_after = Vec::new();
        for &body in &touched {
            let kept = read.remove(&(step, body));
            solids_after.push(kept.unwrap_or_else(|| body_at(&mut stream, body)));
        }
        read.clear();
        if undo(&mut stream, &own, &mut holds, &history[step]).is_none() {
            return all("the history kept with the stored solid is malformed".into());
        }
        undone = step + 1;
        let mut effect = SolidEffect::NoSolidChanged;
        for (&body, after) in touched.iter().zip(solids_after) {
            let before = body_at(&mut stream, body);
            let one = match (&before, &after) {
                (Ok(b), Ok(a)) if same_records(b, a) => SolidEffect::NoSolidChanged,
                (Ok(b), Ok(a)) if outline(b) == outline(a) => SolidEffect::FacesDivided,
                (Ok(_), Ok(_)) => {
                    SolidEffect::Changed(CHANGED_SHAPE.into())
                }
                (Err(why), _) | (_, Err(why)) => SolidEffect::NotKnown(format!(
                    "a solid of the part cannot be read as it was {} a step that is or may be its own ({})",
                    if before.is_err() { "before" } else { "after" },
                    why.join(", ")
                )),
            };
            effect = worse(effect, one);
            read.insert((undone, body), before);
        }
        did.insert(step, effect);
    }
    asked
        .into_iter()
        .map(|steps| {
            Some(match steps? {
                Err(why) => SolidEffect::NotKnown(why),
                Ok(steps) => steps
                    .iter()
                    .filter_map(|i| did.get(i).cloned())
                    .fold(SolidEffect::NoStep, worse),
            })
        })
        .collect()
}

/// For every record of `stream` the records it refers to in every field but its first, the
/// attribute it carries; none for an attribute.
struct Links {
    /// Where the references of each record start in `to`, and one more for the end.
    from: Vec<usize>,
    to: Vec<usize>,
}

impl Links {
    fn of(stream: &Stream<'_>) -> Links {
        let mut links = Links {
            from: Vec::with_capacity(stream.records.len() + 1),
            to: Vec::new(),
        };
        for record in &stream.records {
            links.from.push(links.to.len());
            if record.name.ends_with("attrib") {
                continue;
            }
            let mut at = record.fields.start;
            let mut first = true;
            while at < record.fields.end {
                let Ok((v, after)) = value(stream.data, at) else {
                    break;
                };
                if let (Value::Ref(to), false) = (v, first) {
                    if to >= 0 {
                        links.to.push(to as usize);
                    }
                }
                first = false;
                at = after;
            }
        }
        links.from.push(links.to.len());
        links
    }

    /// The records that the record at the place `from` leads to, itself among them, in a
    /// model whose place n holds the record `holds[n]`. From a body these are its lumps,
    /// shells, faces, loops, edges, vertices, points, curves and surfaces: all that gives it
    /// its shape.
    fn reach(&self, holds: &[usize], from: usize) -> Vec<bool> {
        let mut found = vec![false; holds.len()];
        let mut next = vec![from];
        while let Some(n) = next.pop() {
            let Some(&record) = holds.get(n) else {
                continue;
            };
            if std::mem::replace(&mut found[n], true) {
                continue;
            }
            next.extend_from_slice(&self.to[self.from[record]..self.from[record + 1]]);
        }
        found
    }
}

/// Puts the records of `stream` back to what they were before the step `state`, and notes
/// in `holds` which record each place now holds. Gives back what the places held, for
/// putting the model after the step back ([`redo`]); `None` when the step names a record
/// outside the stream.
fn undo(
    stream: &mut Stream<'_>,
    own: &[Record],
    holds: &mut [usize],
    state: &State,
) -> Option<Vec<(usize, usize)>> {
    let mut held = Vec::new();
    for &change in state.changes.iter().rev() {
        if let (Some(before), Some(now)) = change {
            let (copy, slot) = (own.get(before)?, stream.records.get_mut(now)?);
            *slot = copy.clone();
            held.push((now, std::mem::replace(&mut holds[now], before)));
        }
    }
    Some(held)
}

/// Takes back an [`undo`].
fn redo(stream: &mut Stream<'_>, own: &[Record], holds: &mut [usize], held: Vec<(usize, usize)>) {
    for (place, record) in held.into_iter().rev() {
        stream.records[place] = own[record].clone();
        holds[place] = record;
    }
}

fn reader_of(stream: Stream<'_>, other_bodies: usize) -> Reader<'_> {
    let version = stream.version;
    Reader {
        stream,
        out: Solid {
            version,
            version_known: layouts::solid_version_known(version),
            other_bodies,
            ..Solid::default()
        },
        reasons: BTreeSet::new(),
        vertices: HashMap::new(),
        curves: HashMap::new(),
        edges: HashMap::new(),
        surfaces: HashMap::new(),
        grids: HashMap::new(),
        spans: Vec::new(),
        point_gaps: Vec::new(),
        edge_gaps: Vec::new(),
    }
}

/// The bodies at the record numbers `bodies` as the model.
fn model(stream: Stream<'_>, bodies: &[usize], other_bodies: usize) -> Result<Solid, Blocked> {
    let mut reader = reader_of(stream, other_bodies);
    for &b in bodies {
        reader.body(b);
    }
    reader.bands();
    if !reader.reasons.is_empty() {
        return Err(Blocked {
            reasons: reader.reasons.into_iter().collect(),
        });
    }
    if reader.out.solids.is_empty() {
        return Err(Blocked::one(NO_SOLID));
    }
    Ok(reader.out)
}

/// How far the straight pieces between the points `b` of an edge on `curve` may be off the
/// curve (mm): measured at their middles on a line or an ellipse; 0 on a spline, whose own
/// distance is taken from such pieces anyway ([`distance_from_curve`]).
fn band_sag(b: &[V3], curve: &Curve) -> f64 {
    if matches!(curve, Curve::Spline { .. }) {
        return 0.0;
    }
    b.windows(2)
        .map(|w| distance_from_curve(curve, mul(crate::geom::add(w[0], w[1]), 0.5)))
        .fold(0.0, f64::max)
}

/// How near the edge through the points `a` stays to the edge through the points `b` on
/// `curve` (mm; [`Solid::band`]): at each point of `a` its distance from the straight pieces
/// between the points of `b`; on a line or an ellipse no less than its distance from the
/// curve, nor less than that from the pieces less how far they may be off the curve (so that
/// a line or an arc does not count beyond its ends). Of these the largest of three in a row,
/// the smallest such: a touch at one point is no band. Infinite when no point comes within
/// `reach` (mm).
fn band_between(a: &[V3], b: &[V3], curve: &Curve, reach: f64) -> f64 {
    let sag = band_sag(b, curve);
    let exact = !matches!(curve, Curve::Spline { .. });
    let near: Vec<f64> = a
        .iter()
        .map(|&p| {
            let pieces = b
                .windows(2)
                .map(|w| segment_distance(p, w[0], w[1]))
                .fold(f64::INFINITY, f64::min);
            if pieces > reach + sag {
                f64::INFINITY
            } else if exact {
                distance_from_curve(curve, p).max(pieces - sag)
            } else {
                pieces
            }
        })
        .collect();
    near.windows(3)
        .map(|w| w[0].max(w[1]).max(w[2]))
        .fold(f64::INFINITY, f64::min)
}

/// The distance (mm) of `p` from the straight piece from `a` to `b`.
fn segment_distance(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let length = dot(ab, ab);
    let t = if length > 0.0 {
        (dot(sub(p, a), ab) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let off = sub(p, crate::geom::add(a, mul(ab, t)));
    dot(off, off).sqrt()
}

/// How far `p` lies from `curve` (exact for lines and circles, an estimate for ellipses and
/// splines).
pub fn distance_from_curve(curve: &Curve, p: V3) -> f64 {
    match curve {
        Curve::Line { origin, direction } => {
            let d = sub(p, *origin);
            let along = dot(d, *direction);
            let off = sub(d, mul(*direction, along));
            dot(off, off).sqrt()
        }
        Curve::Ellipse {
            centre,
            normal,
            major,
            radius,
            ratio,
        } => {
            let d = sub(p, *centre);
            let minor = crate::geom::cross(*normal, *major);
            let (x, y, z) = (dot(d, *major), dot(d, minor), dot(d, *normal));
            // exact for a circle; for an ellipse the residual of its equation, scaled
            let r = ((x / radius).powi(2) + (y / (radius * ratio)).powi(2)).sqrt();
            ((r - 1.0) * radius).abs().max(z.abs())
        }
        Curve::Spline { .. } => curve
            .spline_samples(64)
            .windows(2)
            .map(|pair| {
                // distance from the chord between two neighbouring samples
                let (a, ab) = (pair[0], sub(pair[1], pair[0]));
                let t = (dot(sub(p, a), ab) / dot(ab, ab).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                let d = sub(p, crate::geom::add(a, mul(ab, t)));
                dot(d, d).sqrt()
            })
            .fold(f64::INFINITY, f64::min),
    }
}

// ---- the entities of the model with every name on them (assembly constraints) -----------

/// A face of the stored solid with all the names hung on it (FORMAT.md "Names on faces" and
/// section 8, "The geometry a side refers to").
#[derive(Debug, Clone, PartialEq)]
pub struct NamedFace {
    /// (the kind of name: the first part of the attribute record's name, or the text of a
    /// general attribute record; its whole numbers in order).
    pub names: Vec<(String, Vec<i32>)>,
    /// None when the surface is of a kind that is not carried over.
    pub surface: Option<Surface>,
    /// The outward normal is the surface normal (or its opposite).
    pub forward: bool,
    /// The edges around the face, as keys of [`Named::edges`].
    pub edges: Vec<usize>,
}

/// An edge of the stored solid: its curve and its two ends, as far as they read. mm.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedEdge {
    pub curve: Option<Curve>,
    pub ends: Option<(V3, V3)>,
}

/// Every face of the current model, whatever body it belongs to, and the edges around them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Named {
    pub faces: Vec<NamedFace>,
    pub edges: HashMap<usize, NamedEdge>,
}

impl Reader<'_> {
    /// Every attribute on record `number` as (kind, its whole numbers).
    fn all_names(&self, number: usize) -> Vec<(String, Vec<i32>)> {
        let fields = |n: usize| {
            self.stream.records.get(n).map(|r| Fields {
                data: self.stream.data,
                at: r.fields.start,
                end: r.fields.end,
            })
        };
        let mut out = Vec::new();
        let mut at = fields(number).and_then(|mut f| f.reference().ok().flatten());
        let mut seen = 0;
        while let Some(a) = at {
            seen += 1;
            let (Some(record), Some(mut f)) = (self.stream.records.get(a), fields(a)) else {
                break;
            };
            if seen > self.stream.records.len() || !record.name.ends_with("attrib") {
                break;
            }
            let mut head = || -> Field<Option<usize>> {
                f.reference()?;
                f.int()?;
                let next = f.reference()?;
                f.reference()?;
                f.reference()?;
                Ok(next)
            };
            let Ok(next) = head() else { break };
            let mut kind = record
                .name
                .split('-')
                .next()
                .unwrap_or_default()
                .to_string();
            let mut numbers = Vec::new();
            let mut first = true;
            while let Ok(v) = f.next() {
                match v {
                    // a general record: its kind is its first text, a number follows it
                    Value::Text(text) if first && record.name == CUSTOM_ATTRIBUTE => {
                        kind = String::from_utf8_lossy(text).into_owned();
                        let _ = f.next();
                    }
                    Value::Int(n) => numbers.push(n),
                    _ => {}
                }
                first = false;
            }
            out.push((kind, numbers));
            at = next;
        }
        out
    }

    fn named_edge(&mut self, number: usize) -> NamedEdge {
        let tolerant = self.stream.records.get(number).map(|r| &*r.name) == Some("tedge-edge");
        let Ok(mut f) = self.fields(number, if tolerant { "tedge-edge" } else { "edge" }) else {
            return NamedEdge {
                curve: None,
                ends: None,
            };
        };
        let mut read = || -> Field<(usize, usize, Option<usize>)> {
            let start = f.reference()?.ok_or(())?;
            f.float()?;
            let end = f.reference()?.ok_or(())?;
            f.float()?;
            f.reference()?;
            Ok((start, end, f.reference()?))
        };
        let Ok((start, end, curve)) = read() else {
            return NamedEdge {
                curve: None,
                ends: None,
            };
        };
        let curve = curve
            .and_then(|c| self.curve(c).ok())
            .map(|i| self.out.curves[i].clone());
        let ends = match (self.vertex(start), self.vertex(end)) {
            (Ok(a), Ok(b)) => Some((self.out.points[a], self.out.points[b])),
            _ => None,
        };
        NamedEdge { curve, ends }
    }
}

/// The faces and edges of the current model of `node` (split as `parsed`) by their names.
/// It asks nothing of the bodies: a face is given as far as it reads, also in a part whose
/// solid as a whole is [`Blocked`].
pub fn named(parsed: &Parsed, node: &[u8]) -> Named {
    let mut reader = reader_of(parsed.stream(node), 0);
    let mut out = Named::default();
    let limit = reader.stream.records.len();
    for number in 0..limit {
        if reader.stream.records[number].name != "face" {
            continue;
        }
        let Ok(mut f) = reader.fields(number, "face") else {
            continue;
        };
        let mut read = || -> Field<(Option<usize>, Option<usize>, bool)> {
            f.reference()?;
            let first_loop = f.reference()?;
            f.reference()?;
            f.reference()?;
            Ok((first_loop, f.reference()?, f.flag()?))
        };
        let Ok((first_loop, surface, reversed)) = read() else {
            continue;
        };
        let surface = surface
            .and_then(|s| reader.surface(s).ok())
            .map(|i| reader.out.surfaces[i].clone());
        let mut edges = Vec::new();
        let mut at = first_loop;
        let mut loops = 0;
        while let Some(l) = at {
            loops += 1;
            let Ok(mut f) = reader.fields(l, "loop") else {
                break;
            };
            let (Ok(next), Ok(Some(first))) = (f.reference(), f.reference()) else {
                break;
            };
            let mut coedge = first;
            for _ in 0..=limit {
                let Ok(c) = reader.coedge(coedge) else { break };
                if !edges.contains(&c.edge) {
                    edges.push(c.edge);
                }
                coedge = c.next;
                if coedge == first {
                    break;
                }
            }
            at = next.filter(|_| loops <= limit);
        }
        for &e in &edges {
            if !out.edges.contains_key(&e) {
                let edge = reader.named_edge(e);
                out.edges.insert(e, edge);
            }
        }
        out.faces.push(NamedFace {
            names: reader.all_names(number),
            surface,
            forward: !reversed,
            edges,
        });
    }
    out
}

/// For the tests on Inventor fixtures: the identifiers of the part's solid bodies, by
/// Inventor's own reading of the descriptors given as their bytes.
#[cfg(test)]
fn solid_ids<'a>(descriptors: impl Iterator<Item = &'a [u8]>) -> Result<Vec<i32>, Blocked> {
    inventor_core::brep::solid_ids(descriptors).map_err(|b| Blocked { reasons: b.reasons })
}

/// For the tests: the stored solid of the Inventor part in `data`.
#[cfg(test)]
fn stored_solid(data: &[u8]) -> Result<Solid, Blocked> {
    let file = inventor_core::container::PartFile::open(data, None)
        .map_err(|e| Blocked::one(e.to_string()))?;
    let nodes = file
        .segment(inventor_core::SOLID_SEGMENT)
        .map_err(|e| Blocked::one(e.to_string()))?
        .ok_or_else(|| Blocked::one("no solid segment"))?;
    let node = nodes
        .iter()
        .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
        .ok_or_else(|| Blocked::one("no solid node"))?;
    let descriptors = nodes
        .iter()
        .filter(|n| n.type_id == inventor_core::brep::BODY_NODE)
        .map(|n| n.data.as_slice());
    read(&node.data, &solid_ids(descriptors)?)
}

#[cfg(test)]
mod named_tests {
    use super::*;

    #[test]
    fn every_face_of_a_fixture_comes_with_its_names_and_edges() {
        let path = format!(
            "{}/../../tests/fixtures/seitenteil.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let file = inventor_core::container::PartFile::open(&data, None).unwrap();
        let nodes = file.segment(inventor_core::SOLID_SEGMENT).unwrap().unwrap();
        let node = nodes
            .iter()
            .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
            .unwrap();
        let named = named(&Parsed::of(&node.data).unwrap(), &node.data);
        // as the solid itself: 21 faces, 57 edges
        assert_eq!((named.faces.len(), named.edges.len()), (21, 57));
        assert!(named
            .faces
            .iter()
            .all(|f| f.surface.is_some() && !f.edges.is_empty()));
        assert!(named
            .edges
            .values()
            .all(|e| e.curve.is_some() && e.ends.is_some()));
        // every edge lies between two faces
        for e in named.edges.keys() {
            assert_eq!(
                named.faces.iter().filter(|f| f.edges.contains(e)).count(),
                2
            );
        }
        // a name made from a sketch entity: its numbers start with a version, the count of makers, the makers
        let made: Vec<&Vec<i32>> = named
            .faces
            .iter()
            .flat_map(|f| &f.names)
            .filter(|(kind, _)| kind.contains("GEN") || kind.contains("Generated"))
            .map(|(_, n)| n)
            .collect();
        assert!(!made.is_empty());
        assert!(made
            .iter()
            .all(|n| n.len() >= 7 && n[1] >= 1 && n.len() >= 2 + 2 * n[1] as usize + 3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_stream_is_narrowed_value_by_value() {
        let mut wide = MAGIC_WIDE.to_vec();
        for n in [23000i64, 0, 31, 2] {
            wide.extend_from_slice(&n.to_le_bytes());
        }
        wide.extend_from_slice(&[0x07, 2, b'h', b'i', 0x06]);
        wide.extend_from_slice(&10f64.to_le_bytes());
        wide.extend_from_slice(&[0x0d, 4, b'b', b'o', b'd', b'y', 0x0c]);
        wide.extend_from_slice(&(-1i64).to_le_bytes());
        wide.extend_from_slice(&[0x09, 3, 0, 0, 0, b'#', b'T', b'S']);
        wide.push(0x04);
        wide.extend_from_slice(&7i64.to_le_bytes());
        wide.push(0x11);
        let mut narrow = MAGIC.to_vec();
        for n in [23000i32, 0, 31, 2] {
            narrow.extend_from_slice(&n.to_le_bytes());
        }
        narrow.extend_from_slice(&[0x07, 2, b'h', b'i', 0x06]);
        narrow.extend_from_slice(&10f64.to_le_bytes());
        narrow.extend_from_slice(&[0x0d, 4, b'b', b'o', b'd', b'y', 0x0c]);
        narrow.extend_from_slice(&(-1i32).to_le_bytes());
        narrow.extend_from_slice(&[0x09, 3, 0, 0, 0, b'#', b'T', b'S']);
        narrow.push(0x04);
        narrow.extend_from_slice(&7i32.to_le_bytes());
        narrow.push(0x11);
        assert_eq!(narrowed(&wide).unwrap(), narrow);
        // the tag 09 is a text with its length in four bytes
        let at = narrow.len() - 14;
        assert_eq!(value(&narrow, at), Ok((Value::Text(b"#TS"), at + 8)));
        // a number that does not fit, a tag outside the table, a narrow stream
        let mut large = wide.clone();
        let at = large.len() - 9;
        large[at + 7] = 1;
        assert!(narrowed(&large).is_err());
        let mut unknown = wide.clone();
        unknown.push(0x55);
        assert!(narrowed(&unknown).is_err());
        assert!(narrowed(&narrow).is_err());
    }

    #[test]
    fn outer_shell_contains_the_others_with_room() {
        let b = |lo: f64, hi: f64| Some([[lo; 3], [hi; 3]]);
        assert!(strictly_inside(b(3.0, 7.0), b(0.0, 10.0)));
        assert!(!strictly_inside(b(0.0, 7.0), b(0.0, 10.0)));
        assert!(!strictly_inside(b(0.0, 10.0), b(3.0, 7.0)));
        assert!(!strictly_inside(None, b(0.0, 10.0)));
        assert!(!strictly_inside(b(3.0, 7.0), None));
    }

    fn fixture(name: &str) -> Solid {
        let path = format!(
            "{}/../../tests/fixtures/{name}.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        stored_solid(&data).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The edges that carried an edge id just before the feature with that `index` of a
    /// fixture.
    fn given_edges(name: &str, feature: u32) -> Result<Vec<GivenEdge>, Blocked> {
        let path = format!(
            "{}/../../tests/fixtures/{name}.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let file = inventor_core::container::PartFile::open(&data, None).unwrap();
        let nodes = file.segment(inventor_core::SOLID_SEGMENT).unwrap().unwrap();
        let node = nodes
            .iter()
            .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
            .unwrap();
        read_given_edges(&node.data, feature)
    }

    #[test]
    fn edges_of_a_fillet_are_read_from_the_body_before_it() {
        // seitenteil: Rundung2 (index 212) rounds the edge with id 526, key 69: a corner of
        // the 20 mm plate, so its middle is at z = 10
        let edges = given_edges("seitenteil", 212).unwrap();
        let own: Vec<&GivenEdge> = edges.iter().filter(|e| e.id == 526).collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].key, 69);
        assert!(own[0].worked);
        let at = own[0].at;
        assert!((at[0] - 223.262995077).abs() < 1e-6, "{at:?}");
        assert!((at[1] - 63.880309491).abs() < 1e-6, "{at:?}");
        assert!((at[2] - 10.0).abs() < 1e-9, "{at:?}");
        // Rundung4 (index 375): three edges, each removed by its step
        let edges = given_edges("seitenteil", 375).unwrap();
        for id in [492, 494, 496] {
            let own: Vec<&GivenEdge> = edges.iter().filter(|e| e.id == id).collect();
            assert_eq!(own.len(), 1, "id {id}");
            assert!(own[0].worked, "id {id}");
        }
        // an extrude gives no face a blend name: it has no such step
        assert!(given_edges("seitenteil", 91).is_err());
    }

    #[test]
    fn edges_a_sketch_projects_are_read_from_the_body_at_its_place() {
        let edges_before = |feature: Option<u32>| {
            let path = format!(
                "{}/../../tests/fixtures/bar.ipt",
                env!("CARGO_MANIFEST_DIR")
            );
            let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            let file = inventor_core::container::PartFile::open(&data, None).unwrap();
            let nodes = file.segment(inventor_core::SOLID_SEGMENT).unwrap().unwrap();
            let node = nodes
                .iter()
                .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
                .unwrap();
            read_edges_before(&node.data, feature)
        };
        // bar: Sketch9 projects an arc from the edge with id 5353, key 16771; Hole2 (index
        // 4336) uses the sketch. Just before the hole the id stands on one arc of radius
        // 35 mm about the hole's centre, on the lower side of the 30 mm plate.
        let edges = edges_before(Some(4336)).unwrap();
        let own: Vec<&IdEdge> = edges.iter().filter(|e| e.id == 5353).collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].key, 16771);
        let Curve::Ellipse {
            centre,
            radius,
            ratio,
            ..
        } = &own[0].curve
        else {
            panic!("{:?}", own[0].curve);
        };
        assert!((radius - 35.0).abs() < 1e-9 && (ratio - 1.0).abs() < 1e-12);
        assert!((centre[0] + 250.0).abs() < 1e-6, "{centre:?}");
        assert!((centre[2] + 15.0).abs() < 1e-9, "{centre:?}");
        assert!((own[0].middle[2] + 15.0).abs() < 1e-9);
        // a later feature takes that edge away: the final model has no edge for the id
        let last = edges_before(None).unwrap();
        assert!(last.iter().all(|e| e.id != 5353));
        // a feature the history has no step for
        assert!(edges_before(Some(1)).is_err());
    }

    /// The body of a fixture as it was after the step of the history that made it.
    fn as_made(name: &str) -> Result<Solid, Blocked> {
        let path = format!(
            "{}/../../tests/fixtures/{name}.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let file = inventor_core::container::PartFile::open(&data, None).unwrap();
        let nodes = file.segment(inventor_core::SOLID_SEGMENT).unwrap().unwrap();
        let node = nodes
            .iter()
            .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
            .unwrap();
        let ids = solid_ids(
            nodes
                .iter()
                .filter(|n| n.type_id == inventor_core::brep::BODY_NODE)
                .map(|n| n.data.as_slice()),
        )
        .unwrap();
        // the history reaches back to a model with nothing in it, one line of steps
        let (stream, history) = records_and_history(&node.data).unwrap();
        assert!(history.len() > 1, "{name}: steps");
        assert!(
            history.last().unwrap().changes.is_empty(),
            "{name}: first step"
        );
        let made: usize = history
            .iter()
            .flat_map(|s| &s.changes)
            .filter(|c| c.0.is_none())
            .count();
        assert!(
            made > 0 && made < stream.records.len(),
            "{name}: records made"
        );
        assert!(read_as_made(&node.data, -77).is_err());
        read_as_made(&node.data, ids[0])
    }

    /// The fixtures start with an extrude: what the history holds as the body when it was
    /// made is that first feature alone, a closed body with fewer faces than the final one.
    #[test]
    fn body_as_it_was_made() {
        for name in ["seitenteil", "verbinder", "bar"] {
            let first = as_made(name).unwrap_or_else(|e| panic!("{name}: {:?}", e.reasons));
            let last = fixture(name);
            check_closed(&first);
            assert!(!first.faces.is_empty(), "{name}");
            assert!(first.faces.len() <= last.faces.len(), "{name}");
        }
    }

    /// Every edge is used once in each direction, its ends lie on its curve, loops close.
    fn check_closed(s: &Solid) {
        let mut uses = vec![[0usize; 2]; s.edges.len()];
        for face in &s.faces {
            for l in &face.loops {
                let Loop::Edges(edges) = l else { continue };
                let ends = |&(e, along): &(usize, bool)| {
                    let edge = &s.edges[e];
                    if along {
                        (edge.start, edge.end)
                    } else {
                        (edge.end, edge.start)
                    }
                };
                for (i, use_) in edges.iter().enumerate() {
                    uses[use_.0][use_.1 as usize] += 1;
                    let next = &edges[(i + 1) % edges.len()];
                    assert_eq!(ends(use_).1, ends(next).0, "loop is not connected");
                }
            }
        }
        assert!(uses.iter().all(|u| *u == [1, 1]));
        for edge in &s.edges {
            for v in [edge.start, edge.end] {
                let d = distance_from_curve(&s.curves[edge.curve], s.points[v]);
                assert!(d < 1e-6, "vertex {d} mm off its curve");
            }
        }
    }

    fn near_box(s: &Solid, min: V3, max: V3) {
        let b = s.vertex_box().expect("vertices");
        assert!(
            crate::geom::near(b[0], min, 1e-6) && crate::geom::near(b[1], max, 1e-6),
            "{b:?}"
        );
    }

    #[test]
    fn seitenteil() {
        let s = fixture("seitenteil");
        assert_eq!(
            (s.version, s.version_known, s.other_bodies),
            (22900, true, 0)
        );
        assert_eq!(
            (s.solids.len(), s.faces.len(), s.edges.len(), s.points.len()),
            (1, 21, 57, 38)
        );
        let planes = s
            .surfaces
            .iter()
            .filter(|x| matches!(x, Surface::Plane { .. }))
            .count();
        assert_eq!((planes, s.surfaces.len()), (13, 21));
        // two faces have a hole
        let loops: usize = s.faces.iter().map(|f| f.loops.len()).sum();
        assert_eq!(loops, 23);
        check_closed(&s);
        let b = s.vertex_box().unwrap();
        assert_eq!((b[0][2], b[1][2]), (0.0, 20.0));
    }

    #[test]
    fn verbinder() {
        let s = fixture("verbinder");
        assert_eq!(
            (s.solids.len(), s.faces.len(), s.edges.len(), s.points.len()),
            (1, 20, 54, 36)
        );
        check_closed(&s);
        near_box(&s, [-20.0, -20.0, -165.0], [20.0, 20.0, 165.0]);
        // the rounded edges are cylinders of radius 20
        let cylinders: Vec<_> = s
            .surfaces
            .iter()
            .filter_map(|x| match x {
                Surface::Cone {
                    radius,
                    sine,
                    cosine,
                    ..
                } => Some((*radius, *sine, *cosine)),
                _ => None,
            })
            .collect();
        assert_eq!(cylinders.len(), 4);
        assert!(cylinders
            .iter()
            .all(|&(r, s, c)| (r - 20.0).abs() < 1e-9 && s == 0.0 && c.abs() == 1.0));
    }

    #[test]
    fn block() {
        let s = fixture("verbinder copy");
        assert_eq!(
            (s.solids.len(), s.faces.len(), s.edges.len(), s.points.len()),
            (1, 6, 12, 8)
        );
        check_closed(&s);
        near_box(&s, [-25.0, -10.0, -150.0], [25.0, 10.0, 150.0]);
        // a box: the volume follows from the faces alone (divergence theorem)
        let mut volume = 0.0;
        for f in &s.faces {
            let Surface::Plane { origin, normal, .. } = s.surfaces[f.surface] else {
                panic!("not a plane")
            };
            let Loop::Edges(edges) = &f.loops[0] else {
                panic!("vertex loop")
            };
            let corner = |&(e, along): &(usize, bool)| {
                s.points[if along {
                    s.edges[e].start
                } else {
                    s.edges[e].end
                }]
            };
            let mut area = [0.0; 3];
            for (i, e) in edges.iter().enumerate() {
                let (a, b) = (corner(e), corner(&edges[(i + 1) % edges.len()]));
                area = crate::geom::add(area, crate::geom::cross(a, b));
            }
            let outward = if f.forward { normal } else { mul(normal, -1.0) };
            // loops run counter-clockwise about the outward normal
            assert!(dot(area, outward) > 0.0);
            volume += dot(origin, outward) * dot(area, outward) / 2.0 / 3.0;
        }
        assert!((volume - 300000.0).abs() < 1e-6, "{volume}");
    }

    /// The owner's bar: a bent round bar, most of its faces lie on tori.
    #[test]
    fn bar() {
        let s = fixture("bar");
        assert_eq!(
            (s.solids.len(), s.faces.len(), s.edges.len(), s.points.len()),
            (1, 42, 110, 76)
        );
        check_closed(&s);
        let mut tori = 0;
        for surface in &s.surfaces {
            if let Surface::Torus {
                axis, major, minor, ..
            } = surface
            {
                tori += 1;
                // rings only (tube thinner than the ring), bent in the plane z = 0
                assert!(*major > *minor && *minor > 0.0);
                assert!(axis[2].abs() > 1.0 - 1e-9);
            }
        }
        assert_eq!(tori, 32);
        // every vertex of a face on a torus lies on it
        for face in &s.faces {
            let Surface::Torus {
                centre,
                axis,
                major,
                minor,
                ..
            } = s.surfaces[face.surface]
            else {
                continue;
            };
            for l in &face.loops {
                let Loop::Edges(edges) = l else { continue };
                for &(e, _) in edges {
                    let d = sub(s.points[s.edges[e].start], centre);
                    let h = dot(d, axis);
                    let rho = dot(d, d) - h * h;
                    let off = ((rho.max(0.0).sqrt() - major).powi(2) + h * h).sqrt() - minor;
                    assert!(off.abs() < 1e-6, "vertex {off} mm off its torus");
                }
            }
        }
    }

    fn float(out: &mut Vec<u8>, v: f64) {
        out.push(0x06);
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn triple(out: &mut Vec<u8>, v: V3) {
        out.push(0x14);
        for x in v {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }

    /// A one-face body on `surface`; the face has no loop.
    fn on_surface(name: &'static [&'static str], surface: Vec<u8>) -> Vec<String> {
        let records: Vec<(&[&str], Vec<u8>)> = vec![
            (&["asmheader"], vec![]),
            (&["body"], fields(&[2, -1, -1], &[])),
            (&["lump"], fields(&[-1, 3, 1], &[])),
            (&["shell"], fields(&[-1, -1, 4, -1, 2], &[])),
            (&["face"], fields(&[-1, -1, 3, -1, 5], &[0x0b, 0x0b])),
            (name, surface),
        ];
        // read: no reason, one face without loops
        match read(&stream(&records), &[7]) {
            Ok(solid) => {
                assert_eq!(solid.faces.len(), 1);
                assert!(solid.faces[0].loops.is_empty());
                Vec::new()
            }
            Err(blocked) => blocked.reasons,
        }
    }

    #[test]
    fn sphere_and_torus_records() {
        // a whole ball or ring in one face is read; a whole apple or lemon of a torus whose
        // tube crosses its axis is refused (SolidCraft refuses that face without bounds)
        let whole: [&str; 0] = [];
        let unbounded = ["face without edge loop"];
        let sphere = |radius: f64, pole: V3| {
            let mut f = Vec::new();
            triple(&mut f, [1.0, 2.0, 3.0]);
            float(&mut f, radius);
            triple(&mut f, [1.0, 0.0, 0.0]);
            triple(&mut f, pole);
            f.extend_from_slice(&[0x0b; 5]);
            on_surface(&["sphere", "surface"], f)
        };
        assert_eq!(sphere(-2.5, [0.0, 0.0, 1.0]), whole);
        assert_eq!(sphere(2.5, [1.0, 0.0, 0.0]), ["malformed sphere-surface"]);
        let torus = |major: f64, minor: f64| {
            let mut f = Vec::new();
            triple(&mut f, [0.0; 3]);
            triple(&mut f, [0.0, 0.0, 1.0]);
            float(&mut f, major);
            float(&mut f, minor);
            triple(&mut f, [1.0, 0.0, 0.0]);
            // bounded in one direction
            f.extend_from_slice(&[0x0b, 0x0a]);
            float(&mut f, -1.5);
            f.push(0x0a);
            float(&mut f, 1.5);
            f.extend_from_slice(&[0x0b, 0x0b]);
            on_surface(&["torus", "surface"], f)
        };
        assert_eq!(torus(5.0, -1.0), whole);
        assert_eq!(torus(1.0, 3.0), unbounded);
        assert_eq!(torus(-1.0, 3.0), unbounded);
        // an inner part needs a tube that crosses the axis
        assert_eq!(torus(-3.0, 1.0), ["malformed torus-surface"]);
    }

    fn int(out: &mut Vec<u8>, tag: u8, v: i32) {
        out.push(tag);
        out.extend_from_slice(&v.to_le_bytes());
    }

    /// The fields of a curve definition from its spline on: knots 0 and 1, then the points.
    fn spline_bytes(kind: &str, degree: i32, points: &[&[f64]]) -> Vec<u8> {
        let mut f = Vec::new();
        text(&mut f, 0x0d, kind);
        int(&mut f, 0x04, degree);
        int(&mut f, 0x15, 0);
        int(&mut f, 0x04, 2);
        for knot in [0.0, 1.0] {
            float(&mut f, knot);
            int(&mut f, 0x04, degree);
        }
        for x in points.iter().flat_map(|p| p.iter()) {
            float(&mut f, *x);
        }
        float(&mut f, 0.0002);
        f
    }

    fn read_spline(bytes: &[u8]) -> Field<Curve> {
        let mut f = Fields {
            data: bytes,
            at: 0,
            end: bytes.len(),
        };
        f.spline()
    }

    #[test]
    fn spline_curves() {
        // a parabola through (0,0), (1,1), (2,0) cm
        let bytes = spline_bytes(
            "nubs",
            2,
            &[&[0.0, 0.0, 0.0], &[1.0, 2.0, 0.0], &[2.0, 0.0, 0.0]],
        );
        let curve = read_spline(&bytes).unwrap();
        let Curve::Spline {
            degree,
            knots,
            multiplicities,
            points,
            weights,
            closed,
            tolerance,
        } = &curve
        else {
            panic!("not a spline")
        };
        assert_eq!(
            (*degree, knots.as_slice(), *closed),
            (2, &[0.0, 1.0][..], false)
        );
        assert_eq!(multiplicities, &[3, 3]);
        assert_eq!(points[1], [10.0, 20.0, 0.0]);
        assert!(weights.is_none() && (*tolerance - 0.002).abs() < 1e-15);
        let at = |c: &Curve, t: f64| c.spline_point(t).unwrap();
        assert!(crate::geom::near(at(&curve, 0.5), [10.0, 10.0, 0.0], 1e-12));
        assert!(crate::geom::near(at(&curve, 0.25), [5.0, 7.5, 0.0], 1e-12));
        assert!(distance_from_curve(&curve, [10.0, 10.0, 0.0]) < 1e-9);
        assert!((distance_from_curve(&curve, [10.0, 12.0, 3.0]) - 13f64.sqrt()).abs() < 1e-3);
        // run the other way: point(t) is the old point(−t)
        let back = reverse(curve.clone());
        assert!(crate::geom::near(at(&back, -0.25), [5.0, 7.5, 0.0], 1e-12));
        assert!(crate::geom::near(at(&back, -1.0), [20.0, 0.0, 0.0], 1e-12));
        // a quarter circle of radius 1 cm: the weight is stored beside the point itself
        let w = 0.5f64.sqrt();
        let bytes = spline_bytes(
            "nurbs",
            2,
            &[
                &[1.0, 0.0, 0.0, 1.0],
                &[1.0, 1.0, 0.0, w],
                &[0.0, 1.0, 0.0, 1.0],
            ],
        );
        let arc = read_spline(&bytes).unwrap();
        for t in [0.0, 0.3, 0.5, 1.0] {
            let p = at(&arc, t);
            assert!((dot(p, p).sqrt() - 10.0).abs() < 1e-12);
        }
        // too few values, and something that is no spline
        assert!(read_spline(&bytes[..bytes.len() - 9]).is_err());
        let mut other = Vec::new();
        text(&mut other, 0x0d, "nullbs");
        assert!(read_spline(&other).is_err());
    }

    fn text(out: &mut Vec<u8>, tag: u8, s: &str) {
        out.extend_from_slice(&[tag, s.len() as u8]);
        out.extend_from_slice(s.as_bytes());
    }

    fn refs(out: &mut Vec<u8>, numbers: &[i32]) {
        for n in numbers {
            out.push(0x0c);
            out.extend_from_slice(&n.to_le_bytes());
        }
    }

    /// A stream with the given records (name parts, field bytes after the common fields).
    fn stream(records: &[(&[&str], Vec<u8>)]) -> Vec<u8> {
        stream_of(records, MAGIC, 22900, "ASM")
    }

    /// [`stream`] under the text `magic` with the version `version`, its history marker
    /// saying `word`.
    fn stream_of(
        records: &[(&[&str], Vec<u8>)],
        magic: &[u8],
        version: u32,
        word: &str,
    ) -> Vec<u8> {
        let mut out = vec![0; 14];
        out.extend_from_slice(magic);
        for v in [version, 0, 2, 3] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for s in ["Inventor", "ASM", "date"] {
            text(&mut out, 0x07, s);
        }
        for v in [10.0f64, 1e-6, 1e-10] {
            out.push(0x06);
            out.extend_from_slice(&v.to_le_bytes());
        }
        for (name, fields) in records {
            let (last, first) = name.split_last().unwrap();
            for part in first {
                text(&mut out, 0x0e, part);
            }
            text(&mut out, 0x0d, last);
            // the identifier 7 for every record: only that of a body matters
            out.extend_from_slice(&[0x0c, 0xff, 0xff, 0xff, 0xff, 0x04, 7, 0, 0, 0]);
            refs(&mut out, &[-1]);
            out.extend_from_slice(fields);
            out.push(0x11);
        }
        for part in ["Begin", "of", word, "History"] {
            text(&mut out, 0x0e, part);
        }
        text(&mut out, 0x0d, "Data");
        out
    }

    /// The stream of the releases 2008 to 2013 (FORMAT.md "The stream of releases 2008 to
    /// 2013"): another text, `ACIS` in the marker, and up to 2012 (version 21700) a coedge
    /// without the number before its pcurve. The same box comes out of each form, and a
    /// coedge of the other form is malformed in each.
    #[test]
    fn old_stream_reads_as_the_new_one() {
        let new = touching_boxes(&[[0.0; 3]], [0, 1, 2, 3]);
        // without the s32 (5 bytes) in front of the last reference (5 bytes)
        let old: Vec<_> = new
            .iter()
            .map(|(name, fields)| {
                let mut fields = fields.clone();
                if *name == ["coedge"] {
                    let at = fields.len() - 10;
                    assert_eq!(fields[at], 0x04);
                    fields.drain(at..at + 5);
                }
                (*name, fields)
            })
            .collect();
        let expected = read(&stream(&new), &[7]).unwrap();
        assert_eq!(expected.faces.len(), 6);
        let step = |s: &Solid| crate::step::write(s, "box");
        for version in [21300, 21600, 21700] {
            let solid = read(&stream_of(&old, MAGIC_OLD, version, "ACIS"), &[7]).unwrap();
            assert_eq!(solid.version, version);
            assert_eq!(step(&solid), step(&expected));
            let numbered = read(&stream_of(&new, MAGIC_OLD, version, "ACIS"), &[7]).unwrap_err();
            assert_eq!(numbered.reasons, ["malformed coedge"]);
        }
        // 2013: the old text, the coedge of the later releases
        let solid = read(&stream_of(&new, MAGIC_OLD, 21800, "ACIS"), &[7]).unwrap();
        assert_eq!(step(&solid), step(&expected));
        for version in [21800, 21900] {
            let bare = read(&stream_of(&old, MAGIC_OLD, version, "ACIS"), &[7]).unwrap_err();
            assert_eq!(bare.reasons, ["malformed coedge"]);
        }
        // the history behind the model is found under the old marker names too
        let mut node = stream_of(&old, MAGIC_OLD, 21700, "ACIS");
        text(&mut node, 0x0d, "history_stream");
        for _ in 0..4 {
            int(&mut node, 0x04, 0);
        }
        refs(&mut node, &[-1; 4]);
        node.push(0x11);
        for part in ["End", "of", "ACIS", "History"] {
            text(&mut node, 0x0e, part);
        }
        text(&mut node, 0x0d, "Section");
        for part in ["End", "of", "ACIS"] {
            text(&mut node, 0x0e, part);
        }
        text(&mut node, 0x0d, "data");
        let (stream, history) = records_and_history(&node).ok().unwrap();
        assert_eq!(stream.records.len(), old.len());
        assert!(history.is_empty());
    }

    fn fields(numbers: &[i32], rest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        refs(&mut out, numbers);
        out.extend_from_slice(rest);
        out
    }

    fn reasons(records: &[(&[&str], Vec<u8>)]) -> Vec<String> {
        read(&stream(records), &[7]).unwrap_err().reasons
    }

    #[test]
    fn undecoded_surface_blocks_the_part() {
        let records: Vec<(&[&str], Vec<u8>)> = vec![
            (&["asmheader"], vec![]),
            (&["body"], fields(&[2, -1, -1], &[])),
            (&["lump"], fields(&[-1, 3, 1], &[])),
            (&["shell"], fields(&[-1, -1, 4, -1, 2], &[])),
            (&["face"], fields(&[-1, -1, 3, -1, 5], &[0x0b, 0x0b])),
            (&["mesh", "surface"], vec![]),
        ];
        assert_eq!(reasons(&records), ["mesh-surface"]);
    }

    /// A quarter of a cylinder of radius 2 cm about z, 3 cm high, as the fields of a net:
    /// rational of degree 2 around (u), degree 1 along z (v).
    fn quarter_cylinder() -> Vec<u8> {
        let mut f = Vec::new();
        int(&mut f, 0x15, 0);
        text(&mut f, 0x0d, "nurbs");
        int(&mut f, 0x04, 2);
        int(&mut f, 0x04, 1);
        text(&mut f, 0x0d, "u");
        for _ in 0..4 {
            int(&mut f, 0x15, 0);
        }
        int(&mut f, 0x04, 2);
        int(&mut f, 0x04, 2);
        for (knot, m) in [(0.0, 2), (1.0, 2), (0.0, 1), (3.0, 1)] {
            float(&mut f, knot);
            int(&mut f, 0x04, m);
        }
        let half = 0.5f64.sqrt();
        for z in [0.0, 3.0] {
            for (x, y, w) in [(2.0, 0.0, 1.0), (2.0, 2.0, half), (0.0, 2.0, 1.0)] {
                for value in [x, y, z, w] {
                    float(&mut f, value);
                }
            }
        }
        // the fit tolerance, then what follows the net
        float(&mut f, 1e-4);
        for _ in 0..6 {
            int(&mut f, 0x04, 0);
        }
        f
    }

    /// The fields of a `spline-surface` with `sense` forward: definition `kind` holding `inside`.
    fn spline_record(kind: &str, inside: &[u8]) -> Vec<u8> {
        let mut f = vec![0x0b, 0x0f];
        text(&mut f, 0x0d, kind);
        int(&mut f, 0x04, 21201);
        f.extend_from_slice(inside);
        f.push(0x10);
        f.extend_from_slice(&[0x0b; 4]);
        f
    }

    /// Record 1 of a stream with `fields` as a spline surface, read as a surface.
    fn spline(fields: Vec<u8>) -> Result<Surface, Vec<String>> {
        let records: Vec<(&[&str], Vec<u8>)> =
            vec![(&["asmheader"], vec![]), (&["spline", "surface"], fields)];
        let node = stream(&records);
        let mut reader = Reader {
            stream: super::records(&node).unwrap(),
            out: Solid::default(),
            reasons: BTreeSet::new(),
            vertices: HashMap::new(),
            curves: HashMap::new(),
            edges: HashMap::new(),
            surfaces: HashMap::new(),
            grids: HashMap::new(),
            spans: Vec::new(),
            point_gaps: Vec::new(),
            edge_gaps: Vec::new(),
        };
        match reader.surface(1) {
            Ok(index) => Ok(reader.out.surfaces[index].clone()),
            Err(Stop) => Err(reader.reasons.into_iter().collect()),
        }
    }

    #[test]
    fn elliptical_cones() {
        // a cone-surface with the given ratio and sine, on a face without loops
        let cone = |ratio: f64, sine: f64| {
            let mut f = Vec::new();
            triple(&mut f, [0.0; 3]);
            triple(&mut f, [0.0, 0.0, 1.0]);
            triple(&mut f, [2.0, 0.0, 0.0]);
            float(&mut f, ratio);
            f.extend_from_slice(&[0x0b, 0x0b]);
            float(&mut f, sine);
            float(&mut f, (1.0 - sine * sine).sqrt());
            float(&mut f, 2.0);
            f.extend_from_slice(&[0x0b; 5]);
            on_surface(&["cone", "surface"], f)
        };
        // read: only the missing loop is in the way (an elliptical cone is written as a net)
        assert_eq!(cone(1.0, 0.0), ["face without edge loop"]);
        assert_eq!(cone(0.5, 0.0), ["face without edge loop"]);
        assert_eq!(cone(1.0, 0.6), ["face without edge loop"]);
        assert_eq!(cone(0.5, 0.6), ["face without edge loop"]);
        assert_eq!(cone(-0.5, 0.0), ["malformed cone-surface"]);
    }

    #[test]
    fn tolerant_records_read_as_plain_ones() {
        let read_one = |name: &'static [&'static str], fields: Vec<u8>| {
            let records: Vec<(&[&str], Vec<u8>)> = vec![
                (&["asmheader"], vec![]),
                (name, fields),
                (&["point"], {
                    let mut f = Vec::new();
                    triple(&mut f, [1.0, 2.0, 3.0]);
                    f
                }),
            ];
            let node = stream(&records);
            let mut reader = Reader {
                stream: super::records(&node).unwrap(),
                out: Solid::default(),
                reasons: BTreeSet::new(),
                vertices: HashMap::new(),
                curves: HashMap::new(),
                edges: HashMap::new(),
                surfaces: HashMap::new(),
                grids: HashMap::new(),
                spans: Vec::new(),
                point_gaps: Vec::new(),
                edge_gaps: Vec::new(),
            };
            let vertex = reader.vertex(1).is_ok();
            let coedge = reader.coedge(1).ok().map(|c| (c.next, c.edge, c.reversed));
            (vertex, coedge, reader.out)
        };
        // a tolerant vertex: -1, the tolerance twice (cm), in newer files a 0
        for newer in [false, true] {
            let mut f = fields(&[-1], &[]);
            int(&mut f, 0x04, 1);
            refs(&mut f, &[2]);
            for v in [-1.0, 3e-5, 3e-5] {
                float(&mut f, v);
            }
            if newer {
                int(&mut f, 0x04, 0);
            }
            let (vertex, _, out) = read_one(&["tvertex", "vertex"], f);
            assert!(vertex);
            assert_eq!(out.points, [[10.0, 20.0, 30.0]]);
            assert!((out.gap - 3e-4).abs() < 1e-18);
        }
        // a tolerant coedge: range, reference, number, then a curve of its own
        let mut f = fields(&[5, 6, 7, 8], &[0x0a]);
        refs(&mut f, &[9]);
        int(&mut f, 0x04, 0);
        refs(&mut f, &[10]);
        float(&mut f, 0.0);
        float(&mut f, 1.0);
        refs(&mut f, &[11]);
        int(&mut f, 0x04, 0);
        text(&mut f, 0x0d, "null_curve");
        let (_, coedge, _) = read_one(&["tcoedge", "coedge"], f);
        assert_eq!(coedge, Some((5, 8, true)));
    }

    /// docs/inventor/MAPPING.md "Border of a spline surface beside its faces": a surface
    /// written further is the same surface where it was, and the same polynomial beyond.
    #[test]
    fn a_longer_surface_is_the_same_surface() {
        let net = ruled_between_arcs();
        let longer = net.longer([[0.1, 0.2], [0.05, 0.3]]).unwrap();
        assert_eq!(longer.knots, [vec![-0.1, 1.2], vec![-0.05, 0.5, 1.3]]);
        assert_eq!(longer.multiplicities, net.multiplicities);
        let (old, new) = (net.grid().unwrap(), longer.grid().unwrap());
        for i in 0..=10 {
            for j in 0..=20 {
                let (u, v) = (0.1 * i as f64, 0.05 * j as f64);
                let (a, b) = (net.point(&old, u, v), longer.point(&new, u, v));
                for k in 0..3 {
                    assert!(crate::geom::near(a[k], b[k], 1e-12), "{u} {v}: {a:?} {b:?}");
                }
            }
        }
        // beyond the old border: the rulings go on straight
        let [p, _, _] = longer.point(&new, 1.2, 0.25);
        let (a, b) = (net.point(&old, 0.0, 0.25)[0], net.point(&old, 1.0, 0.25)[0]);
        assert!(
            crate::geom::near(p, crate::geom::add(b, mul(sub(b, a), 0.2)), 1e-12),
            "{p:?}"
        );
        // only one end of one direction
        let one = net.longer([[0.0, 0.0], [0.0, 0.3]]).unwrap();
        assert_eq!(one.knots, [vec![0.0, 1.0], vec![0.0, 0.5, 1.3]]);
        assert_eq!(one.points[..3], net.points[..3]);

        // with weights: a quarter of a cylinder of radius 5 stays that cylinder beyond its ends
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let quarter = SplineSurface {
            degree: [2, 1],
            knots: [vec![0.0, 1.0], vec![0.0, 1.0]],
            multiplicities: [vec![3, 3], vec![2, 2]],
            count: [3, 2],
            points: vec![
                [5.0, 0.0, 0.0],
                [5.0, 0.0, 7.0],
                [5.0, 5.0, 0.0],
                [5.0, 5.0, 7.0],
                [0.0, 5.0, 0.0],
                [0.0, 5.0, 7.0],
            ],
            weights: Some(vec![1.0, 1.0, w, w, 1.0, 1.0]),
            closed: [false, false],
            forward: true,
            tolerance: 0.0,
            search: [0, 0],
        };
        let longer = quarter.longer([[0.2, 0.2], [0.0, 0.0]]).unwrap();
        let (old, new) = (quarter.grid().unwrap(), longer.grid().unwrap());
        for i in 0..=14 {
            let u = -0.2 + 0.1 * i as f64;
            let [p, _, _] = longer.point(&new, u, 0.5);
            assert!(
                (p[0].hypot(p[1]) - 5.0).abs() < 1e-12 && (p[2] - 3.5).abs() < 1e-12,
                "{p:?}"
            );
            if (0.0..=1.0).contains(&u) {
                assert!(crate::geom::near(p, quarter.point(&old, u, 0.5)[0], 1e-12));
            }
        }
        // an end that is not clamped stays as stored
        let mut open = ruled_between_arcs();
        open.multiplicities[1] = vec![3, 3, 4];
        assert_eq!(open.longer([[0.0, 0.0], [0.1, 0.0]]), None);
    }

    #[test]
    fn spline_surface_net() {
        // the recipe first: a curve and a nested group that holds another net
        let mut inside = Vec::new();
        text(&mut inside, 0x0d, "nubs");
        int(&mut inside, 0x04, 3);
        int(&mut inside, 0x15, 0);
        inside.push(0x0f);
        text(&mut inside, 0x0d, "exact_spl_sur");
        inside.extend_from_slice(&quarter_cylinder());
        inside.push(0x10);
        inside.extend_from_slice(&quarter_cylinder());
        let Ok(Surface::Spline(net)) = spline(spline_record("rot_spl_sur", &inside)) else {
            panic!("no net")
        };
        assert_eq!((net.degree, net.count), ([2, 1], [3, 2]));
        assert_eq!(net.multiplicities, [vec![3, 3], vec![2, 2]]);
        assert_eq!(net.knots, [vec![0.0, 1.0], vec![0.0, 3.0]]);
        // u runs fastest in the file; here the points of one u follow each other
        assert_eq!(net.points[2], [20.0, 20.0, 0.0]);
        assert_eq!(net.points[3], [20.0, 20.0, 30.0]);
        let weights = net.weights.as_ref().unwrap();
        assert!((weights[2] - 0.5f64.sqrt()).abs() < 1e-15 && weights[4] == 1.0);
        assert!((net.tolerance - 1e-3).abs() < 1e-15 && net.forward);
        assert_eq!(net.closed, [false, false]);
        // every point lies 20 mm from the axis, and the normal points away from it
        let grid = net.grid().unwrap();
        for (u, v) in [(0.0, 0.0), (0.3, 1.0), (0.5, 3.0), (0.9, 2.5), (1.0, 0.1)] {
            let [p, su, sv] = net.point(&grid, u, v);
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 20.0).abs() < 1e-12);
            assert!((p[2] - 10.0 * v).abs() < 1e-12);
            let normal = unit(crate::geom::cross(su, sv)).unwrap();
            assert!(crate::geom::near(
                normal,
                [p[0] / 20.0, p[1] / 20.0, 0.0],
                1e-12
            ));
        }
        let (off, uv) = net.nearest(&grid, [25.0 * 0.6, 25.0 * 0.8, 12.0]);
        assert!(
            (off - 5.0).abs() < 1e-9 && (uv[1] - 1.2).abs() < 1e-9,
            "{off} {uv:?}"
        );
        // homogeneous weights would pull the middle of the arc inwards
        let [middle, ..] = net.point(&grid, 0.5, 0.0);
        assert!((middle[0] - 200f64.sqrt()).abs() < 1e-12);
    }

    /// The fields of a helix as stored (cm): about z through (1, 2, 3), radius 4, 1.5 a turn,
    /// from 0.5 to 30 radians.
    fn helix_bytes(taper: f64) -> Vec<u8> {
        let mut f = Vec::new();
        for end in [0.5, 30.0] {
            f.push(0x0a);
            float(&mut f, end);
        }
        for v in [
            [1.0, 2.0, 3.0],
            [0.0, 4.0, 0.0],
            [-4.0, 0.0, 0.0],
            [0.0, 0.0, 1.5],
        ] {
            triple(&mut f, v);
        }
        float(&mut f, taper);
        triple(&mut f, [0.0, 0.0, 1.0]);
        for name in ["null_surface", "null_surface", "nullbs", "nullbs"] {
            text(&mut f, 0x0d, name);
        }
        f
    }

    /// The point of that helix at angle `t`, in mm.
    fn helix_point(t: f64) -> V3 {
        let turn = t / std::f64::consts::TAU;
        [
            10.0 - 40.0 * t.sin(),
            20.0 + 40.0 * t.cos(),
            30.0 + 15.0 * turn,
        ]
    }

    /// Record 1 of a stream with `fields` as a curve.
    fn curve_record(fields: Vec<u8>) -> Result<Curve, Vec<String>> {
        let records: Vec<(&[&str], Vec<u8>)> =
            vec![(&["asmheader"], vec![]), (&["intcurve", "curve"], fields)];
        let node = stream(&records);
        let mut reader = reader_of(super::records(&node).unwrap(), 0);
        match reader.curve(1) {
            Ok(index) => Ok(reader.out.curves[index].clone()),
            Err(Stop) => Err(reader.reasons.into_iter().collect()),
        }
    }

    #[test]
    fn helix_curves() {
        let distance = |a: V3, b: V3| dot(sub(a, b), sub(a, b)).sqrt();
        let curve = curve_record(spline_record("helix_int_cur", &helix_bytes(0.0))).unwrap();
        let Curve::Spline {
            knots,
            tolerance,
            closed,
            weights,
            ..
        } = &curve
        else {
            panic!("no spline")
        };
        // the helix's own parameter, and a spline that says how near it stays
        assert_eq!((knots[0], knots[knots.len() - 1]), (0.5, 30.0));
        assert!(!closed && weights.is_none());
        assert!(*tolerance > 0.0 && *tolerance <= crate::helix::FIT);
        for t in [0.5, 1.0, 7.77, 29.0, 30.0] {
            assert!(distance(curve.spline_point(t).unwrap(), helix_point(t)) <= *tolerance);
        }
        // sense reversed: curve(t) = helix(−t)
        let mut reversed = spline_record("helix_int_cur", &helix_bytes(0.0));
        reversed[0] = 0x0a;
        let curve = curve_record(reversed).unwrap();
        assert!(distance(curve.spline_point(-7.77).unwrap(), helix_point(7.77)) < 1e-7);
        // what is not a plain helix is named; a record with other fields is malformed
        assert_eq!(
            curve_record(spline_record("helix_int_cur", &helix_bytes(0.01))).unwrap_err(),
            ["intcurve-curve (helix_int_cur: tapered)"]
        );
        let mut more = helix_bytes(0.0);
        text(&mut more, 0x0d, "nullbs");
        assert_eq!(
            curve_record(spline_record("helix_int_cur", &more)).unwrap_err(),
            ["malformed intcurve-curve"]
        );
        let unbounded = [vec![0x0b], helix_bytes(0.0)[10..].to_vec()].concat();
        assert_eq!(
            curve_record(spline_record("helix_int_cur", &unbounded)).unwrap_err(),
            ["malformed intcurve-curve"]
        );
    }

    #[test]
    fn helix_surfaces() {
        let distance = |a: V3, b: V3| dot(sub(a, b), sub(a, b)).sqrt();
        let ranges = |u: (f64, f64)| {
            let mut f = Vec::new();
            for end in [u.0, u.1, 0.5, 30.0] {
                f.push(0x0a);
                float(&mut f, end);
            }
            f
        };
        // a line: 0.2 cm long, 30° to the radius, towards the axis and downwards
        let line = |direction: V3, taper: f64| {
            let mut f = ranges((0.0, 0.2));
            f.extend_from_slice(&helix_bytes(taper));
            triple(&mut f, direction);
            spline(spline_record("helix_spl_line", &f))
        };
        let x = -(30f64.to_radians().cos()) / 4.0;
        let Ok(Surface::Spline(net)) = line([x, 0.0, -0.5], 0.0) else {
            panic!("no net")
        };
        assert_eq!(
            (net.degree[0], net.count[0], net.closed),
            (1, 2, [false, false])
        );
        assert_eq!(
            (net.knots[0].clone(), net.knots[1][0]),
            (vec![0.0, 0.2], 0.5)
        );
        assert!(net.forward && net.tolerance > 0.0 && net.tolerance <= crate::helix::FIT);
        let grid = net.grid().unwrap();
        for (u, v) in [(0.0, 0.5), (0.2, 30.0), (0.1, 11.0)] {
            let on = helix_point(v);
            let out = [-v.sin(), v.cos(), 0.0];
            let reach = 10.0 * u * 30f64.to_radians().cos();
            let want = [
                on[0] - reach * out[0],
                on[1] - reach * out[1],
                on[2] - 5.0 * u,
            ];
            assert!(distance(net.point(&grid, u, v)[0], want) <= net.tolerance);
        }
        // the next turn is 15 mm away: the search for a nearest point must not land on it
        let (off, uv) = net.nearest(&grid, helix_point(17.3));
        assert!(off < 1e-7 && (uv[1] - 17.3).abs() < 1e-6, "{off} {uv:?}");
        assert_eq!(
            line([x, 0.01, -0.5], 0.0).unwrap_err(),
            ["spline-surface (helix_spl_line: line out of the plane through the axis)"]
        );
        assert_eq!(
            line([x, 0.0, -0.5], 0.3).unwrap_err(),
            ["spline-surface (helix_spl_line: tapered)"]
        );
        // a circle of radius 0.3 cm about the helix: all of it is a closed tube
        let circle = |u: (f64, f64), angle: f64| {
            let mut f = ranges(u);
            float(&mut f, angle);
            f.extend_from_slice(&helix_bytes(0.0));
            float(&mut f, 0.3);
            spline(spline_record("helix_spl_circ", &f))
        };
        let pi = std::f64::consts::PI;
        let Ok(Surface::Spline(net)) = circle((-pi, pi), 0.25) else {
            panic!("no net")
        };
        assert_eq!(net.closed, [true, false]);
        assert!(net.tolerance > 0.0 && net.tolerance <= crate::helix::FIT);
        let grid = net.grid().unwrap();
        for (u, v) in [(-pi, 0.5), (1.0, 30.0), (-2.0, 11.0)] {
            let on = helix_point(v);
            let out = [-v.sin(), v.cos(), 0.0];
            let (c, s) = (-3.0 * (u + 0.25).cos(), 3.0 * (u + 0.25).sin());
            let want = [on[0] + c * out[0], on[1] + c * out[1], on[2] + s];
            let [p, su, sv] = net.point(&grid, u, v);
            assert!(distance(p, want) <= net.tolerance);
            // the normal points away from the helix
            assert!(dot(crate::geom::cross(su, sv), sub(p, on)) > 0.0);
        }
        let Ok(Surface::Spline(part)) = circle((0.0, 1.0), 0.0) else {
            panic!("no net")
        };
        assert_eq!(part.closed, [false, false]);
        // without the radius the record is not as documented
        let mut short = ranges((0.0, 1.0));
        float(&mut short, 0.0);
        short.extend_from_slice(&helix_bytes(0.0));
        assert_eq!(
            spline(spline_record("helix_spl_circ", &short)).unwrap_err(),
            ["malformed spline-surface"]
        );
    }

    #[test]
    fn spline_surface_kinds() {
        // no net: the kind is the reason
        let mut inside = Vec::new();
        text(&mut inside, 0x0d, "nubs");
        int(&mut inside, 0x04, 3);
        assert_eq!(
            spline(spline_record("VBL_SURF", &inside)).unwrap_err(),
            ["spline-surface (VBL_SURF)"]
        );
        assert_eq!(
            spline(vec![0x0b]).unwrap_err(),
            ["malformed spline-surface"]
        );
        // a reference to a definition that does not exist
        let mut reference = vec![0x0b, 0x0f];
        text(&mut reference, 0x0d, "ref");
        int(&mut reference, 0x04, 4);
        reference.push(0x10);
        assert_eq!(
            spline(reference).unwrap_err(),
            ["malformed spline-surface (reference)"]
        );
        // reversed: the normal is the other one
        let mut reversed = spline_record("exact_spl_sur", &quarter_cylinder());
        reversed[0] = 0x0a;
        let Ok(Surface::Spline(net)) = spline(reversed) else {
            panic!("no net")
        };
        assert!(!net.forward);
        // an offset of a surface whose own sense is reversed: turned over once more
        let offset = |inner: u8| {
            let mut inside = Vec::new();
            text(&mut inside, 0x0d, "spline");
            inside.extend_from_slice(&[inner, 0x0f]);
            text(&mut inside, 0x0d, "exact_spl_sur");
            inside.push(0x10);
            float(&mut inside, -0.12);
            inside.extend_from_slice(&quarter_cylinder());
            match spline(spline_record("off_spl_sur", &inside)) {
                Ok(Surface::Spline(net)) => net.forward,
                _ => panic!("no net"),
            }
        };
        assert!(offset(0x0b) && !offset(0x0a));
    }

    #[test]
    fn only_closed_solid_bodies_count() {
        // a two-sided face: a surface, not a solid
        let records: Vec<(&[&str], Vec<u8>)> = vec![
            (&["asmheader"], vec![]),
            (&["body"], fields(&[2, -1, -1], &[])),
            (&["lump"], fields(&[-1, 3, 1], &[])),
            (&["shell"], fields(&[-1, -1, 4, -1, 2], &[])),
            (&["face"], fields(&[-1, -1, 3, -1, 5], &[0x0a, 0x0a, 0x0b])),
            (&["mesh", "surface"], vec![]),
        ];
        assert_eq!(
            reasons(&records),
            ["mesh-surface", "solid body is not closed"]
        );
        // the same body when the part does not call it a solid: left out
        let none = read(&stream(&records), &[]).unwrap_err().reasons;
        assert_eq!(none, ["no solid body"]);
        assert_eq!(
            reasons(&[(&["asmheader"], vec![])]),
            ["solid body is not in the stream"]
        );
    }

    /// Boxes of 1 cm with their corners at `corners` as one body, lump and shell. Vertices
    /// and edges that lie in the same place are shared. On an edge of four faces the
    /// partners go round the edge as in the files: counter-clockwise seen against its
    /// direction, or anything else by `ring` (a permutation of that order).
    fn touching_boxes(corners: &[V3], ring: [usize; 4]) -> Vec<(&'static [&'static str], Vec<u8>)> {
        use crate::geom::{add, cross};
        let quads: [([usize; 4], V3); 6] = [
            ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
            ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
            ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
            ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
            ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
            ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
        ];
        let mut points: Vec<V3> = Vec::new();
        let mut edges: Vec<(usize, usize)> = Vec::new();
        // per face: its normal, a point of it, and its uses of edges (edge, reversed)
        let mut faces: Vec<(V3, V3, Vec<(usize, bool)>)> = Vec::new();
        for corner in corners {
            for (quad, normal) in quads {
                let mut at = |i: usize| {
                    let bit = |b: usize| if i & b != 0 { 1.0 } else { 0.0 };
                    let p = add(*corner, [bit(1), bit(2), bit(4)]);
                    points.iter().position(|q| *q == p).unwrap_or_else(|| {
                        points.push(p);
                        points.len() - 1
                    })
                };
                let mut uses = Vec::new();
                for i in 0..4 {
                    let (a, b) = (at(quad[i]), at(quad[(i + 1) % 4]));
                    let key = (a.min(b), a.max(b));
                    let e = edges.iter().position(|k| *k == key).unwrap_or_else(|| {
                        edges.push(key);
                        edges.len() - 1
                    });
                    uses.push((e, a != key.0));
                }
                let first = at(quad[0]);
                faces.push((normal, points[first], uses));
            }
        }
        // record numbers: header, body, lump, shell, then per face: face, loop, surface,
        // four coedges; then per edge: edge, curve; per point: vertex, point
        let face_at = |f: usize| 4 + 7 * f;
        let coedge_at = |f: usize, i: usize| face_at(f) + 3 + i;
        let edge_at = |e: usize| face_at(faces.len()) + 2 * e;
        let vertex_at = |v: usize| edge_at(edges.len()) + 2 * v;
        // the partner of every coedge
        let mut partner = HashMap::new();
        for (e, &(a, b)) in edges.iter().enumerate() {
            let direction = sub(points[b], points[a]);
            // (angle of the face about the edge, coedge)
            let mut around: Vec<(f64, usize)> = Vec::new();
            for (f, (normal, _, uses)) in faces.iter().enumerate() {
                for (i, &(used, reversed)) in uses.iter().enumerate() {
                    if used != e {
                        continue;
                    }
                    // into the face: normal × the direction of the coedge
                    let along = if reversed {
                        mul(direction, -1.0)
                    } else {
                        direction
                    };
                    let into = cross(*normal, along);
                    let (x, y) = match direction {
                        d if d[0] != 0.0 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                        d if d[1] != 0.0 => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
                        _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
                    };
                    // counter-clockwise seen against the direction of the edge
                    let y = mul(y, direction[0] + direction[1] + direction[2]);
                    around.push((dot(into, y).atan2(dot(into, x)), coedge_at(f, i)));
                }
            }
            around.sort_by(|a, b| a.0.total_cmp(&b.0));
            let order: Vec<usize> = match around.len() {
                4 => ring.iter().map(|&k| around[k].1).collect(),
                _ => around.iter().map(|a| a.1).collect(),
            };
            for (k, &c) in order.iter().enumerate() {
                partner.insert(c, order[(k + 1) % order.len()]);
            }
        }
        let n = |v: usize| v as i32;
        let mut records: Vec<(&'static [&'static str], Vec<u8>)> = vec![
            (&["asmheader"], vec![]),
            (&["body"], fields(&[2, -1, -1], &[])),
            (&["lump"], fields(&[-1, 3, 1], &[])),
            (&["shell"], fields(&[-1, -1, 4, -1, 2], &[])),
        ];
        for (f, (normal, origin, uses)) in faces.iter().enumerate() {
            let next = if f + 1 < faces.len() {
                n(face_at(f + 1))
            } else {
                -1
            };
            let at = n(face_at(f));
            records.push((
                &["face"],
                fields(&[next, at + 1, 3, -1, at + 2], &[0x0b, 0x0b]),
            ));
            records.push((&["loop"], fields(&[-1, at + 3, at], &[])));
            let mut plane = Vec::new();
            triple(&mut plane, *origin);
            triple(&mut plane, *normal);
            triple(&mut plane, [0.0; 3]);
            plane.extend_from_slice(&[0x0b; 5]);
            records.push((&["plane", "surface"], plane));
            for (i, &(e, reversed)) in uses.iter().enumerate() {
                let c = coedge_at(f, i);
                let mut coedge = fields(
                    &[
                        n(coedge_at(f, (i + 1) % 4)),
                        n(coedge_at(f, (i + 3) % 4)),
                        n(partner[&c]),
                        n(edge_at(e)),
                    ],
                    &[if reversed { 0x0a } else { 0x0b }],
                );
                refs(&mut coedge, &[at + 1]);
                int(&mut coedge, 0x04, 0);
                refs(&mut coedge, &[-1]);
                records.push((&["coedge"], coedge));
            }
        }
        for (e, &(a, b)) in edges.iter().enumerate() {
            let mut edge = fields(&[n(vertex_at(a))], &[]);
            float(&mut edge, 0.0);
            refs(&mut edge, &[n(vertex_at(b))]);
            float(&mut edge, 1.0);
            refs(&mut edge, &[-1, n(edge_at(e)) + 1]);
            edge.push(0x0b);
            text(&mut edge, 0x07, "unknown");
            records.push((&["edge"], edge));
            let mut line = Vec::new();
            triple(&mut line, points[a]);
            triple(&mut line, sub(points[b], points[a]));
            line.extend_from_slice(&[0x0b; 2]);
            records.push((&["straight", "curve"], line));
        }
        for (v, p) in points.iter().enumerate() {
            let mut vertex = fields(&[-1], &[]);
            int(&mut vertex, 0x04, 0);
            refs(&mut vertex, &[n(vertex_at(v)) + 1]);
            records.push((&["vertex"], vertex));
            let mut point = Vec::new();
            triple(&mut point, *p);
            records.push((&["point"], point));
        }
        records
    }

    #[test]
    fn fusion_named_face_uses_attached_aliases_and_rewinds_the_selected_body_only() {
        let mut records=touching_boxes(&[[0.;3]],[0,1,2,3]);
        let face=records.iter().position(|(n,_)|*n==["face"]).unwrap();
        let second=records.iter().enumerate().find(|(i,(n,_))|*i!=face && *n==["face"]).unwrap().0;
        let attribute=|owner:usize,kind:i32|{
            let mut a=fields(&[-1,owner as i32],&[]);text(&mut a,0x07,"generic_tag_attrib_def");
            for v in [3,3,-1] {int(&mut a,0x04,v);}
            text(&mut a,0x07,"generic_tag_attrib_def ");int(&mut a,0x04,1);int(&mut a,0x04,kind);
            text(&mut a,0x07,"cap");for v in [0,1,42,0] {int(&mut a,0x04,v);}a
        };
        let attr=records.len();records.push((&["ATTRIB_CUSTOM","attrib"],attribute(face,1)));
        let old=records.len();records.push(records[face].clone());
        let mut data=stream(&records);let parsed=Parsed::of(&data).unwrap();
        let at=parsed.records[old].fields.start;data[at+1..at+5].copy_from_slice(&(attr as i32).to_le_bytes());
        let aliases=[FusionFaceName {key:"cap".into(),makers:vec![42],instance:0}];
        let absent=Parsed::of(&data).unwrap();
        assert!(absent.behind.set(Ok(Behind {records:vec![],definitions:vec![],history:vec![]})).is_ok());
        assert!(read_fusion_named_face(&absent,&data,7,&aliases).unwrap_err().reasons[0].contains("not found"));
        let restored=Parsed::of(&data).unwrap();
        assert!(restored.behind.set(Ok(Behind {records:vec![],definitions:vec![],history:vec![
            State {changes:vec![(Some(old),Some(face))]}]})).is_ok());
        let selected=read_fusion_named_face(&restored,&data,7,&aliases).unwrap();
        assert_eq!(selected.faces.len(),1);assert_eq!(selected.edges.len(),4);assert!(selected.solids.is_empty());
        assert!(read_fusion_named_face(&restored,&data,8,&aliases).is_err());
        let other=records.len();records.push((&["ATTRIB_CUSTOM","attrib"],attribute(second,3)));
        let mut data=stream(&records);let p=Parsed::of(&data).unwrap();
        for (face,attr) in [(face,attr),(second,other)] {
            let at=p.records[face].fields.start;data[at+1..at+5].copy_from_slice(&(attr as i32).to_le_bytes());
        }
        let p=Parsed::of(&data).unwrap();
        assert!(p.behind.set(Ok(Behind {records:vec![],definitions:vec![],history:vec![]})).is_ok());
        assert!(read_fusion_named_face(&p,&data,7,&aliases).unwrap_err().reasons[0].contains("ambiguous"));
    }

    #[test]
    fn fusion_selection_marker_restores_input_geometry_and_refuses_ambiguity() {
        let mut records = touching_boxes(&[[0.0; 3]], [0,1,2,3]);
        let edge = records.iter().position(|(name,_)| *name == ["edge"]).unwrap();
        let before = stream(&records);
        let base = Parsed::of(&before).unwrap();
        let mut reader = reader_of(base.stream(&before), 0);
        let Ok((Some(number), _)) = reader.edge(edge, None) else { panic!("no edge") };
        let expected = reader.out.inner[number][1];
        // This fixture normally omits edge -> coedge backlinks (the solid
        // reader follows loops). Populate the selected edge's real backlink.
        let coedge=(0..base.records.len()).find(|&i|base.records[i].name=="coedge"
            && reader.coedge(i).is_ok_and(|c|c.edge==edge)).unwrap();
        records[edge].1[29..33].copy_from_slice(&(coedge as i32).to_le_bytes());
        let point = records.iter().position(|(name,_)| *name == ["point"]).unwrap();
        let old_point = records.len();
        records.push(records[point].clone());
        records[point].1.clear();
        triple(&mut records[point].1, [100.0,100.0,100.0]);
        let mut marker = fields(&[-1,edge as i32], &[]);
        text(&mut marker, 0x07, "FPM_tracked_attrib_def");
        int(&mut marker, 0x04, 1); int(&mut marker, 0x04, 42);
        let first = records.len(); records.push((&["ATTRIB_CUSTOM","attrib"], marker.clone()));
        let second = records.len(); records.push((&["ATTRIB_CUSTOM","attrib"], marker));
        let data = stream(&records);
        let parsed = Parsed::of(&data).unwrap();
        assert!(parsed.behind.set(Ok(Behind { records: Vec::new(), definitions: Vec::new(), history: vec![
            State { changes: vec![(Some(old_point),Some(point))] },
            State { changes: vec![(None,Some(first))] },
        ] })).is_ok());
        let TrackedSelection::Edge { middle, .. } = read_fusion_selection(&parsed,&data,42).unwrap()
            else { panic!("not an edge") };
        assert_eq!(middle,expected);
        let sides=read_fusion_edge_sides(&parsed,&data,42).unwrap();
        assert_ne!(sides[0].coedge_reversed,sides[1].coedge_reversed);
        let normals=sides.map(|side|match side.surface {
            Surface::Plane {normal,..}=>normal.map(|v|if side.forward {v}else{-v}),
            _=>panic!("a box has planar supports"),
        });
        assert!(dot(normals[0],normals[1]).abs()<1e-12);
        assert_eq!(read_fusion_selection(&parsed,&data,43).unwrap_err().reasons,
            ["Fusion input selection marker missing"]);
        let ambiguous = Parsed::of(&data).unwrap();
        assert!(ambiguous.behind.set(Ok(Behind { records: Vec::new(), definitions: Vec::new(), history: vec![
            State { changes: vec![(None,Some(first)),(None,Some(second))] },
        ] })).is_ok());
        assert_eq!(read_fusion_selection(&ambiguous,&data,42).unwrap_err().reasons,
            ["Fusion input selection marker ambiguous"]);
        assert_eq!(read_fusion_edge_sides(&ambiguous,&data,42).unwrap_err().reasons,
            ["Fusion input selection marker ambiguous"]);
    }

    /// The faces on each side of every edge, as sets per edge.
    fn faces_at_edges(s: &Solid) -> Vec<Vec<usize>> {
        let mut at = vec![Vec::new(); s.edges.len()];
        for (f, face) in s.faces.iter().enumerate() {
            for l in &face.loops {
                let Loop::Edges(uses) = l else { continue };
                for &(e, _) in uses {
                    at[e].push(f);
                }
            }
        }
        at
    }

    /// How far the edges lie off their faces: nothing in a box, and the 0.002 mm by which one
    /// of its planes is stored off its four edges.
    /// The band between two edges: two circles of a thin ring, a circle that touches a line
    /// at one point (no band), and two lines one after the other with a gap (the gap, not
    /// the distance from the other's endless line).
    #[test]
    fn band_between_two_edges() {
        let circle = |z: f64, r: f64| Curve::Ellipse {
            centre: [0.0, 0.0, z],
            normal: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: r,
            ratio: 1.0,
        };
        let on_circle = |z: f64, r: f64| -> Vec<V3> {
            (0..=64)
                .map(|i| {
                    let t = i as f64 / 64.0 * std::f64::consts::TAU;
                    [r * t.cos(), r * t.sin(), z]
                })
                .collect()
        };
        let (a, b) = (on_circle(0.0, 5.0), on_circle(0.001, 5.0));
        assert!((band_between(&a, &b, &circle(0.001, 5.0), 0.1) - 0.001).abs() < 1e-12);
        // a line along y = -5 touching the circle at (0, -5)
        let line = Curve::Line {
            origin: [-5.0, -5.0, 0.0],
            direction: [1.0, 0.0, 0.0],
        };
        let on_line: Vec<V3> = (0..=64)
            .map(|i| [-5.0 + 10.0 * i as f64 / 64.0, -5.0, 0.0])
            .collect();
        assert!(band_between(&a, &on_line, &line, 0.1) > 0.01);
        // two lines one after the other, 0.05 apart and 0.001 off one straight: the other's
        // endless line is near, the edge is not
        let first: Vec<V3> = (0..=64)
            .map(|i| [-5.0 + 4.975 * i as f64 / 64.0, 0.0, 0.0])
            .collect();
        let second: Vec<V3> = (0..=64)
            .map(|i| [0.025 + 4.975 * i as f64 / 64.0, 0.001, 0.0])
            .collect();
        let straight = Curve::Line {
            origin: [0.0, 0.001, 0.0],
            direction: [1.0, 0.0, 0.0],
        };
        assert!(band_between(&first, &second, &straight, 0.1) > 0.05);
        // side by side they are a band
        let beside: Vec<V3> = first.iter().map(|p| [p[0], 0.001, 0.0]).collect();
        assert!((band_between(&first, &beside, &straight, 0.1) - 0.001).abs() < 1e-12);
        // nothing within reach
        assert_eq!(
            band_between(&a, &on_circle(1.0, 5.0), &circle(1.0, 5.0), 0.1),
            f64::INFINITY
        );
    }

    #[test]
    fn distance_of_the_edges_from_their_faces() {
        let mut records = touching_boxes(&[[0.0; 3]], [0, 1, 2, 3]);
        let s = read(&stream(&records), &[7]).unwrap();
        assert!(s.edge_off < 1e-12, "{}", s.edge_off);
        // the first face (x = 0, normal -x) is record 4, its plane record 6
        assert_eq!(records[6].0, ["plane", "surface"]);
        let mut plane = Vec::new();
        triple(&mut plane, [-2e-4, 0.0, 0.0]);
        triple(&mut plane, [-1.0, 0.0, 0.0]);
        triple(&mut plane, [0.0; 3]);
        plane.extend_from_slice(&[0x0b; 5]);
        records[6].1 = plane;
        let s = read(&stream(&records), &[7]).unwrap();
        assert!((s.edge_off - 0.002).abs() < 1e-12, "{}", s.edge_off);
        assert_eq!(crate::step::uncertainty(&s), 0.006);
        assert!(crate::step::write(&s, "box").contains("LENGTH_MEASURE(0.006),"));
    }

    #[test]
    fn distance_from_a_surface() {
        let z = [0.0, 0.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-12, "{a:?} {b}");
        near(
            Surface::Plane {
                origin: [0.0, 0.0, 2.0],
                normal: z,
                u: x,
            }
            .distance([5.0, 7.0, 1.5]),
            0.5,
        );
        let cylinder = Surface::Cone {
            centre: [1.0, 0.0, 0.0],
            axis: z,
            major: x,
            radius: 2.0,
            ratio: 1.0,
            sine: 0.0,
            cosine: -1.0,
        };
        near(cylinder.distance([1.0, 2.25, 9.0]), 0.25);
        // a cone of 45 degrees that is 2 wide at its centre: at height 1 the radius is 3
        let h = 0.5f64.sqrt();
        let cone = Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: x,
            radius: 2.0,
            ratio: 1.0,
            sine: h,
            cosine: h,
        };
        near(cone.distance([3.0, 0.0, 1.0]), 0.0);
        near(cone.distance([0.0, 3.2, 1.0]), 0.2 * h);
        // an elliptical cylinder with half-axes 4 and 2: first order near the surface
        let oval = Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: x,
            radius: 4.0,
            ratio: 0.5,
            sine: 0.0,
            cosine: 1.0,
        };
        near(oval.distance([4.0, 0.0, 3.0]), 0.0);
        assert!((oval.distance([0.0, 2.001, 0.0]).unwrap() - 0.001).abs() < 1e-6);
        // an elliptical cone, half-axes 4 and 2 at its centre, the major one growing by 1/2
        // per unit of height: at height 2 the cross-section is 1.25 times as large
        let slope = 0.5f64;
        let length = (1.0 + slope * slope).sqrt();
        let oval_cone = Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: x,
            radius: 4.0,
            ratio: 0.5,
            sine: slope / length,
            cosine: 1.0 / length,
        };
        near(Some(oval_cone.scale(2.0)), 1.25);
        near(Some(oval_cone.scale(-8.0)), 0.0);
        near(oval_cone.distance([5.0, 0.0, 2.0]), 0.0);
        near(oval_cone.distance([0.0, 2.5, 2.0]), 0.0);
        near(oval_cone.distance([3.0, 0.0, -2.0]), 0.0);
        // the minor half-axis grows by 1/4 per unit: across it the surface leans by that
        let off = oval_cone.distance([0.0, 2.501, 2.0]).unwrap();
        assert!(
            (off - 0.001 / (1.0f64 + 0.0625).sqrt()).abs() < 1e-6,
            "{off}"
        );
        // at the apex and beyond it: the distance from the apex
        near(oval_cone.distance([0.0, 3.0, -12.0]), 5.0);
        near(
            Surface::Sphere {
                centre: [1.0, 1.0, 1.0],
                pole: z,
                u: x,
                radius: 3.0,
                outward: false,
            }
            .distance([1.0, 1.0, 3.5]),
            0.5,
        );
        let torus = Surface::Torus {
            centre: [0.0; 3],
            axis: z,
            u: x,
            major: 5.0,
            minor: 1.0,
            outward: true,
        };
        near(torus.distance([5.0, 0.0, 1.5]), 0.5);
        near(torus.distance([0.0, -3.9, 0.0]), 0.1);
        // a tube that crosses the axis: the inner part (stored with major < 0) passes the
        // axis at height √(3² − 1²) and comes back on the other side
        let apple = Surface::Torus {
            centre: [0.0; 3],
            axis: z,
            u: x,
            major: -1.0,
            minor: 3.0,
            outward: true,
        };
        near(apple.distance([0.0, 0.0, 8f64.sqrt()]), 0.0);
        near(apple.distance([-1.9, 0.0, 0.0]), 0.1);
        assert_eq!(
            Surface::Spline(SplineSurface {
                degree: [1, 1],
                knots: [vec![], vec![]],
                multiplicities: [vec![], vec![]],
                count: [0, 0],
                points: vec![],
                weights: None,
                closed: [false; 2],
                forward: true,
                tolerance: 0.0,
                search: [0; 2]
            })
            .distance([0.0; 3]),
            None
        );
    }

    /// Two boxes of 10 mm that touch along one edge are one shell in which that edge has four
    /// faces. Each box gets an edge of its own there, so that every edge lies between two
    /// faces; SolidCraft reads the STEP of this model as one closed body of 2000 mm³ and
    /// 1200 mm² (and refuses the same faces on one shared edge).
    #[test]
    fn body_touching_itself_along_an_edge() {
        let corners = [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let s = read(&stream(&touching_boxes(&corners, [0, 1, 2, 3])), &[7]).unwrap();
        assert_eq!(
            (s.solids.len(), s.faces.len(), s.edges.len(), s.points.len()),
            (1, 12, 24, 14)
        );
        check_closed(&s);
        near_box(&s, [0.0; 3], [20.0, 20.0, 10.0]);
        // the two edges at x = y = 10 mm: the same ends and line, each between the two faces
        // of one box (faces 0 to 5 are the first box)
        let at = faces_at_edges(&s);
        let twice: Vec<usize> = (0..s.edges.len())
            .filter(|&e| {
                [s.edges[e].start, s.edges[e].end]
                    .iter()
                    .all(|&v| s.points[v][0] == 10.0 && s.points[v][1] == 10.0)
            })
            .collect();
        assert_eq!(twice.len(), 2);
        let (a, b) = (&s.edges[twice[0]], &s.edges[twice[1]]);
        assert_eq!((a.start, a.end, a.curve), (b.start, b.end, b.curve));
        let mut boxes: Vec<Vec<usize>> = twice
            .iter()
            .map(|&e| at[e].iter().map(|f| f / 6).collect())
            .collect();
        boxes.sort();
        assert_eq!(boxes, [[0, 0], [1, 1]]);
        // a body that does not touch itself reads as before
        let one = read(&stream(&touching_boxes(&corners[..1], [0, 1, 2, 3])), &[7]).unwrap();
        assert_eq!(
            (one.faces.len(), one.edges.len(), one.points.len()),
            (6, 12, 8)
        );
        check_closed(&one);
        // partners that do not go round the edge with alternating senses: not carried over
        assert_eq!(
            reasons(&touching_boxes(&corners, [0, 2, 1, 3])),
            ["edge shared by more than two faces"]
        );
    }

    /// The four uses of an edge where the body touches itself: coedges 1 to 4, each the
    /// partner of the one before, senses reversed, forward, reversed, forward, in the loops
    /// `loops`. Material lies between 1 and 2 and between 3 and 4.
    #[test]
    fn edge_of_four_faces_is_shared_across_material_or_across_a_gap() {
        let pairs = |loops: [i32; 4]| -> Vec<Option<usize>> {
            let mut records: Vec<(&[&str], Vec<u8>)> = vec![(&["asmheader"], vec![])];
            for i in 0..4 {
                let mut f = fields(
                    &[i + 1, -1, (i + 1) % 4 + 1, 9],
                    &[[0x0a, 0x0b][i as usize % 2]],
                );
                refs(&mut f, &[loops[i as usize]]);
                int(&mut f, 0x04, 0);
                refs(&mut f, &[-1]);
                records.push((&["coedge"], f));
            }
            let node = stream(&records);
            let mut reader = Reader {
                stream: super::records(&node).unwrap(),
                out: Solid::default(),
                reasons: BTreeSet::new(),
                vertices: HashMap::new(),
                curves: HashMap::new(),
                edges: HashMap::new(),
                surfaces: HashMap::new(),
                grids: HashMap::new(),
                spans: Vec::new(),
                point_gaps: Vec::new(),
                edge_gaps: Vec::new(),
            };
            (1..=4)
                .map(|at| {
                    let c = reader.coedge(at).ok().unwrap();
                    reader.wedge(at, &c).ok().unwrap()
                })
                .collect()
        };
        // four loops: the two faces of each piece of material share an edge
        assert_eq!(
            pairs([10, 11, 12, 13]),
            [Some(1), Some(1), Some(3), Some(3)]
        );
        // a face that carries on across the edge with material on its back (a rod lying
        // on it): there and back along the edge of that piece
        assert_eq!(
            pairs([10, 10, 12, 13]),
            [Some(1), Some(1), Some(3), Some(3)]
        );
        // one loop on both sides of a gap (a round pocket touching the face below it): the
        // faces on either side of each gap share an edge
        assert_eq!(
            pairs([10, 11, 11, 13]),
            [Some(4), Some(2), Some(2), Some(4)]
        );
        assert_eq!(
            pairs([10, 11, 12, 10]),
            [Some(4), Some(2), Some(2), Some(4)]
        );
    }

    #[test]
    fn broken_streams_are_named() {
        let records: Vec<(&[&str], Vec<u8>)> = vec![
            (&["asmheader"], vec![]),
            (&["body"], fields(&[2, -1, -1], &[])),
            (&["lump"], fields(&[-1, 1], &[])),
        ];
        assert_eq!(reasons(&records), ["malformed lump"]);
        let records: Vec<(&[&str], Vec<u8>)> = vec![(&["asmheader"], vec![0x1f])];
        assert_eq!(reasons(&records), ["unknown tag 1F"]);
        assert_eq!(
            read(b"nothing", &[]).unwrap_err().reasons,
            ["malformed stream (no ASM BinaryFile4 text)"]
        );
        let mut cut = stream(&[(&["asmheader"], vec![])]);
        cut.truncate(cut.len() - 20);
        assert!(read(&cut, &[]).is_err());
    }
}

#[cfg(test)]
mod effect_tests {
    use super::*;
    use inventor_core::model::FeatureNote;

    /// The features of a fixture and what [`effects_on_solids`] says of those `ask` makes of
    /// them.
    fn asked(
        name: &str,
        ask: impl Fn(&[FeatureNote]) -> Vec<Placed>,
    ) -> (Vec<FeatureNote>, Vec<Option<SolidEffect>>) {
        let path = format!(
            "{}/../../tests/fixtures/{name}.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let part = inventor_core::import(&data, None).unwrap();
        let file = inventor_core::container::PartFile::open(&data, None).unwrap();
        let nodes = file.segment(inventor_core::SOLID_SEGMENT).unwrap().unwrap();
        let node = nodes
            .iter()
            .find(|n| n.type_id == inventor_core::brep::SOLID_NODE)
            .unwrap();
        let descriptors = nodes
            .iter()
            .filter(|n| n.type_id == inventor_core::brep::BODY_NODE);
        let ids = solid_ids(descriptors.map(|n| n.data.as_slice())).unwrap();
        let effects = effects_on_solids(&node.data, &ids, &ask(&part.features));
        (part.features, effects)
    }

    fn placed(f: &FeatureNote, wanted: bool) -> Placed {
        Placed {
            index: f.index,
            listed: true,
            wanted,
        }
    }

    /// A feature that no name in the stored solid lists.
    fn nameless(listed: bool) -> Placed {
        Placed {
            index: Some(999_999),
            listed,
            wanted: true,
        }
    }

    /// Every feature of the fixtures shapes the solid, and the history says so: the first
    /// made it, the others changed its shape. None is asked for when none is wanted.
    #[test]
    fn steps_of_features_that_shape_the_solid() {
        for name in ["seitenteil", "verbinder", "bar"] {
            let (features, effects) = asked(name, |f| f.iter().map(|f| placed(f, true)).collect());
            assert!(features.len() > 4, "{name}");
            for (i, (f, effect)) in features.iter().zip(&effects).enumerate() {
                let Some(SolidEffect::Changed(what)) = effect else {
                    panic!("{name} {}: {effect:?}", f.name);
                };
                assert_eq!(what.contains("made a solid"), i == 0, "{name} {}", f.name);
                assert!(!effect.as_ref().unwrap().unchanged());
            }
            let (_, none) = asked(name, |f| f.iter().map(|f| placed(f, false)).collect());
            assert!(none.iter().all(Option::is_none), "{name}");
        }
    }

    /// A feature without a step of its own answers for the steps between its neighbours'.
    #[test]
    fn steps_that_may_be_a_features_own() {
        for name in ["seitenteil", "verbinder", "bar"] {
            // between the first two features lie only the steps of a sketch (links from its
            // projected edges); after the last feature there is no step at all
            let (_, effects) = asked(name, |f| {
                let mut all: Vec<Placed> = f.iter().map(|f| placed(f, false)).collect();
                all.insert(1, nameless(true));
                all.push(nameless(true));
                all
            });
            let found: Vec<SolidEffect> = effects.into_iter().flatten().collect();
            assert_eq!(
                found,
                [SolidEffect::NoSolidChanged, SolidEffect::NoStep],
                "{name}"
            );
            // with the features between the first and the last unknown, their steps may be
            // its own, and they changed the solid
            let (_, effects) = asked(name, |f| {
                vec![
                    placed(&f[0], false),
                    nameless(true),
                    placed(f.last().unwrap(), false),
                ]
            });
            assert!(
                matches!(effects[1], Some(SolidEffect::Changed(_))),
                "{name}: {effects:?}"
            );
            // a feature whose place is not known answers for every step that is no
            // feature's first: here those of the sketches
            let (_, effects) = asked(name, |f| {
                let mut all: Vec<Placed> = f.iter().map(|f| placed(f, false)).collect();
                all.push(nameless(false));
                all.push(Placed {
                    index: None,
                    listed: false,
                    wanted: true,
                });
                all
            });
            let found: Vec<SolidEffect> = effects.into_iter().flatten().collect();
            assert_eq!(found[0], SolidEffect::NoSolidChanged, "{name}");
            assert!(matches!(found[1], SolidEffect::NotKnown(_)), "{name}");
        }
        // neighbours whose steps stand the other way round: no answer
        let (_, effects) = asked("verbinder", |f| {
            vec![
                placed(f.last().unwrap(), false),
                nameless(true),
                placed(&f[0], false),
            ]
        });
        assert!(
            matches!(effects[1], Some(SolidEffect::NotKnown(_))),
            "{effects:?}"
        );
    }

    #[test]
    fn a_stream_without_history_gives_no_answer() {
        let effects = effects_on_solids(b"not a stream", &[1], &[nameless(true)]);
        assert!(
            matches!(effects[0], Some(SolidEffect::NotKnown(_))),
            "{effects:?}"
        );
    }

    /// A body of flat faces: each face its outward normal and its corners, counter-clockwise
    /// seen from outside. Every edge is a line from its corner with the lower number.
    fn flat(points: &[V3], faces: &[(V3, &[usize])]) -> Solid {
        let mut s = Solid {
            points: points.to_vec(),
            ..Solid::default()
        };
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        for &(normal, ring) in faces {
            let mut uses = Vec::new();
            for (i, &from) in ring.iter().enumerate() {
                let to = ring[(i + 1) % ring.len()];
                let (start, end) = (from.min(to), from.max(to));
                let e = *edges.entry((start, end)).or_insert_with(|| {
                    s.curves.push(Curve::Line {
                        origin: points[start],
                        direction: unit(sub(points[end], points[start])).unwrap(),
                    });
                    s.edges.push(Edge {
                        start,
                        end,
                        curve: s.curves.len() - 1,
                        forward: true,
                    });
                    s.edges.len() - 1
                });
                uses.push((e, from == start));
            }
            s.surfaces.push(Surface::Plane {
                origin: points[ring[0]],
                normal,
                u: unit(sub(points[ring[1]], points[ring[0]])).unwrap(),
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
        s.voids.push(Vec::new());
        s
    }

    const SIDES: [(V3, [usize; 4]); 6] = [
        ([0.0, 0.0, -1.0], [0, 3, 2, 1]),
        ([0.0, 0.0, 1.0], [4, 5, 6, 7]),
        ([0.0, -1.0, 0.0], [0, 1, 5, 4]),
        ([1.0, 0.0, 0.0], [1, 2, 6, 5]),
        ([0.0, 1.0, 0.0], [2, 3, 7, 6]),
        ([-1.0, 0.0, 0.0], [3, 0, 4, 7]),
    ];

    fn corners(l: f64, w: f64, h: f64) -> Vec<V3> {
        let at = |i: usize| {
            [
                [0.0, l][(i & 1) ^ ((i >> 1) & 1)],
                [0.0, w][(i >> 1) & 1],
                [0.0, h][i >> 2],
            ]
        };
        (0..8).map(at).collect()
    }

    fn block(l: f64, w: f64, h: f64) -> Solid {
        let faces: Vec<(V3, &[usize])> = SIDES.iter().map(|(n, ring)| (*n, &ring[..])).collect();
        flat(&corners(l, w, h), &faces)
    }

    /// The block with its top face divided in two by an edge from a point on its front edge
    /// (`along` of the way) to the middle of its back edge.
    fn divided(l: f64, w: f64, h: f64, along: f64) -> Solid {
        let mut points = corners(l, w, h);
        points.push([l * along, 0.0, h]);
        points.push([l / 2.0, w, h]);
        let faces: Vec<(V3, &[usize])> = vec![
            (SIDES[0].0, &SIDES[0].1),
            (SIDES[1].0, &[4, 8, 9, 7]),
            (SIDES[1].0, &[8, 5, 6, 9]),
            (SIDES[2].0, &[0, 1, 5, 8, 4]),
            (SIDES[3].0, &SIDES[3].1),
            (SIDES[4].0, &[2, 3, 7, 9, 6]),
            (SIDES[5].0, &SIDES[5].1),
        ];
        flat(&points, &faces)
    }

    /// Two blocks in one shell that touch along the vertical edge at x = 10, y = 10: written with
    /// an edge of their own each they are two pieces, with that edge shared one.
    #[test]
    fn pieces_of_a_solid() {
        assert_eq!(block(10.0, 10.0, 10.0).pieces(), 1);
        let mut points = corners(10.0, 10.0, 10.0);
        points.extend(
            corners(10.0, 10.0, 10.0)
                .iter()
                .map(|p| [p[0] + 10.0, p[1] + 10.0, p[2]]),
        );
        let rings: Vec<[usize; 4]> = SIDES
            .iter()
            .map(|(_, r)| *r)
            .chain(SIDES.iter().map(|(_, r)| r.map(|i| i + 8)))
            .collect();
        let faces: Vec<(V3, &[usize])> = rings
            .iter()
            .enumerate()
            .map(|(i, r)| (SIDES[i % 6].0, &r[..]))
            .collect();
        let apart = flat(&points, &faces);
        assert_eq!((apart.solids.len(), apart.pieces()), (1, 2));
        // the second block's corners on the edge are the first one's: the edge is shared
        let same = |i: usize| match i {
            8 => 2,
            12 => 6,
            _ => i,
        };
        let shared: Vec<[usize; 4]> = rings.iter().map(|r| r.map(same)).collect();
        let faces: Vec<(V3, &[usize])> = shared
            .iter()
            .enumerate()
            .map(|(i, r)| (SIDES[i % 6].0, &r[..]))
            .collect();
        assert_eq!(flat(&points, &faces).pieces(), 1);
    }

    /// Dividing a face leaves the outlines of the surfaces as they are; any other shape has
    /// other outlines.
    #[test]
    fn outlines_tell_a_divided_face_from_another_shape() {
        let whole = block(30.0, 20.0, 10.0);
        assert_eq!(corners(30.0, 20.0, 10.0)[6], [30.0, 20.0, 10.0]);
        // six planes, each with four runs of edges
        let of = outline(&whole);
        assert_eq!(of.len(), 6);
        assert!(of
            .values()
            .all(|runs| runs.len() == 4 && runs.values().all(|ends| ends.len() == 2)));
        let cut = divided(30.0, 20.0, 10.0, 0.5);
        assert_eq!((whole.faces.len(), cut.faces.len()), (6, 7));
        assert!(!same_records(&whole, &cut));
        assert!(same_records(&whole, &block(30.0, 20.0, 10.0)));
        assert_eq!(outline(&cut), of);
        // wherever the dividing edge runs
        assert_eq!(outline(&divided(30.0, 20.0, 10.0, 0.2)), of);
        // names on faces are no part of it
        let mut named = whole.clone();
        named.faces[0].blends.push((7, 1));
        assert!(same_records(&whole, &named));
        // another size, a face turned over, a face moved: other outlines
        assert_ne!(outline(&block(30.0, 20.0, 10.5)), of);
        assert_ne!(outline(&divided(30.0, 20.0, 10.5, 0.5)), of);
        let mut turned = whole.clone();
        turned.faces[1].forward = false;
        assert_ne!(outline(&turned), of);
        // a step in the top (the part beyond the dividing edge lowered by 2) is another
        // shape, although every face but the riser lies on a plane of the block or beside it
        let mut points = corners(30.0, 20.0, 10.0);
        for p in [5, 6] {
            points[p][2] = 8.0;
        }
        points.extend([
            [15.0, 0.0, 10.0],
            [15.0, 20.0, 10.0],
            [15.0, 0.0, 8.0],
            [15.0, 20.0, 8.0],
        ]);
        let stepped = flat(
            &points,
            &[
                (SIDES[0].0, &SIDES[0].1),
                (SIDES[1].0, &[4, 8, 9, 7]),
                (SIDES[1].0, &[10, 5, 6, 11]),
                (SIDES[3].0, &[8, 10, 11, 9]),
                (SIDES[2].0, &[0, 1, 5, 10, 8, 4]),
                (SIDES[3].0, &SIDES[3].1),
                (SIDES[4].0, &[2, 3, 7, 9, 11, 6]),
                (SIDES[5].0, &SIDES[5].1),
            ],
        );
        let lower = outline(&stepped);
        assert_ne!(lower, of);
        // the sides it shares with the block have the block's outlines
        let shared =
            |runs: &&String| runs.starts_with("plane [0, 0, -1") || runs.starts_with("plane [-1");
        assert_eq!(lower.keys().filter(shared).count(), 2);
        assert!(lower
            .iter()
            .filter(|(k, _)| shared(k))
            .all(|(k, runs)| of.get(k) == Some(runs)));
    }
}
