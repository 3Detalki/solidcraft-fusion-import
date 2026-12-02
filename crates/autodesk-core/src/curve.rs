//! Planar spline curves of a sketch (docs/inventor/FORMAT.md "Sketch", docs/inventor/MAPPING.md "Ellipses and
//! splines"): the curve as stored, an ellipse as such a curve, and the numerical work the
//! profile regions need on them.

use crate::geom::{hypot, V2};
use std::f64::consts::{FRAC_PI_2, TAU};

/// A B-spline curve in a sketch plane: `points.len() + degree + 1` knots, and one weight per
/// point when it is rational (none: all 1).
#[derive(Debug, Clone, PartialEq)]
pub struct Nurbs {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub weights: Vec<f64>,
    pub points: Vec<V2>,
}

/// The most control points SolidCraft's `sketch.spline.control_knots` takes, and its degrees.
pub const MAX_POINTS: usize = 500;
pub const MAX_DEGREE: usize = 9;

fn span(degree: usize, knots: &[f64], count: usize, t: f64) -> usize {
    if t >= knots[count] {
        // the last span that has a length
        let mut s = count - 1;
        while s > degree && knots[s] >= knots[s + 1] {
            s -= 1;
        }
        return s;
    }
    let (mut lo, mut hi) = (degree, count);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if knots[mid] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

fn de_boor(degree: usize, knots: &[f64], ctrl: &[[f64; 3]], t: f64) -> [f64; 3] {
    let s = span(degree, knots, ctrl.len(), t);
    let mut d = [[0.0; 3]; MAX_DEGREE + 1];
    d[..=degree].copy_from_slice(&ctrl[s - degree..=s]);
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = s - degree + j;
            let den = knots[i + degree - r + 1] - knots[i];
            let a = if den == 0.0 {
                0.0
            } else {
                (t - knots[i]) / den
            };
            for q in 0..3 {
                d[j][q] = (1.0 - a) * d[j - 1][q] + a * d[j][q];
            }
        }
    }
    d[degree]
}

/// The control points and knots of the derivative of a B-spline.
fn derivative(degree: usize, knots: &[f64], ctrl: &[[f64; 3]]) -> (Vec<f64>, Vec<[f64; 3]>) {
    if degree == 0 || ctrl.len() < 2 {
        return (vec![knots[0], knots[knots.len() - 1]], vec![[0.0; 3]]);
    }
    let out = (0..ctrl.len() - 1)
        .map(|i| {
            let den = knots[i + degree + 1] - knots[i + 1];
            let f = if den == 0.0 { 0.0 } else { degree as f64 / den };
            [
                f * (ctrl[i + 1][0] - ctrl[i][0]),
                f * (ctrl[i + 1][1] - ctrl[i][1]),
                f * (ctrl[i + 1][2] - ctrl[i][2]),
            ]
        })
        .collect();
    (knots[1..knots.len() - 1].to_vec(), out)
}

impl Nurbs {
    /// Why SolidCraft's sketch cannot be given this curve as it is, or `None`.
    pub fn refused(&self) -> Option<String> {
        let (n, p) = (self.points.len(), self.degree);
        if p == 0 || p > MAX_DEGREE {
            return Some(format!(
                "a spline of degree {p}, and SolidCraft's sketch takes degrees 1 to {MAX_DEGREE}"
            ));
        }
        if n < p + 1
            || self.knots.len() != n + p + 1
            || !(self.weights.is_empty() || self.weights.len() == n)
        {
            return Some("a spline whose knots and control points do not fit together".into());
        }
        if n > MAX_POINTS {
            return Some(format!("a spline of {n} control points, and SolidCraft's sketch takes {MAX_POINTS} at most"));
        }
        let finite = self
            .knots
            .iter()
            .chain(&self.weights)
            .chain(self.points.iter().flatten())
            .all(|v| v.is_finite());
        if !finite || self.knots.windows(2).any(|w| w[1] < w[0]) {
            return Some("a spline whose numbers cannot be read".into());
        }
        let (first, last) = (self.knots[0], self.knots[n + p]);
        if last <= first
            || self.knots[..=p].iter().any(|&k| k != first)
            || self.knots[n..].iter().any(|&k| k != last)
        {
            return Some("a spline whose knots do not start and end at its ends, which SolidCraft's sketch cannot be given".into());
        }
        let inner = &self.knots[p + 1..n];
        if (0..inner.len()).any(|i| i + p < inner.len() && inner[i + p] == inner[i]) {
            return Some(
                "a spline with a break in it, which SolidCraft's sketch cannot be given".into(),
            );
        }
        if !self.weights.is_empty() {
            if self.weights.iter().any(|&w| w <= 0.0) {
                return Some("a spline with a weight that is not positive".into());
            }
            if p != 2 {
                return Some(format!("a spline of degree {p} with weights, which SolidCraft's sketch cannot be given"));
            }
        }
        None
    }

    pub fn range(&self) -> (f64, f64) {
        (self.knots[0], self.knots[self.knots.len() - 1])
    }

    fn homogeneous(&self) -> Vec<[f64; 3]> {
        self.points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let w = self.weights.get(i).copied().unwrap_or(1.0);
                [p[0] * w, p[1] * w, w]
            })
            .collect()
    }

    pub fn at(&self, t: f64) -> V2 {
        let h = de_boor(self.degree, &self.knots, &self.homogeneous(), t);
        [h[0] / h[2], h[1] / h[2]]
    }

    /// The same curve with every point moved by `f` (a rigid motion or a scaling).
    pub fn moved(&self, f: impl Fn(V2) -> V2) -> Nurbs {
        Nurbs {
            points: self.points.iter().map(|&p| f(p)).collect(),
            ..self.clone()
        }
    }

    /// The piece of an ellipse from the angle `from` on by `sweep` (counter-clockwise, at most a
    /// full turn): centre, unit direction of the first half-axis, the two half-axes. A point of
    /// it is centre + a cos t · dir + b sin t · (dir turned a quarter to the left). Exact, as a
    /// rational spline of degree 2 with a piece per quarter turn at most.
    pub fn ellipse(centre: V2, dir: V2, a: f64, b: f64, from: f64, sweep: f64) -> Nurbs {
        let sweep = sweep.clamp(0.0, TAU);
        let pieces = ((sweep / FRAC_PI_2) - 1e-9).ceil().clamp(1.0, 4.0) as usize;
        let step = sweep / pieces as f64;
        let w = (step / 2.0).cos();
        let at = |t: f64, r: f64| {
            let (x, y) = (a * r * t.cos(), b * r * t.sin());
            [
                centre[0] + x * dir[0] - y * dir[1],
                centre[1] + x * dir[1] + y * dir[0],
            ]
        };
        let mut out = Nurbs {
            degree: 2,
            knots: vec![0.0; 3],
            weights: vec![1.0],
            points: vec![at(from, 1.0)],
        };
        for k in 0..pieces {
            let t = from + step * k as f64;
            out.points.push(at(t + step / 2.0, 1.0 / w));
            out.points.push(at(t + step, 1.0));
            out.weights.extend([w, 1.0]);
            let knot = (k + 1) as f64 / pieces as f64;
            out.knots.extend([knot, knot]);
        }
        out.knots.push(1.0);
        out
    }
}

/// A spline prepared for the work on regions: evaluation with derivatives and a table of
/// points along it.
#[derive(Debug, Clone, PartialEq)]
pub struct Flat {
    pub curve: Nurbs,
    ctrl: [Vec<[f64; 3]>; 3],
    knots: [Vec<f64>; 3],
    ts: Vec<f64>,
    ps: Vec<V2>,
    /// length along the chords up to each table point
    run: Vec<f64>,
    /// how far the curve may leave each chord
    sag: Vec<f64>,
    /// (min x, min y, max x, max y) of the control points
    pub bbox: [f64; 4],
    size: f64,
}

impl Flat {
    /// `curve` must have passed [`Nurbs::refused`].
    pub fn new(curve: Nurbs) -> Flat {
        let h = curve.homogeneous();
        let (k1, c1) = derivative(curve.degree, &curve.knots, &h);
        let (k2, c2) = derivative(curve.degree.saturating_sub(1), &k1, &c1);
        let mut bbox = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in &curve.points {
            bbox = [
                bbox[0].min(p[0]),
                bbox[1].min(p[1]),
                bbox[2].max(p[0]),
                bbox[3].max(p[1]),
            ];
        }
        let mut flat = Flat {
            ctrl: [h, c1, c2],
            knots: [curve.knots.clone(), k1, k2],
            ts: Vec::new(),
            ps: Vec::new(),
            run: Vec::new(),
            sag: Vec::new(),
            bbox,
            size: hypot(bbox[2] - bbox[0], bbox[3] - bbox[1]).max(f64::MIN_POSITIVE),
            curve,
        };
        let per_span = 2 * flat.curve.degree + 2;
        let mut ts = Vec::new();
        let knots = &flat.curve.knots;
        for w in knots.windows(2) {
            if w[1] > w[0] {
                ts.extend((0..per_span).map(|i| w[0] + (w[1] - w[0]) * i as f64 / per_span as f64));
            }
        }
        ts.push(knots[knots.len() - 1]);
        crate::budget::spend(ts.len() * flat.curve.degree);
        flat.ps = ts.iter().map(|&t| flat.at(t)).collect();
        let mut run = vec![0.0];
        for i in 1..ts.len() {
            let chord = hypot(
                flat.ps[i][0] - flat.ps[i - 1][0],
                flat.ps[i][1] - flat.ps[i - 1][1],
            );
            run.push(run[i - 1] + chord);
            let m = flat.at((ts[i - 1] + ts[i]) / 2.0);
            let mid = [
                (flat.ps[i][0] + flat.ps[i - 1][0]) / 2.0,
                (flat.ps[i][1] + flat.ps[i - 1][1]) / 2.0,
            ];
            flat.sag
                .push(2.0 * hypot(m[0] - mid[0], m[1] - mid[1]) + 1e-12 * flat.size);
        }
        flat.ts = ts;
        flat.run = run;
        flat
    }

    pub fn range(&self) -> (f64, f64) {
        (self.ts[0], self.ts[self.ts.len() - 1])
    }

    /// Does it end where it starts?
    pub fn closed(&self) -> bool {
        let (a, z) = (self.ps[0], self.ps[self.ps.len() - 1]);
        hypot(a[0] - z[0], a[1] - z[1]) <= 1e-9 * self.size
    }

    pub fn samples(&self) -> usize {
        self.ts.len()
    }

    fn rational(&self, order: usize, t: f64) -> [f64; 3] {
        let degree = self.curve.degree.saturating_sub(order);
        if order > self.curve.degree {
            return [0.0; 3];
        }
        de_boor(degree, &self.knots[order], &self.ctrl[order], t)
    }

    pub fn at(&self, t: f64) -> V2 {
        let h = self.rational(0, t);
        [h[0] / h[2], h[1] / h[2]]
    }

    /// Point, first and second derivative by the parameter.
    pub fn derivatives(&self, t: f64) -> (V2, V2, V2) {
        let (h, h1, h2) = (
            self.rational(0, t),
            self.rational(1, t),
            self.rational(2, t),
        );
        let c = [h[0] / h[2], h[1] / h[2]];
        let d1 = [(h1[0] - h1[2] * c[0]) / h[2], (h1[1] - h1[2] * c[1]) / h[2]];
        let d2 = [
            (h2[0] - 2.0 * h1[2] * d1[0] - h2[2] * c[0]) / h[2],
            (h2[1] - 2.0 * h1[2] * d1[1] - h2[2] * c[1]) / h[2],
        ];
        (c, d1, d2)
    }

    /// Unit direction at `t`, towards rising parameters.
    pub fn tangent(&self, t: f64) -> V2 {
        let (_, d, _) = self.derivatives(t);
        let len = hypot(d[0], d[1]);
        if len > 1e-9 * self.size / (self.ts[self.ts.len() - 1] - self.ts[0]) {
            return [d[0] / len, d[1] / len];
        }
        // no speed there (control points that fall together): the direction just beside it
        let (lo, hi) = self.range();
        let h = 1e-6 * (hi - lo);
        let (a, b) = (self.at((t - h).max(lo)), self.at((t + h).min(hi)));
        let len = hypot(b[0] - a[0], b[1] - a[1]).max(f64::MIN_POSITIVE);
        [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
    }

    /// Positive where it bends to the left on the way to rising parameters.
    pub fn curvature(&self, t: f64) -> f64 {
        let (_, d1, d2) = self.derivatives(t);
        let speed = hypot(d1[0], d1[1]);
        if speed <= 0.0 {
            return 0.0;
        }
        (d1[0] * d2[1] - d1[1] * d2[0]) / (speed * speed * speed)
    }

    fn interval(&self, t: f64) -> usize {
        let i = self.ts.partition_point(|&x| x <= t);
        i.clamp(1, self.ts.len() - 1) - 1
    }

    /// Length along the curve from the parameter `a` to `b` (by its chords: for tolerances).
    pub fn length(&self, a: f64, b: f64) -> f64 {
        let along = |t: f64| {
            let i = self.interval(t);
            let f = ((t - self.ts[i]) / (self.ts[i + 1] - self.ts[i])).clamp(0.0, 1.0);
            self.run[i] + f * (self.run[i + 1] - self.run[i])
        };
        (along(b) - along(a)).abs()
    }

    /// The point of the curve between the parameters `a` and `b` nearest to `p`: (parameter,
    /// distance).
    pub fn nearest(&self, p: V2, a: f64, b: f64) -> (f64, f64) {
        let (a, b) = (a.min(b), a.max(b));
        let d = |q: V2| hypot(q[0] - p[0], q[1] - p[1]);
        let (first, last) = (self.interval(a), self.interval(b));
        crate::budget::spend((last - first + 1) / 8 + 1);
        // the nearest chord: its distance less its sag bounds the curve's from below
        let mut order: Vec<(f64, usize)> = (first..=last)
            .map(|i| {
                let (s, e) = (self.ps[i], self.ps[i + 1]);
                let (dx, dy) = (e[0] - s[0], e[1] - s[1]);
                let l2 = dx * dx + dy * dy;
                let f = if l2 > 0.0 {
                    (((p[0] - s[0]) * dx + (p[1] - s[1]) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (d([s[0] + f * dx, s[1] + f * dy]) - self.sag[i], i)
            })
            .collect();
        order.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut best = (a, d(self.at(a)));
        let end = d(self.at(b));
        if end < best.1 {
            best = (b, end);
        }
        for &(bound, i) in order.iter().take(6) {
            if bound > best.1 {
                break;
            }
            let (lo, hi) = (self.ts[i].max(a), self.ts[i + 1].min(b));
            if hi < lo {
                continue;
            }
            // where the way to the point is square to the curve: by halving, then Newton
            let g = |t: f64| {
                let (c, d1, _) = self.derivatives(t);
                (c[0] - p[0]) * d1[0] + (c[1] - p[1]) * d1[1]
            };
            let (mut l, mut h) = (lo, hi);
            let (gl, gh) = (g(l), g(h));
            let t = if gl >= 0.0 {
                l
            } else if gh <= 0.0 {
                h
            } else {
                for _ in 0..60 {
                    let m = (l + h) / 2.0;
                    if g(m) < 0.0 {
                        l = m;
                    } else {
                        h = m;
                    }
                }
                (l + h) / 2.0
            };
            let dist = d(self.at(t));
            if dist < best.1 {
                best = (t, dist);
            }
        }
        best
    }

    /// The parameters where `g`, a function of the place, is zero along the curve: where it
    /// changes sign between two table points, and, with `touch`, where it comes within that
    /// of zero without crossing (`slope` is how `g` changes along a direction at a place).
    pub fn zeros(
        &self,
        g: &dyn Fn(V2) -> f64,
        touch: Option<(f64, &dyn Fn(V2, V2) -> f64)>,
    ) -> Vec<f64> {
        crate::budget::spend(self.ts.len() / 8 + 1);
        let mut out = Vec::new();
        let values: Vec<f64> = self.ps.iter().map(|&p| g(p)).collect();
        let last = self.ts.len() - 1;
        for i in 0..last {
            let (g0, g1) = (values[i], values[i + 1]);
            if g0 == 0.0 {
                out.push(self.ts[i]);
                continue;
            }
            if g1 == 0.0 {
                if i + 1 == last {
                    out.push(self.ts[last]);
                }
                continue;
            }
            let (mut l, mut h) = (self.ts[i], self.ts[i + 1]);
            if (g0 < 0.0) != (g1 < 0.0) {
                for _ in 0..60 {
                    let m = (l + h) / 2.0;
                    if (g(self.at(m)) < 0.0) == (g0 < 0.0) {
                        l = m;
                    } else {
                        h = m;
                    }
                }
                out.push((l + h) / 2.0);
                continue;
            }
            let Some((touch, slope)) = touch else {
                continue;
            };
            // (`g` is a distance: it changes by no more than the way along the curve)
            if g0.abs().min(g1.abs()) > touch + self.sag[i] + (self.run[i + 1] - self.run[i]) {
                continue;
            }
            // the same sign at both ends: it may come nearest in between
            let s = |t: f64| {
                let (c, d1, _) = self.derivatives(t);
                slope(c, d1) * g0.signum()
            };
            let (sl, sh) = (s(l), s(h));
            if sl <= 0.0 && sh >= 0.0 && sl < sh {
                for _ in 0..60 {
                    let m = (l + h) / 2.0;
                    if s(m) < 0.0 {
                        l = m;
                    } else {
                        h = m;
                    }
                }
                let t = (l + h) / 2.0;
                let again = out
                    .last()
                    .is_some_and(|&o: &f64| (o - t).abs() <= 1e-9 * (self.ts[last] - self.ts[0]));
                if g(self.at(t)).abs() <= touch && !again {
                    out.push(t);
                }
            }
        }
        out
    }

    /// Its share of the signed area of a loop on the way from the parameter `a` to `b`.
    pub fn area(&self, a: f64, b: f64) -> f64 {
        const X: [f64; 5] = [
            -0.906_179_845_938_664,
            -0.538_469_310_105_683_1,
            0.0,
            0.538_469_310_105_683_1,
            0.906_179_845_938_664,
        ];
        const W: [f64; 5] = [
            0.236_926_885_056_189_1,
            0.478_628_670_499_366_5,
            0.568_888_888_888_888_9,
            0.478_628_670_499_366_5,
            0.236_926_885_056_189_1,
        ];
        let (lo, hi) = (a.min(b), a.max(b));
        let mut sum = 0.0;
        for i in self.interval(lo)..=self.interval(hi) {
            let (u, v) = (self.ts[i].max(lo), self.ts[i + 1].min(hi));
            if v <= u {
                continue;
            }
            for (x, w) in X.iter().zip(W) {
                let (c, d, _) = self.derivatives((u + v) / 2.0 + (v - u) / 2.0 * x);
                sum += w * (v - u) / 2.0 * (c[0] * d[1] - c[1] * d[0]) / 2.0;
            }
        }
        if b < a {
            -sum
        } else {
            sum
        }
    }

    /// The points this curve and `other` have in common; curves that only come within `touch`
    /// of each other meet in a point between them.
    pub fn meets(&self, other: &Flat, touch: f64) -> Vec<V2> {
        let mut out: Vec<V2> = Vec::new();
        let mut near_misses = 0;
        crate::budget::spend(self.sag.len() * other.sag.len() / 16 + 1);
        for i in 0..self.sag.len() {
            let (a0, a1) = (self.ps[i], self.ps[i + 1]);
            let pad_a = self.sag[i] + touch;
            let box_a = [
                a0[0].min(a1[0]) - pad_a,
                a0[1].min(a1[1]) - pad_a,
                a0[0].max(a1[0]) + pad_a,
                a0[1].max(a1[1]) + pad_a,
            ];
            if box_a[0] > other.bbox[2]
                || box_a[2] < other.bbox[0]
                || box_a[1] > other.bbox[3]
                || box_a[3] < other.bbox[1]
            {
                continue;
            }
            for j in 0..other.sag.len() {
                let (b0, b1) = (other.ps[j], other.ps[j + 1]);
                let pad = other.sag[j];
                if b0[0].min(b1[0]) - pad > box_a[2]
                    || b0[0].max(b1[0]) + pad < box_a[0]
                    || b0[1].min(b1[1]) - pad > box_a[3]
                    || b0[1].max(b1[1]) + pad < box_a[1]
                {
                    continue;
                }
                // Newton on both parameters from the middles of the two chords
                let (ul, uh, vl, vh) = (self.ts[i], self.ts[i + 1], other.ts[j], other.ts[j + 1]);
                let (mut u, mut v) = ((ul + uh) / 2.0, (vl + vh) / 2.0);
                let mut found = None;
                for _ in 0..24 {
                    let (p, dp, _) = self.derivatives(u);
                    let (q, dq, _) = other.derivatives(v);
                    let f = [p[0] - q[0], p[1] - q[1]];
                    if hypot(f[0], f[1]) <= 1e-13 * self.size.max(other.size) {
                        found = Some(p);
                        break;
                    }
                    let det = -dp[0] * dq[1] + dq[0] * dp[1];
                    if det.abs() <= 1e-12 * hypot(dp[0], dp[1]) * hypot(dq[0], dq[1]) {
                        break;
                    }
                    let du = (-f[0] * -dq[1] + -dq[0] * f[1]) / det;
                    let dv = (dp[0] * -f[1] + f[0] * dp[1]) / det;
                    u = (u + du)
                        .clamp(ul - (uh - ul), uh + (uh - ul))
                        .clamp(self.ts[0], self.ts[self.ts.len() - 1]);
                    v = (v + dv)
                        .clamp(vl - (vh - vl), vh + (vh - vl))
                        .clamp(other.ts[0], other.ts[other.ts.len() - 1]);
                }
                let slack = |l: f64, h: f64| 1e-9 * (h - l);
                if let Some(p) = found {
                    if u >= ul - slack(ul, uh)
                        && u <= uh + slack(ul, uh)
                        && v >= vl - slack(vl, vh)
                        && v <= vh + slack(vl, vh)
                    {
                        out.push(p);
                    }
                    continue;
                }
                // no crossing found: do they touch here?
                if near_misses >= 64 {
                    continue;
                }
                near_misses += 1;
                let mut u = (ul + uh) / 2.0;
                let mut gap = f64::INFINITY;
                let mut q = other.at((vl + vh) / 2.0);
                for _ in 0..8 {
                    let (nu, _) = self.nearest(q, ul, uh);
                    u = nu;
                    let (nv, d) = other.nearest(self.at(u), vl, vh);
                    q = other.at(nv);
                    if (gap - d).abs() <= 1e-3 * touch {
                        gap = d;
                        break;
                    }
                    gap = d;
                }
                if gap <= touch {
                    let p = self.at(u);
                    out.push([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bezier() -> Nurbs {
        Nurbs {
            degree: 3,
            knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            weights: Vec::new(),
            points: vec![[0.0, 0.0], [10.0, 30.0], [40.0, 30.0], [60.0, 0.0]],
        }
    }

    #[test]
    fn a_quarter_of_an_ellipse_is_exact() {
        let e = Nurbs::ellipse([1.0, 2.0], [0.0, 1.0], 40.0, 30.0, 0.3, 4.0);
        assert_eq!(e.refused(), None);
        assert_eq!(e.points.len(), 7);
        let (lo, hi) = e.range();
        for k in 0..=40 {
            let p = e.at(lo + (hi - lo) * k as f64 / 40.0);
            // back into the ellipse's own axes
            let (x, y) = (p[1] - 2.0, -(p[0] - 1.0));
            assert!(((x / 40.0).powi(2) + (y / 30.0).powi(2) - 1.0).abs() < 1e-12);
        }
        let whole = Flat::new(Nurbs::ellipse([0.0, 0.0], [1.0, 0.0], 40.0, 30.0, 0.0, TAU));
        assert!(whole.closed());
        let (lo, hi) = whole.range();
        assert!((whole.area(lo, hi) - std::f64::consts::PI * 1200.0).abs() < 1e-6);
        assert!((whole.curvature(lo) - 40.0 / 900.0).abs() < 1e-9);
    }

    #[test]
    fn what_solidcraft_cannot_be_given() {
        let mut c = bezier();
        assert_eq!(c.refused(), None);
        c.weights = vec![1.0, 2.0, 1.0, 1.0];
        assert!(c.refused().unwrap().contains("degree 3 with weights"));
        let mut c = bezier();
        c.knots[0] = -1.0;
        assert!(c.refused().unwrap().contains("do not start and end"));
        let mut c = bezier();
        c.knots.pop();
        assert!(c.refused().unwrap().contains("do not fit"));
    }

    #[test]
    fn points_tangents_and_the_nearest_point() {
        let f = Flat::new(bezier());
        let (p, d1, _) = f.derivatives(0.0);
        assert_eq!((p, d1), ([0.0, 0.0], [30.0, 90.0]));
        let mid = f.at(0.5);
        let (t, d) = f.nearest([mid[0] + 0.0, mid[1] + 1.0], 0.0, 1.0);
        assert!((t - 0.5).abs() < 0.05 && d <= 1.0 + 1e-12);
        let (t, d) = f.nearest(f.at(0.37), 0.0, 1.0);
        assert!((t - 0.37).abs() < 1e-9 && d < 1e-9);
        // with the way back along the x axis it is the outline of the area under it, clockwise
        let area = f.area(0.0, 1.0);
        assert!((area + 945.0).abs() < 1e-9, "{area}");
    }

    #[test]
    fn where_it_crosses_a_line_and_another_spline() {
        let f = Flat::new(bezier());
        let zeros = f.zeros(&|p| p[1] - 10.0, None);
        assert_eq!(zeros.len(), 2);
        for t in zeros {
            assert!((f.at(t)[1] - 10.0).abs() < 1e-9);
        }
        // touching the line through its top
        let top = f.zeros(&|p| p[1] - 22.5, Some((1e-6, &|_, d| d[1])));
        assert_eq!(top.len(), 1);
        let other = Flat::new(bezier().moved(|p| [p[0], 20.0 - p[1]]));
        let common = f.meets(&other, 1e-6);
        assert_eq!(common.len(), 2, "{common:?}");
        for p in common {
            assert!((p[1] - 10.0).abs() < 1e-9);
        }
    }
}
