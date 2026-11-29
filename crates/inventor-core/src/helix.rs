//! Helix curves of the stored solid and the surfaces swept along them (FORMAT.md "Helix curves
//! and surfaces"), turned into B-splines: STEP has no helix. A helix is no B-spline, so each of
//! these is an approximation; how far it may be off is measured here and carried as the
//! spline's `tolerance` (MAPPING.md "The stored solid as STEP").

use crate::brep::{basis, Curve, SplineSurface};
use crate::geom::{add, cross, dot, mul, V3};
use std::f64::consts::{PI, TAU};

/// How far (mm) a helix curve or surface written as a B-spline is allowed to be from the true
/// one. The splines are made finer until their measured error is below this.
pub const FIT: f64 = 1e-7;

/// The degree of the B-splines that stand for cosine and sine.
const DEGREE: usize = 7;

/// The most knot spans one spline gets; beyond that its error is what it is (and is carried).
const MOST_SPANS: usize = 60_000;

/// The numbers of a helix as stored (lengths in the file's unit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stored {
    /// The parameter range: the angle in radians.
    pub range: (f64, f64),
    pub centre: V3,
    /// Where the helix is at angle 0 and at a quarter turn, seen from `centre`.
    pub major: V3,
    pub minor: V3,
    /// The advance of one turn.
    pub pitch: V3,
    /// 0 in every record seen.
    pub taper: f64,
    pub axis: V3,
}

/// A circular helix: point(t) = centre + cos t · major + sin t · minor + t / 2π · pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Helix {
    pub range: (f64, f64),
    pub centre: V3,
    pub major: V3,
    pub minor: V3,
    pub pitch: V3,
    /// Unit vector along the axis.
    pub axis: V3,
    pub radius: f64,
}

impl Stored {
    /// The helix, lengths times `scale`; `Err` says why it is not one this module can write.
    pub fn helix(&self, scale: f64) -> Result<Helix, &'static str> {
        if self.taper != 0.0 {
            return Err("tapered");
        }
        let radius = dot(self.major, self.major).sqrt();
        let length = dot(self.axis, self.axis).sqrt();
        if !(radius > 0.0) || !(length > 0.0) || !(self.range.1 > self.range.0) {
            return Err("no helix");
        }
        let axis = mul(self.axis, 1.0 / length);
        let small = 1e-9 * radius;
        let across = cross(self.pitch, axis);
        let round = (dot(self.minor, self.minor).sqrt() - radius).abs() <= small
            && dot(self.major, self.minor).abs() <= small * radius
            && dot(self.major, axis).abs() <= small
            && dot(self.minor, axis).abs() <= small;
        let along = dot(across, across).sqrt() <= 1e-9 * dot(self.pitch, self.pitch).sqrt();
        if !round || !along {
            return Err("not a circular helix about its axis");
        }
        Ok(Helix {
            range: self.range,
            centre: mul(self.centre, scale),
            major: mul(self.major, scale),
            minor: mul(self.minor, scale),
            pitch: mul(self.pitch, scale),
            axis,
            radius: radius * scale,
        })
    }
}

impl Helix {
    pub fn point(&self, t: f64) -> V3 {
        let round = add(mul(self.major, t.cos()), mul(self.minor, t.sin()));
        add(self.centre, add(round, mul(self.pitch, t / TAU)))
    }

    /// 1 when major, minor and axis are a right-handed frame, −1 otherwise.
    fn hand(&self) -> f64 {
        dot(cross(self.major, self.minor), self.axis).signum()
    }
}

/// cos(t + phase) and sin(t + phase) for t in a range as one B-spline of degree [`DEGREE`]:
/// the knots, and per control point its place (the mean of its knots, so that Σ place · basis
/// = t) and the two values. `error` bounds how far (cos, sin) of the spline is from the true
/// pair, as a length on the unit circle.
struct Turn {
    knots: Vec<f64>,
    multiplicities: Vec<usize>,
    places: Vec<f64>,
    cos: Vec<f64>,
    sin: Vec<f64>,
    error: f64,
}

/// The spline through the true values at the places of its control points, with `spans` knot
/// spans of equal width.
fn turn_of(from: f64, to: f64, phase: f64, spans: usize) -> Turn {
    let p = DEGREE;
    let knots: Vec<f64> = (0..=spans)
        .map(|i| from + (to - from) * i as f64 / spans as f64)
        .collect();
    let mut multiplicities = vec![1; spans + 1];
    multiplicities[0] = p + 1;
    multiplicities[spans] = p + 1;
    let full: Vec<f64> = knots
        .iter()
        .zip(&multiplicities)
        .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
        .collect();
    let n = spans + p;
    let places: Vec<f64> = (0..n)
        .map(|j| full[j + 1..=j + p].iter().sum::<f64>() / p as f64)
        .collect();
    // the band of the equations Σ basis_k(place_j) · x_k = value_j: row j, column k at
    // [j][k + p − j]
    let width = 2 * p + 1;
    let mut rows = vec![vec![0.0; width]; n];
    let mut cos: Vec<f64> = places.iter().map(|t| (t + phase).cos()).collect();
    let mut sin: Vec<f64> = places.iter().map(|t| (t + phase).sin()).collect();
    for (j, t) in places.iter().enumerate() {
        let (first, values, _) = basis(&full, p, n, *t);
        for (i, v) in values.iter().enumerate() {
            let k = first + i;
            if k + p >= j && k <= j + p {
                rows[j][k + p - j] = *v;
            }
        }
    }
    // the matrix of a B-spline basis at such places needs no row exchanges
    for k in 0..n {
        for i in k + 1..n.min(k + p + 1) {
            let factor = rows[i][k + p - i] / rows[k][p];
            if factor == 0.0 {
                continue;
            }
            for c in k..n.min(k + p + 1) {
                rows[i][c + p - i] -= factor * rows[k][c + p - k];
            }
            cos[i] -= factor * cos[k];
            sin[i] -= factor * sin[k];
        }
    }
    for k in (0..n).rev() {
        for c in k + 1..n.min(k + p + 1) {
            cos[k] -= rows[k][c + p - k] * cos[c];
            sin[k] -= rows[k][c + p - k] * sin[c];
        }
        cos[k] /= rows[k][p];
        sin[k] /= rows[k][p];
    }
    // measured between the knots; a quarter on top for what lies between the samples
    const SAMPLES: usize = 16;
    let mut worst: f64 = 0.0;
    for pair in knots.windows(2) {
        for i in 0..=SAMPLES {
            let t = pair[0] + (pair[1] - pair[0]) * i as f64 / SAMPLES as f64;
            let (first, values, _) = basis(&full, p, n, t);
            let (mut c, mut s) = (0.0, 0.0);
            for (i, v) in values.iter().enumerate() {
                c += v * cos[first + i];
                s += v * sin[first + i];
            }
            worst = worst
                .max(((c - (t + phase).cos()).powi(2) + (s - (t + phase).sin()).powi(2)).sqrt());
        }
    }
    Turn {
        knots,
        multiplicities,
        places,
        cos,
        sin,
        error: 1.25 * worst + 4.0 * f64::EPSILON,
    }
}

/// As [`turn_of`], with as many spans as it takes to bring the error below `want`.
fn turn(from: f64, to: f64, phase: f64, want: f64) -> Turn {
    // measured: such a spline of degree 7 is off by 5.1 · (span / 2π)⁸ for narrow spans and
    // 7.8 times that power at eight spans a turn
    let want = want.max(1e-13);
    let step = (TAU * (want / 8.0).powf(1.0 / (DEGREE + 1) as f64)).min(PI / 4.0);
    let mut spans = (((to - from) / step).ceil() as usize).clamp(1, MOST_SPANS);
    loop {
        let out = turn_of(from, to, phase, spans);
        if out.error <= want || spans >= MOST_SPANS {
            return out;
        }
        spans = (spans + spans / 4 + 1).min(MOST_SPANS);
    }
}

/// The helix over its range as a B-spline with the same parameter. Its `tolerance` is how far
/// the spline may be from the helix.
pub fn curve(h: &Helix) -> Curve {
    let t = turn(h.range.0, h.range.1, 0.0, FIT / (2.0 * h.radius));
    let points = (0..t.places.len())
        .map(|j| {
            let round = add(mul(h.major, t.cos[j]), mul(h.minor, t.sin[j]));
            add(h.centre, add(round, mul(h.pitch, t.places[j] / TAU)))
        })
        .collect();
    Curve::Spline {
        degree: DEGREE,
        knots: t.knots,
        multiplicities: t.multiplicities,
        points,
        weights: None,
        closed: false,
        tolerance: h.radius * t.error,
    }
}

/// What is carried along the helix: every point of it keeps its distance from the axis and
/// its place in the plane through the axis that turns with the helix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    /// A straight line from the helix: at u it is u · x · (the helix radius) further from the
    /// axis and u · z along it.
    Line { x: f64, z: f64 },
    /// A circle about the helix point: at u it is radius · (−cos(u + angle) outwards +
    /// sin(u + angle) along the axis).
    Circle { radius: f64, angle: f64 },
}

/// The surface a profile sweeps along `h` for u in `u` and the helix angle v in `v`, as a
/// B-spline net in the same parameters (normal ∂/∂u × ∂/∂v). `Err` says why it is not written.
pub fn surface(
    h: &Helix,
    profile: Profile,
    u: (f64, f64),
    v: (f64, f64),
) -> Result<SplineSurface, &'static str> {
    if !(u.1 > u.0) || !(v.1 > v.0) {
        return Err("empty range");
    }
    // per u: the distance from the axis as a factor of the helix radius, and the height
    let (knots_u, multiplicities_u, degree_u, factors, heights, closed, reach, error_u);
    match profile {
        Profile::Line { x, z } => {
            knots_u = vec![u.0, u.1];
            multiplicities_u = vec![2, 2];
            degree_u = 1;
            factors = vec![1.0 + u.0 * x, 1.0 + u.1 * x];
            heights = vec![u.0 * z, u.1 * z];
            closed = false;
            reach = h.radius * factors.iter().fold(0.0f64, |m, f| m.max(f.abs()));
            error_u = 0.0;
        }
        Profile::Circle { radius, angle } => {
            // checked on right-handed frames only (FORMAT.md)
            if h.hand() < 0.0 {
                return Err("left-handed frame");
            }
            if !(radius > 0.0) || u.1 - u.0 > TAU + 1e-9 {
                return Err("no circle");
            }
            let t = turn(u.0, u.1, angle, FIT / (4.0 * radius));
            factors = t.cos.iter().map(|c| 1.0 - radius * c / h.radius).collect();
            heights = t.sin.iter().map(|s| radius * s).collect();
            closed = (u.1 - u.0 - TAU).abs() <= 1e-9;
            reach = h.radius + radius * (1.0 + t.error);
            error_u = radius * t.error * (1.0 + 1e-6);
            knots_u = t.knots;
            multiplicities_u = t.multiplicities;
            degree_u = DEGREE;
        }
    }
    let share = if error_u > 0.0 { 4.0 } else { 2.0 };
    let t = turn(v.0, v.1, 0.0, FIT / (share * reach.max(h.radius)));
    let span = reach * (v.1 - v.0) / (t.knots.len() - 1) as f64;
    let rise = dot(h.pitch, h.axis).abs();
    let fine = if rise > 0.0 {
        ((8.0 * span / rise).ceil() as usize).clamp(4, 64)
    } else {
        4
    };
    let count = [factors.len(), t.places.len()];
    let mut points = Vec::with_capacity(count[0] * count[1]);
    for i in 0..count[0] {
        for j in 0..count[1] {
            let round = add(mul(h.major, t.cos[j]), mul(h.minor, t.sin[j]));
            let along = add(mul(h.pitch, t.places[j] / TAU), mul(h.axis, heights[i]));
            points.push(add(h.centre, add(mul(round, factors[i]), along)));
        }
    }
    Ok(SplineSurface {
        degree: [degree_u, DEGREE],
        knots: [knots_u, t.knots],
        multiplicities: [multiplicities_u, t.multiplicities],
        count,
        points,
        weights: None,
        closed: [closed, false],
        forward: true,
        // around the axis the points are off by at most their distance from it times the
        // error of the turn; the circle adds its own
        tolerance: reach * t.error + error_u,
        // the next turn is a pitch away: a grid finer than that along the helix
        search: [0, fine],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::sub;

    fn stored() -> Stored {
        Stored {
            range: (0.5, 30.0),
            centre: [1.0, 2.0, 3.0],
            major: [0.0, 4.0, 0.0],
            minor: [-4.0, 0.0, 0.0],
            pitch: [0.0, 0.0, 1.5],
            taper: 0.0,
            axis: [0.0, 0.0, 1.0],
        }
    }

    fn distance(a: V3, b: V3) -> f64 {
        let d = sub(a, b);
        dot(d, d).sqrt()
    }

    #[test]
    fn helix_as_spline() {
        let h = stored().helix(10.0).unwrap();
        assert_eq!(h.radius, 40.0);
        // a quarter turn on: a quarter of the pitch higher, at `minor`
        let p = h.point(PI / 2.0);
        assert!(distance(p, [-30.0, 20.0, 30.0 + 15.0 / 4.0]) < 1e-12);
        let c = curve(&h);
        let Curve::Spline {
            knots,
            tolerance,
            points,
            ..
        } = &c
        else {
            panic!()
        };
        assert_eq!((knots[0], knots[knots.len() - 1]), (0.5, 30.0));
        assert!(*tolerance > 0.0 && *tolerance <= FIT, "{tolerance}");
        assert!(points.len() < 120, "{}", points.len());
        // the same parameter, and nowhere further off than it says
        let mut worst: f64 = 0.0;
        for i in 0..=5000 {
            let t = 0.5 + 29.5 * i as f64 / 5000.0;
            worst = worst.max(distance(c.spline_point(t).unwrap(), h.point(t)));
        }
        assert!(
            worst <= *tolerance && worst > *tolerance / 100.0,
            "{worst} {tolerance}"
        );
        assert!(distance(c.spline_point(0.5).unwrap(), h.point(0.5)) < 1e-11);
    }

    #[test]
    fn what_is_no_plain_helix() {
        let with = |change: fn(&mut Stored)| {
            let mut s = stored();
            change(&mut s);
            s.helix(10.0).err()
        };
        assert_eq!(with(|s| s.taper = 0.1), Some("tapered"));
        assert_eq!(
            with(|s| s.minor = [-3.0, 0.0, 0.0]),
            Some("not a circular helix about its axis")
        );
        assert_eq!(
            with(|s| s.pitch = [0.1, 0.0, 1.5]),
            Some("not a circular helix about its axis")
        );
        assert_eq!(with(|s| s.range = (2.0, 2.0)), Some("no helix"));
        assert_eq!(with(|_| ()), None);
    }

    /// The largest distance between the net and `exact` over a grid of parameters.
    fn off(net: &SplineSurface, exact: impl Fn(f64, f64) -> V3) -> f64 {
        let grid = net.grid().unwrap();
        let range = |d: usize| (net.knots[d][0], net.knots[d][net.knots[d].len() - 1]);
        let ((u0, u1), (v0, v1)) = (range(0), range(1));
        let mut worst: f64 = 0.0;
        for i in 0..=60 {
            for j in 0..=600 {
                let (u, v) = (
                    u0 + (u1 - u0) * i as f64 / 60.0,
                    v0 + (v1 - v0) * j as f64 / 600.0,
                );
                worst = worst.max(distance(net.point(&grid, u, v)[0], exact(u, v)));
            }
        }
        worst
    }

    #[test]
    fn line_along_a_helix() {
        // a thread flank: 30° to the radius, 2 mm long
        let h = stored().helix(10.0).unwrap();
        let (x, z) = (30f64.to_radians().cos() / 40.0, -0.5);
        let net = surface(&h, Profile::Line { x, z }, (0.0, 2.0), (0.5, 30.0)).unwrap();
        assert_eq!(
            (net.degree, net.count[0], net.closed),
            ([1, 7], 2, [false, false])
        );
        let exact = |u: f64, v: f64| {
            let out = [-v.sin(), v.cos(), 0.0];
            add(h.point(v), add(mul(out, u * x * 40.0), [0.0, 0.0, u * z]))
        };
        let worst = off(&net, exact);
        assert!(
            worst <= net.tolerance && net.tolerance <= FIT,
            "{worst} {}",
            net.tolerance
        );
        // the normal ∂/∂u × ∂/∂v at the start: out × (around + up), i.e. upwards and outwards
        let grid = net.grid().unwrap();
        let [_, su, sv] = net.point(&grid, 1.0, 0.5);
        let n = cross(su, sv);
        assert!(n[2] > 0.0 && dot(n, [-0.5f64.sin(), 0.5f64.cos(), 0.0]) > 0.0);
    }

    #[test]
    fn circle_along_a_helix() {
        // a spring wire of radius 3 mm; u = 0 lies towards the axis for angle 0
        let h = stored().helix(10.0).unwrap();
        let profile = Profile::Circle {
            radius: 3.0,
            angle: 0.25,
        };
        let net = surface(&h, profile, (-PI, PI), (0.5, 30.0)).unwrap();
        assert_eq!((net.degree, net.closed), ([7, 7], [true, false]));
        let exact = |u: f64, v: f64| {
            let out = [-v.sin(), v.cos(), 0.0];
            let (c, s) = ((u + 0.25).cos(), (u + 0.25).sin());
            add(h.point(v), add(mul(out, -3.0 * c), [0.0, 0.0, 3.0 * s]))
        };
        let worst = off(&net, exact);
        assert!(
            worst <= net.tolerance && net.tolerance <= FIT,
            "{worst} {}",
            net.tolerance
        );
        // closed around the wire, and the normal points away from the helix
        let grid = net.grid().unwrap();
        assert!(distance(net.point(&grid, -PI, 7.0)[0], net.point(&grid, PI, 7.0)[0]) < 1e-9);
        let [p, su, sv] = net.point(&grid, 1.0, 7.0);
        assert!(dot(cross(su, sv), sub(p, h.point(7.0))) > 0.0);
        // a part of the circle is not closed
        let part = surface(&h, profile, (0.0, 1.0), (0.5, 30.0)).unwrap();
        assert_eq!(part.closed, [false, false]);
        assert!(off(&part, exact) <= part.tolerance);
        // a frame the rule was never checked on
        let mut left = stored();
        left.minor = [4.0, 0.0, 0.0];
        let left = left.helix(10.0).unwrap();
        assert_eq!(
            surface(&left, profile, (0.0, 1.0), (0.5, 30.0)),
            Err("left-handed frame")
        );
        assert!(surface(
            &left,
            Profile::Line { x: 0.01, z: 0.5 },
            (0.0, 1.0),
            (0.5, 30.0)
        )
        .is_ok());
    }
}
