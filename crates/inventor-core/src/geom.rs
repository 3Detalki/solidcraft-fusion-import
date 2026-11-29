//! Small vector and polygon helpers. Sketch coordinates are millimetres.

pub type V3 = [f64; 3];
pub type V2 = [f64; 2];

pub const EPS: f64 = 1e-7;

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn near(a: V3, b: V3, tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// The direction of `a` with length one, or `None` when `a` has no length.
pub fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n >= 1e-12).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

/// A number rounded to nine decimals, without a negative zero.
pub fn num(v: f64) -> f64 {
    let r: f64 = format!("{v:.9}").parse().unwrap_or(v);
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

pub fn vec3(a: V3) -> V3 {
    [num(a[0]), num(a[1]), num(a[2])]
}

/// A number as text for an expression: nine decimals at most, no trailing zeros.
pub fn text(v: f64) -> String {
    let s = format!("{:.9}", num(v));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Where a sketch sits in the part: origin (mm), x, y and normal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub x: V3,
    pub y: V3,
    pub normal: V3,
}

impl Frame {
    pub fn world(&self, x: f64, y: f64, h: f64) -> V3 {
        add(
            add(self.origin, mul(self.x, x)),
            add(mul(self.y, y), mul(self.normal, h)),
        )
    }

    pub fn local(&self, p: V3) -> V3 {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y), dot(d, self.normal)]
    }
}

pub fn hypot(x: f64, y: f64) -> f64 {
    x.hypot(y)
}

pub fn inside(poly: &[V2], p: V2) -> bool {
    let [x, y] = p;
    let mut hit = false;
    for i in 0..poly.len() {
        let ([x1, y1], [x2, y2]) = (poly[i], poly[(i + 1) % poly.len()]);
        if (y1 > y) != (y2 > y) && x < x1 + (y - y1) * (x2 - x1) / (y2 - y1) {
            hit = !hit;
        }
    }
    hit
}

/// (min x, min y, max x, max y)
pub fn bbox(poly: &[V2]) -> [f64; 4] {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in poly {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    b
}

pub fn box_in(a: [f64; 4], b: [f64; 4]) -> bool {
    a != b && a[0] >= b[0] - EPS && a[1] >= b[1] - EPS && a[2] <= b[2] + EPS && a[3] <= b[3] + EPS
}

/// Distance from `p` to the nearest edge of the closed polygon.
pub fn edge_distance(poly: &[V2], p: V2) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let ([x1, y1], [x2, y2]) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 < 1e-18 {
            0.0
        } else {
            (((p[0] - x1) * dx + (p[1] - y1) * dy) / l2).clamp(0.0, 1.0)
        };
        best = best.min(hypot(p[0] - x1 - t * dx, p[1] - y1 - t * dy));
    }
    best
}

/// A curve that can bound regions of a sketch, in stored sketch millimetres.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Segment(V2, V2),
    Circle(V2, f64),
    /// Counter-clockwise arc: centre, radius, start and end angle (radians, end > start).
    Arc(V2, f64, f64, f64),
    /// A spline, or an ellipse or a piece of one as a spline.
    Free(std::rc::Rc<crate::curve::Flat>),
}

/// A sum that does not lose what plain addition rounds away (compensated summation), so that
/// the centre of a symmetric outline comes out on its axis of symmetry.
fn sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut total, mut lost) = (0.0f64, 0.0f64);
    for v in values {
        let t = total + v;
        lost += if total.abs() >= v.abs() {
            (total - t) + v
        } else {
            (v - t) + total
        };
        total = t;
    }
    total + lost
}

/// The point inside `outer`, outside every hole and accepted by `free` that keeps the most
/// distance from all of those boundaries, or `None`.
pub fn interior_point(
    outer: &[V2],
    holes: &[Vec<V2>],
    free: &dyn Fn(V2) -> bool,
    margin: f64,
) -> Option<V2> {
    let b = bbox(outer);
    let size = (b[2] - b[0]).max(b[3] - b[1]);
    let n = outer.len() as f64;
    let mut candidates = vec![[
        sum(outer.iter().map(|p| p[0])) / n,
        sum(outer.iter().map(|p| p[1])) / n,
    ]];
    let rings: Vec<&[V2]> = std::iter::once(outer)
        .chain(holes.iter().map(Vec::as_slice))
        .collect();
    for ring in &rings {
        for i in 0..ring.len() {
            let ([x1, y1], [x2, y2]) = (ring[i], ring[(i + 1) % ring.len()]);
            let ln = hypot(x2 - x1, y2 - y1);
            if ln < 1e-9 {
                continue;
            }
            for step in [0.003, 0.01, 0.03, 0.08, 0.2, 0.4] {
                for side in [1.0, -1.0] {
                    candidates.push([
                        (x1 + x2) / 2.0 - side * (y2 - y1) / ln * size * step,
                        (y1 + y2) / 2.0 + side * (x2 - x1) / ln * size * step,
                    ]);
                }
            }
        }
    }
    // A board with thousands of holes has as many rings and twelve candidates for each of
    // their edges: every candidate against every edge took 15 s on one part. The box of a
    // ring tells for nearly all of them that the ring cannot matter, with the same result.
    let boxes: Vec<[f64; 4]> = rings.iter().map(|r| bbox(r)).collect();
    // a point above, below or right of a ring's box is not inside the ring
    let outside_box =
        |b: &[f64; 4], p: V2| p[1] < b[1] || p[1] > b[3] || p[0] > b[2] + 1e-6 * size.max(1.0);
    // no edge of a ring is nearer to a point than its box is
    let box_distance = |b: &[f64; 4], p: V2| {
        let dx = (b[0] - p[0]).max(p[0] - b[2]).max(0.0);
        let dy = (b[1] - p[1]).max(p[1] - b[3]).max(0.0);
        dx.max(dy)
    };
    let mut best = None;
    let mut clearance = margin.max(1e-6 * size);
    for p in candidates {
        let in_hole = || {
            holes
                .iter()
                .zip(&boxes[1..])
                .any(|(h, b)| !outside_box(b, p) && inside(h, p))
        };
        if !inside(outer, p) || in_hole() || !free(p) {
            continue;
        }
        // the least distance to a ring; a ring that cannot be nearer than what is found
        // already is not measured, and nothing more is once the point cannot win
        let mut d = f64::INFINITY;
        for (r, b) in rings.iter().zip(&boxes) {
            if box_distance(b, p) > d + 1e-9 * (1.0 + d) {
                continue;
            }
            d = d.min(edge_distance(r, p));
            if d <= clearance {
                break;
            }
        }
        if d > clearance {
            best = Some(p);
            clearance = d;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_text() {
        assert_eq!(text(240.0), "240");
        assert_eq!(text(0.1 + 0.2), "0.3");
        assert_eq!(text(-0.0000000001), "0");
        assert_eq!(text(12.5), "12.5");
        assert_eq!(num(1.0000000004), 1.0);
        assert!(num(-1e-12).is_sign_positive());
    }

    #[test]
    fn polygons() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!(inside(&square, [5.0, 5.0]));
        assert!(!inside(&square, [15.0, 5.0]));
        assert_eq!(edge_distance(&square, [5.0, 2.0]), 2.0);
        let p = interior_point(
            &square,
            &[vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]]],
            &|_| true,
            0.0,
        )
        .unwrap();
        assert!(inside(&square, p) && !(4.0..=6.0).contains(&p[0]) || !(4.0..=6.0).contains(&p[1]));
    }
}
