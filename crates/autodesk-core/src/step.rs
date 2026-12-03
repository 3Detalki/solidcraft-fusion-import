//! Writes the stored solid as STEP text (ISO 10303-21, AP214), following docs/inventor/MAPPING.md
//! "The stored solid as STEP". Lengths are mm, angles radians.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::brep::{Curve, Loop, Solid, SplineSurface, Surface};
use crate::geom::{add, cross, dot, mul, near, sub, unit, V3};
use crate::winding::{Part, Plan, Vertex};

/// A number as a STEP real: always with a decimal point, exponent only when needed.
fn real(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    let a = v.abs();
    let mut s = if a == 0.0 || (1e-4..1e15).contains(&a) {
        format!("{v}")
    } else {
        format!("{v:E}")
    };
    if !s.contains('.') {
        match s.find('E') {
            Some(e) => s.insert(e, '.'),
            None => s.push('.'),
        }
    }
    s
}

/// Text inside a STEP string: apostrophes and backslashes doubled, anything outside printable
/// ASCII as `\X2\` or `\X4\` code points.
fn string(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            c if (c as u32) <= 0xFFFF => {
                let _ = write!(out, "\\X2\\{:04X}\\X0\\", c as u32);
            }
            c => {
                let _ = write!(out, "\\X4\\{:08X}\\X0\\", c as u32);
            }
        }
    }
    out
}

/// Some unit vector perpendicular to `axis`, as close to `wish` as possible.
fn perpendicular(axis: V3, wish: V3) -> V3 {
    let project = |v: V3| unit(sub(v, mul(axis, dot(v, axis))));
    project(wish)
        .or_else(|| project([1.0, 0.0, 0.0]))
        .or_else(|| project([0.0, 1.0, 0.0]))
        .or_else(|| project([0.0, 0.0, 1.0]))
        .unwrap_or([1.0, 0.0, 0.0])
}

struct Writer {
    text: String,
    next: usize,
}

impl Writer {
    /// Adds one entity and returns its number.
    fn add(&mut self, body: &str) -> usize {
        let id = self.next;
        self.next += 1;
        // within an assembly's limits (`budget::allow_at_most`) the text counts with the
        // part's memory and fuel, and no more is written once they are used up
        if crate::budget::stopped() {
            return id;
        }
        let _ = writeln!(self.text, "#{id}={body};");
        crate::budget::text(self.text.len());
        id
    }

    fn point(&mut self, p: V3) -> usize {
        self.add(&format!(
            "CARTESIAN_POINT('',({},{},{}))",
            real(p[0]),
            real(p[1]),
            real(p[2])
        ))
    }

    fn direction(&mut self, d: V3) -> usize {
        self.add(&format!(
            "DIRECTION('',({},{},{}))",
            real(d[0]),
            real(d[1]),
            real(d[2])
        ))
    }

    fn placement(&mut self, origin: V3, axis: V3, x: V3) -> usize {
        let x = perpendicular(axis, x);
        let (o, a, x) = (self.point(origin), self.direction(axis), self.direction(x));
        self.add(&format!("AXIS2_PLACEMENT_3D('',#{o},#{a},#{x})"))
    }

    fn curve(&mut self, curve: &Curve) -> usize {
        if let Curve::Spline {
            degree,
            knots,
            multiplicities,
            points,
            weights,
            closed,
            ..
        } = curve
        {
            let ids: Vec<usize> = points.iter().map(|p| self.point(*p)).collect();
            let reals = |v: &[f64]| v.iter().map(|x| real(*x)).collect::<Vec<_>>().join(",");
            let counts: Vec<String> = multiplicities.iter().map(|m| m.to_string()).collect();
            let curve = format!(
                "{degree},({}),.UNSPECIFIED.,{},.F.",
                list(&ids),
                logical(*closed)
            );
            let knots = format!("({}),({}),.UNSPECIFIED.", counts.join(","), reals(knots));
            return match weights {
                None => self.add(&format!("B_SPLINE_CURVE_WITH_KNOTS('',{curve},{knots})")),
                Some(weights) => self.add(&format!(
                    "(BOUNDED_CURVE()B_SPLINE_CURVE({curve})B_SPLINE_CURVE_WITH_KNOTS({knots})\
                     CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE(({}))\
                     REPRESENTATION_ITEM(''))",
                    reals(weights)
                )),
            };
        }
        match *curve {
            Curve::Line { origin, direction } => {
                let (o, d) = (self.point(origin), self.direction(direction));
                let v = self.add(&format!("VECTOR('',#{d},1.)"));
                self.add(&format!("LINE('',#{o},#{v})"))
            }
            Curve::Ellipse {
                centre,
                normal,
                major,
                radius,
                ratio,
            } => {
                if (ratio - 1.0).abs() < 1e-12 {
                    let at = self.placement(centre, normal, major);
                    self.add(&format!("CIRCLE('',#{at},{})", real(radius)))
                } else if ratio < 1.0 {
                    let at = self.placement(centre, normal, major);
                    self.add(&format!(
                        "ELLIPSE('',#{at},{},{})",
                        real(radius),
                        real(radius * ratio)
                    ))
                } else {
                    let at = self.placement(centre, normal, cross(normal, major));
                    self.add(&format!(
                        "ELLIPSE('',#{at},{},{})",
                        real(radius * ratio),
                        real(radius)
                    ))
                }
            }
            Curve::Spline { .. } => unreachable!("written above"),
        }
    }

    /// The surface entity and whether its STEP normal is the stored normal.
    fn surface(&mut self, surface: &Surface) -> (usize, bool) {
        if let Surface::Spline(s) = surface {
            return (self.spline_surface(s), s.forward);
        }
        match *surface {
            Surface::Plane { origin, normal, u } => {
                let at = self.placement(origin, normal, u);
                (self.add(&format!("PLANE('',#{at})")), true)
            }
            Surface::Cone {
                centre,
                axis,
                major,
                radius,
                ratio,
                sine,
                cosine,
            } => {
                let id = if ratio != 1.0 {
                    // an elliptical cylinder: its cross-section swept along the axis
                    let section = self.curve(&Curve::Ellipse {
                        centre,
                        normal: axis,
                        major,
                        radius,
                        ratio,
                    });
                    let along = self.direction(axis);
                    let vector = self.add(&format!("VECTOR('',#{along},1.)"));
                    self.add(&format!(
                        "SURFACE_OF_LINEAR_EXTRUSION('',#{section},#{vector})"
                    ))
                } else if sine == 0.0 {
                    let at = self.placement(centre, axis, major);
                    self.add(&format!("CYLINDRICAL_SURFACE('',#{at},{})", real(radius)))
                } else {
                    let slope = sine / cosine;
                    let widening = if slope > 0.0 { axis } else { mul(axis, -1.0) };
                    let at = self.placement(centre, widening, major);
                    self.add(&format!(
                        "CONICAL_SURFACE('',#{at},{},{})",
                        real(radius),
                        real(slope.abs().atan())
                    ))
                };
                (id, cosine > 0.0)
            }
            Surface::Sphere {
                centre,
                pole,
                u,
                radius,
                outward,
            } => {
                let at = self.placement(centre, pole, u);
                let id = self.add(&format!("SPHERICAL_SURFACE('',#{at},{})", real(radius)));
                (id, outward)
            }
            Surface::Torus {
                centre,
                axis,
                u,
                major,
                minor,
                outward,
            } => {
                let at = self.placement(centre, axis, u);
                let id = if major >= minor {
                    self.add(&format!(
                        "TOROIDAL_SURFACE('',#{at},{},{})",
                        real(major),
                        real(minor)
                    ))
                } else {
                    // the tube crosses the axis: outer part for major > 0, inner for major < 0
                    self.add(&format!(
                        "DEGENERATE_TOROIDAL_SURFACE('',#{at},{},{},{})",
                        real(major.abs()),
                        real(minor),
                        logical(major > 0.0)
                    ))
                };
                // on the inner part the surface's own normal points to the tube's centre line
                (id, outward == (major > 0.0))
            }
            Surface::Spline(_) => unreachable!("written above"),
        }
    }

    fn spline_surface(&mut self, s: &SplineSurface) -> usize {
        let reals = |v: &[f64]| v.iter().map(|x| real(*x)).collect::<Vec<_>>().join(",");
        let counts = |v: &[usize]| {
            v.iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        // one list per u, along v
        let rows = |cells: Vec<String>| {
            let rows: Vec<String> = cells
                .chunks(s.count[1])
                .map(|row| format!("({})", row.join(",")))
                .collect();
            rows.join(",")
        };
        let ids: Vec<String> = s
            .points
            .iter()
            .map(|p| format!("#{}", self.point(*p)))
            .collect();
        let surface = format!(
            "{},{},({}),.UNSPECIFIED.,{},{},.F.",
            s.degree[0],
            s.degree[1],
            rows(ids),
            logical(s.closed[0]),
            logical(s.closed[1])
        );
        let knots = format!(
            "({}),({}),({}),({}),.UNSPECIFIED.",
            counts(&s.multiplicities[0]),
            counts(&s.multiplicities[1]),
            reals(&s.knots[0]),
            reals(&s.knots[1])
        );
        match &s.weights {
            None => self.add(&format!(
                "B_SPLINE_SURFACE_WITH_KNOTS('',{surface},{knots})"
            )),
            Some(weights) => self.add(&format!(
                "(BOUNDED_SURFACE()B_SPLINE_SURFACE({surface})B_SPLINE_SURFACE_WITH_KNOTS({knots})\
                 GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))\
                 REPRESENTATION_ITEM('')SURFACE())",
                rows(weights.iter().map(|w| real(*w)).collect())
            )),
        }
    }
}

/// What the faces on one elliptical cone reach: the lowest and highest height above its
/// centre along its axis of their vertices and the points inside their edges, and the angles
/// of their vertices about the axis (as [`ellipse_angle`] gives them).
#[derive(Debug, Clone, PartialEq)]
struct ConeFaces {
    low: f64,
    high: f64,
    angles: Vec<f64>,
}

/// Where `p` lies round the elliptical cone `surface`: the angle t of the point of its
/// cross-section ellipse a cos t · major + b sin t · (axis × major) towards which `p` lies.
/// `None` at the apex and for any other surface.
fn ellipse_angle(surface: &Surface, p: V3) -> Option<f64> {
    let Surface::Cone {
        centre,
        axis,
        major,
        radius,
        ratio,
        ..
    } = *surface
    else {
        return None;
    };
    let d = sub(p, centre);
    let s = surface.scale(dot(d, axis));
    if !(s > 1e-9) {
        return None;
    }
    let x = dot(d, major) / (radius.abs() * s);
    let y = dot(d, cross(axis, major)) / (radius.abs() * ratio * s);
    Some(y.atan2(x))
}

/// For every elliptical cone (a cone-surface with sine ≠ 0 and ratio ≠ 1) that faces lie on,
/// what they reach.
fn cone_faces(solid: &Solid) -> HashMap<usize, ConeFaces> {
    let mut out: HashMap<usize, ConeFaces> = HashMap::new();
    for face in &solid.faces {
        let surface = &solid.surfaces[face.surface];
        let Surface::Cone {
            centre,
            axis,
            ratio,
            sine,
            ..
        } = *surface
        else {
            continue;
        };
        if ratio == 1.0 || sine == 0.0 {
            continue;
        }
        let reach = out.entry(face.surface).or_insert(ConeFaces {
            low: f64::INFINITY,
            high: f64::NEG_INFINITY,
            angles: Vec::new(),
        });
        let mut along = |p: V3, vertex: bool| {
            let h = dot(sub(p, centre), axis);
            reach.low = reach.low.min(h);
            reach.high = reach.high.max(h);
            if vertex {
                reach.angles.extend(ellipse_angle(surface, p));
            }
        };
        for l in &face.loops {
            match l {
                Loop::Vertex(v) => along(solid.points[*v], true),
                Loop::Edges(uses) => {
                    for &(e, _) in uses {
                        let edge = &solid.edges[e];
                        along(solid.points[edge.start], true);
                        along(solid.points[edge.end], true);
                        for &p in &solid.inner[e] {
                            along(p, false);
                        }
                    }
                }
            }
        }
    }
    out.retain(|_, reach| reach.low <= reach.high);
    out
}

/// Where the net of an elliptical cone starts round its axis ([`ellipse_angle`]): its four
/// quarter arcs meet at this angle and every quarter turn on from it. Not on the ellipse's
/// axes (SolidCraft 0.52.0 left a face out, "knot multiplicity", when the arcs met there), and
/// half a degree clear of every vertex of its faces: the first of π/64, 2π/64, ... that is;
/// none is: the clearest.
fn net_start(angles: &[f64]) -> f64 {
    let quarter = std::f64::consts::FRAC_PI_2;
    let clear = |start: f64| {
        angles
            .iter()
            .map(|&t| {
                let off = (t - start).rem_euclid(quarter);
                off.min(quarter - off)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let starts = (1..32).map(|k| k as f64 * std::f64::consts::PI / 64.0);
    let wanted = 0.5f64.to_radians();
    starts
        .clone()
        .find(|&start| clear(start) >= wanted)
        .unwrap_or_else(|| {
            starts.fold(quarter / 2.0, |best, start| {
                if clear(start) > clear(best) {
                    start
                } else {
                    best
                }
            })
        })
}

/// The elliptical cone `surface` as an exact rational B-spline net (docs/inventor/MAPPING.md "The
/// stored solid as STEP") for the faces that reach `reach`: around, the cross-section ellipse
/// as four quarter arcs of degree 2 (9 points, weights 1 and √½) from [`net_start`],
/// counter-clockwise about the axis; along the axis degree 1, from the lowest height to the
/// highest widened by a quarter of their distance (and a thousandth of the radius) on both
/// sides, but towards the apex by at most half the way there, and to the apex itself when a
/// face reaches it (a row of 9 equal points). Its normal ∂u × ∂v points away from the axis, as
/// a cone's in STEP, so it is `forward` when the stored one does (cosine > 0). `None` for any
/// other surface.
fn elliptical_cone(surface: &Surface, reach: &ConeFaces) -> Option<SplineSurface> {
    let Surface::Cone {
        centre,
        axis,
        major,
        radius,
        ratio,
        sine,
        cosine,
    } = *surface
    else {
        return None;
    };
    let (low, high) = (reach.low, reach.high);
    if ratio == 1.0 || sine == 0.0 || !(low <= high) {
        return None;
    }
    // the apex, where the cross-section shrinks to a point; the faces lie on one side of it
    let apex = -radius.abs() * cosine / sine;
    let more = 0.25 * (high - low) + 1e-3 * radius.abs();
    let (low, high) = if apex <= 0.0 {
        let towards = (low - more).max(apex + 0.5 * (low - apex)).max(apex);
        (towards, high + more)
    } else {
        let towards = (high + more).min(apex - 0.5 * (apex - high)).min(apex);
        (low - more, towards)
    };
    let x = mul(major, radius.abs());
    let y = mul(cross(axis, major), radius.abs() * ratio);
    // the ends of the arcs on the ellipse, the points between at the corners of the
    // parallelogram around each arc (√2 out, half-way)
    let start = net_start(&reach.angles);
    let mut corners: Vec<(f64, f64)> = (0..8)
        .map(|i| {
            let t = start + i as f64 * std::f64::consts::FRAC_PI_4;
            let out = if i % 2 == 1 { 2f64.sqrt() } else { 1.0 };
            (out * t.cos(), out * t.sin())
        })
        .collect();
    corners.push(corners[0]);
    let half = 0.5f64.sqrt();
    let mut points = Vec::new();
    let mut weights = Vec::new();
    for (i, (a, b)) in corners.into_iter().enumerate() {
        for h in [low, high] {
            let s = surface.scale(h);
            let across = add(mul(x, a * s), mul(y, b * s));
            points.push(add(add(centre, mul(axis, h)), across));
            weights.push(if i % 2 == 1 { half } else { 1.0 });
        }
    }
    Some(SplineSurface {
        degree: [2, 1],
        knots: [vec![0.0, 1.0, 2.0, 3.0, 4.0], vec![low, high]],
        multiplicities: [vec![3, 2, 2, 2, 3], vec![2, 2]],
        count: [9, 2],
        points,
        weights: Some(weights),
        closed: [true, false],
        forward: cosine > 0.0,
        tolerance: 0.0,
        search: [0; 2],
    })
}

/// What lies on a sphere: points on the edges of its faces, and for every loop a direction
/// from the centre it runs around (the normal of a whole circle, else towards the middle of
/// the loop's points).
#[derive(Default)]
struct SpherePoints {
    on_edges: Vec<V3>,
    loops: Vec<V3>,
    /// The circles among the edges' curves, whole: (centre, unit normal, radius). Their
    /// distance from an axis is reckoned exactly, so that a pole cannot slip between samples.
    circles: Vec<(V3, V3, f64)>,
    /// Every face on the sphere: the side of its outward normal (1 away from the centre) and
    /// its loops as points in loop order.
    faces: Vec<(f64, Vec<Vec<V3>>)>,
}

/// The points of an edge use in its loop's order.
fn use_points(solid: &Solid, e: usize, along: bool) -> Vec<V3> {
    let edge = &solid.edges[e];
    let (start, end) = (solid.points[edge.start], solid.points[edge.end]);
    let mut out = match &solid.curves[edge.curve] {
        Curve::Line { .. } => vec![start, end],
        Curve::Ellipse {
            centre,
            normal,
            major,
            radius,
            ratio,
        } => {
            let minor = cross(*normal, *major);
            let at = |p: V3| {
                let d = sub(p, *centre);
                dot(d, minor).atan2(dot(d, *major) * ratio)
            };
            let (a, b) = (at(start), at(end));
            let tau = std::f64::consts::TAU;
            let span = if edge.start == edge.end {
                if edge.forward {
                    tau
                } else {
                    -tau
                }
            } else if edge.forward {
                (b - a).rem_euclid(tau)
            } else {
                -(a - b).rem_euclid(tau)
            };
            let n = ((span.abs() / (tau / 96.0)).ceil() as usize).max(2);
            (0..=n)
                .map(|i| {
                    let t = a + span * i as f64 / n as f64;
                    add(
                        *centre,
                        add(
                            mul(*major, radius * t.cos()),
                            mul(minor, radius * ratio * t.sin()),
                        ),
                    )
                })
                .collect()
        }
        curve @ Curve::Spline { closed, .. } => {
            let dense = curve.spline_samples(16);
            let nearest = |p: V3| {
                (0..dense.len())
                    .min_by(|&i, &j| {
                        let (di, dj) = (sub(dense[i], p), sub(dense[j], p));
                        dot(di, di).total_cmp(&dot(dj, dj))
                    })
                    .unwrap_or(0)
            };
            let (ia, ib) = (nearest(start), nearest(end));
            let n = dense.len();
            let mut pts = vec![start];
            if n > 1 {
                if edge.start == edge.end && *closed {
                    let step = |k: usize| {
                        if edge.forward {
                            (ia + k) % n
                        } else {
                            (ia + n - k % n) % n
                        }
                    };
                    pts.extend((1..n).map(|k| dense[step(k)]));
                } else if edge.forward {
                    if ia <= ib {
                        pts.extend(dense[ia..=ib].iter().copied());
                    } else if *closed {
                        pts.extend(dense[ia..].iter().chain(dense[..=ib].iter()).copied());
                    }
                } else if ib <= ia {
                    pts.extend(dense[ib..=ia].iter().rev().copied());
                } else if *closed {
                    let mut back: Vec<V3> = dense[ib..]
                        .iter()
                        .chain(dense[..=ia].iter())
                        .copied()
                        .collect();
                    back.reverse();
                    pts.extend(back);
                }
            }
            pts.push(end);
            pts
        }
    };
    if !along {
        out.reverse();
    }
    out
}

fn loop_polyline(solid: &Solid, uses: &[(usize, bool)]) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    for &(e, along) in uses {
        let pts = use_points(solid, e, along);
        let skip = usize::from(!out.is_empty());
        out.extend(pts.into_iter().skip(skip));
    }
    out
}

/// Whether the point `p` of the sphere lies inside one of its faces: by the side of the
/// nearest loop segment (the face lies on the left seen against its outward normal).
fn on_a_face(centre: V3, points: &SpherePoints, p: V3) -> bool {
    points.faces.iter().any(|(sign, rings)| {
        if rings.is_empty() {
            return true;
        }
        let mut best = f64::INFINITY;
        let mut side = [0.0; 3];
        let mut at = p;
        for ring in rings {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                let t = sub(b, a);
                let tt = dot(t, t);
                if tt == 0.0 {
                    continue;
                }
                let s = (dot(sub(p, a), t) / tt).clamp(0.0, 1.0);
                let q = add(a, mul(t, s));
                let d = sub(p, q);
                let dd = dot(d, d).sqrt();
                let normal = mul(
                    unit(sub(add(a, mul(t, 0.5)), centre)).unwrap_or([0.0; 3]),
                    *sign,
                );
                let left = unit(cross(normal, t)).unwrap_or([0.0; 3]);
                if !best.is_finite() || dd < best - 1e-12 * (1.0 + best) {
                    best = dd;
                    side = left;
                    at = q;
                } else if (dd - best).abs() <= 1e-12 * (1.0 + best) {
                    side = add(side, left);
                }
            }
        }
        best.is_finite() && dot(sub(p, at), side) > 0.0
    })
}

/// How far beyond a vertex of its faces (mm) a spline surface's border is moved away: more
/// than the first, less than the second (SolidCraft 0.52.0 reads a face slowly from 0.00006 to
/// 0.0007 mm; docs/inventor/MAPPING.md "Border of a spline surface beside its faces").
const BORDER_BESIDE: [f64; 2] = [1e-5, 2e-3];
/// How much further (mm) such a border is written.
const BORDER_FURTHER: f64 = 5e-3;
/// The largest share of a knot range a border is moved by.
const BORDER_MOST: f64 = 0.05;

/// The spline surfaces whose border lies just beside a vertex of their faces, with how far
/// each end is written further: `[direction][end]`, in the surface's parameter.
fn spline_borders(solid: &Solid) -> HashMap<usize, [[f64; 2]; 2]> {
    let mut vertices: HashMap<usize, Vec<V3>> = HashMap::new();
    // edges further off their faces than a border is moved: no border gets past them
    if solid.edge_off > BORDER_FURTHER {
        return HashMap::new();
    }
    for face in &solid.faces {
        if !matches!(solid.surfaces.get(face.surface), Some(Surface::Spline(_))) {
            continue;
        }
        let points = vertices.entry(face.surface).or_default();
        for l in &face.loops {
            match l {
                Loop::Vertex(v) => points.push(solid.points[*v]),
                Loop::Edges(uses) => points.extend(
                    uses.iter()
                        .map(|&(e, _)| solid.points[solid.edges[e].start]),
                ),
            }
        }
    }
    let mut out = HashMap::new();
    for (index, points) in vertices {
        let Surface::Spline(net) = &solid.surfaces[index] else {
            continue;
        };
        let Some(grid) = net.grid() else {
            continue;
        };
        let mut more = [[0.0_f64; 2]; 2];
        for p in points {
            let (_, uv) = net.nearest(&grid, p);
            let [_, su, sv] = net.point(&grid, uv[0], uv[1]);
            for d in 0..2 {
                let speed = [su, sv][d];
                let speed = dot(speed, speed).sqrt();
                let ends = [net.knots[d][0], net.knots[d][net.knots[d].len() - 1]];
                let further = BORDER_FURTHER / speed;
                if net.closed[d] || !(further <= BORDER_MOST * (ends[1] - ends[0])) {
                    continue;
                }
                for (end, beyond) in [uv[d] - ends[0], ends[1] - uv[d]].into_iter().enumerate() {
                    if beyond * speed > BORDER_BESIDE[0] && beyond * speed < BORDER_BESIDE[1] {
                        more[d][end] = more[d][end].max(further);
                    }
                }
            }
        }
        if more != [[0.0; 2]; 2] {
            out.insert(index, more);
        }
    }
    out
}

fn sphere_points(solid: &Solid) -> HashMap<usize, SpherePoints> {
    let mut out: HashMap<usize, SpherePoints> = HashMap::new();
    for face in &solid.faces {
        if !matches!(solid.surfaces[face.surface], Surface::Sphere { .. }) {
            continue;
        }
        let Surface::Sphere { centre: middle, .. } = solid.surfaces[face.surface] else {
            continue;
        };
        let Surface::Sphere { outward, .. } = solid.surfaces[face.surface] else {
            continue;
        };
        let sign = if outward == face.forward { 1.0 } else { -1.0 };
        let rings: Vec<Vec<V3>> = face
            .loops
            .iter()
            .filter_map(|l| match l {
                Loop::Edges(uses) => Some(loop_polyline(solid, uses)),
                Loop::Vertex(_) => None,
            })
            .collect();
        let SpherePoints {
            on_edges,
            loops,
            circles,
            faces,
        } = out.entry(face.surface).or_default();
        faces.push((sign, rings));
        for l in &face.loops {
            match l {
                Loop::Vertex(v) => on_edges.push(solid.points[*v]),
                Loop::Edges(uses) => {
                    // a loop of several edges: the direction to the middle of its points
                    if uses.len() > 1 {
                        let mut sum = [0.0; 3];
                        for &(e, _) in uses {
                            let edge = &solid.edges[e];
                            let samples = solid.curves[edge.curve].spline_samples(4);
                            for p in samples.iter().chain([&solid.points[edge.start]]) {
                                sum = add(sum, sub(*p, middle));
                            }
                        }
                        loops.extend(unit(sum));
                    }
                    for &(e, _) in uses {
                        let edge = &solid.edges[e];
                        on_edges.push(solid.points[edge.start]);
                        on_edges.push(solid.points[edge.end]);
                        // the whole curve: more than the edge, which only makes the choice safer
                        on_edges.extend(solid.curves[edge.curve].spline_samples(SPAN_SAMPLES));
                        if let Curve::Ellipse {
                            centre,
                            normal,
                            major,
                            radius,
                            ratio,
                        } = solid.curves[edge.curve]
                        {
                            if edge.start == edge.end {
                                loops.push(normal);
                            }
                            if ratio == 1.0 {
                                circles.push((centre, normal, radius));
                            }
                            let minor = cross(normal, major);
                            for i in 0..SAMPLES {
                                let t = i as f64 * std::f64::consts::TAU / SAMPLES as f64;
                                let x = mul(major, radius * t.cos());
                                let y = mul(minor, radius * ratio * t.sin());
                                on_edges.push(add(centre, add(x, y)));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

const SAMPLES: usize = 48;
/// Points per knot span of a spline edge's curve for the clearance of a pole.
const SPAN_SAMPLES: usize = 32;
/// How many directions spread over the sphere are tried for a pole outside its faces.
const SPREAD: usize = 400;
/// How far (as a share of the radius) the edges must stay from the poles.
const CLEAR: f64 = 1e-3;

/// Pole and seam direction for writing a sphere (MAPPING.md "Frame of a sphere").
fn sphere_frame(centre: V3, pole: V3, u: V3, radius: f64, points: &SpherePoints) -> (V3, V3) {
    let w = cross(pole, u);
    let pole_clearance = |axis: V3| {
        points
            .on_edges
            .iter()
            .map(|p| {
                let d = sub(*p, centre);
                let along = dot(d, axis);
                (dot(d, d) - along * along).max(0.0).sqrt() / radius
            })
            .chain(points.circles.iter().map(|&(c, n, r)| {
                // the point of the circle nearest to the axis is the one furthest along it
                let c = sub(c, centre);
                let along = dot(c, axis).abs() + r * (1.0 - dot(n, axis).powi(2)).max(0.0).sqrt();
                (dot(c, c) + r * r - along * along).max(0.0).sqrt() / radius
            }))
            .fold(f64::INFINITY, f64::min)
    };
    let clearest = |candidates: &[V3]| {
        let mut best: Option<(V3, f64)> = None;
        for &c in candidates {
            let clearance = pole_clearance(c);
            if best.map_or(true, |(_, b)| clearance > b) {
                best = Some((c, clearance));
            }
        }
        best.filter(|&(_, clearance)| clearance >= CLEAR)
    };
    let general: Vec<V3> = [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, -1.0],
        [1.0, -1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [1.0, 2.0, 3.0],
        [3.0, 1.0, 2.0],
        [2.0, 3.0, 1.0],
        [1.0, -2.0, 3.0],
        [3.0, 1.0, -2.0],
        [-2.0, 3.0, 1.0],
    ]
    .iter()
    .filter_map(|c| unit(add(mul(u, c[0]), add(mul(w, c[1]), mul(pole, c[2])))))
    .collect();
    // 1. an axis whose two poles lie outside every face of the sphere, as clear of the edges
    // as it goes: from directions spread over the sphere, the loops', the fixed ones, the stored
    let mut spread: Vec<V3> = (0..SPREAD)
        .map(|i| {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / SPREAD as f64;
            let r = (1.0 - z * z).sqrt();
            let t = std::f64::consts::PI * (3.0 - 5f64.sqrt()) * i as f64;
            add(mul(u, r * t.cos()), add(mul(w, r * t.sin()), mul(pole, z)))
        })
        .collect();
    spread.extend(points.loops.iter().copied());
    spread.extend(general.iter().copied());
    spread.push(pole);
    let on_a_face = |d: V3| on_a_face(centre, points, add(centre, mul(d, radius)));
    let outside: Vec<V3> = spread
        .into_iter()
        .filter(|&d| !on_a_face(d) && !on_a_face(mul(d, -1.0)))
        .collect();
    // 2. a face holds a pole whatever the axis: the loop it runs round, as before
    let axis = clearest(&outside)
        .or_else(|| clearest(&points.loops))
        .or_else(|| clearest(&[pole]))
        .or_else(|| clearest(&general))
        .map_or(pole, |(axis, _)| axis);
    (axis, perpendicular(axis, u))
}

/// The least angle (radians) the loops of a torus face must leave free for a seam circle.
const SEAM_ROOM: f64 = 0.02;

/// For a face on a ring torus whose loops are all holes (none goes round the axis or round
/// the tube, and the face lies outside each: it keeps the handle of the torus): the angles
/// round the axis and round the tube of its two seam circles, each in the middle of the
/// widest angle the loops leave free (docs/inventor/MAPPING.md "Torus faces that keep the handle").
/// `x` is the reference direction across `axis`, `positive` whether the face's normal is the
/// surface's own (away from the tube's centre line).
fn torus_seams(
    solid: &Solid,
    loops: &[Loop],
    centre: V3,
    axis: V3,
    x: V3,
    major: f64,
    positive: bool,
) -> Option<(f64, f64)> {
    use std::f64::consts::{PI, TAU};
    let y = cross(axis, x);
    let mut taken: [Vec<(f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for l in loops {
        let Loop::Edges(uses) = l else { return None };
        let points = loop_polyline(solid, uses);
        if points.len() < 3 {
            return None;
        }
        // the loop in (angle round the axis, angle round the tube), each near the one before
        let mut uv: Vec<[f64; 2]> = Vec::with_capacity(points.len() + 1);
        // A point on the axis (a torus whose tube reaches it: `major` = `minor`) has no angle
        // round the axis: what `atan2` gives there is rounding noise, another on another
        // machine. It takes the angle of the point before it, the loop's first that of the
        // first point after it that has one; the loop then runs along the axis point's line
        // from the angle it arrives at to the one it leaves at.
        let on_axis = |p: &V3| {
            let d = sub(*p, centre);
            dot(d, x).hypot(dot(d, y)) <= 1e-9 * major
        };
        let begin = points.iter().position(|p| !on_axis(p))?;
        for p in points.iter().chain(points.first()) {
            let d = sub(*p, centre);
            let (dx, dy) = (dot(d, x), dot(d, y));
            let mut at = [dy.atan2(dx), dot(d, axis).atan2(dx.hypot(dy) - major)];
            if on_axis(p) {
                let from = sub(points[begin], centre);
                at[0] = match uv.last() {
                    Some(last) => last[0],
                    None => dot(from, y).atan2(dot(from, x)),
                };
            }
            if let Some(last) = uv.last() {
                for i in 0..2 {
                    at[i] = last[i] + (at[i] - last[i] + PI).rem_euclid(TAU) - PI;
                }
            }
            uv.push(at);
        }
        let (first, last) = (uv[0], uv[uv.len() - 1]);
        if (last[0] - first[0]).abs() > PI || (last[1] - first[1]).abs() > PI {
            return None;
        }
        // a loop runs counter-clockwise about the face's normal: a hole has the face outside
        // (a loop through an axis point closes along that point's line: the last term)
        let area: f64 = uv
            .windows(2)
            .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
            .sum::<f64>()
            + match points.iter().any(on_axis) {
                true => last[0] * first[1] - first[0] * last[1],
                false => 0.0,
            };
        if area == 0.0 || (area > 0.0) == positive {
            return None;
        }
        for i in 0..2 {
            let (lo, hi) = uv.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, q| {
                (r.0.min(q[i]), r.1.max(q[i]))
            });
            if hi - lo >= TAU {
                return None;
            }
            let from = lo.rem_euclid(TAU);
            for turn in [-TAU, 0.0, TAU] {
                taken[i].push((from + turn, from + turn + hi - lo));
            }
        }
    }
    let free = |taken: &mut Vec<(f64, f64)>| -> Option<f64> {
        taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut reach = taken.first()?.1;
        let mut best: Option<(f64, f64)> = None;
        for &(a, b) in &taken[1..] {
            if (0.0..TAU).contains(&reach) && a - reach > best.map_or(SEAM_ROOM, |g| g.0) {
                best = Some((a - reach, (a + reach) / 2.0));
            }
            reach = reach.max(b);
        }
        best.map(|g| g.1)
    };
    let [mut round_axis, mut round_tube] = taken;
    Some((free(&mut round_axis)?, free(&mut round_tube)?))
}

/// The outer circles of the thin flat rings: for every plane face bounded by two whole
/// circles about one centre whose radii differ by less than a tenth, the edge of the larger
/// circle. SolidCraft 0.44.1 takes such a face the wrong way round ("faces turned over") and
/// counts its area negative unless the outer circle comes as two arcs (docs/inventor/MAPPING.md).
fn thin_ring_outers(solid: &Solid) -> HashSet<usize> {
    let mut out = HashSet::new();
    for face in &solid.faces {
        if !matches!(solid.surfaces[face.surface], Surface::Plane { .. }) || face.loops.len() != 2 {
            continue;
        }
        let circle = |l: &Loop| -> Option<(usize, V3, f64)> {
            let Loop::Edges(uses) = l else { return None };
            let &[(e, _)] = uses.as_slice() else {
                return None;
            };
            let edge = &solid.edges[e];
            match &solid.curves[edge.curve] {
                Curve::Ellipse {
                    centre,
                    radius,
                    ratio,
                    ..
                } if edge.start == edge.end && *ratio == 1.0 => Some((e, *centre, *radius)),
                _ => None,
            }
        };
        let (Some(a), Some(b)) = (circle(&face.loops[0]), circle(&face.loops[1])) else {
            continue;
        };
        let (inner, outer) = if a.2 < b.2 { (a, b) } else { (b, a) };
        if inner.2 > 0.9 * outer.2 && near(inner.1, outer.1, 1e-6 * outer.2) {
            out.insert(outer.0);
        }
    }
    out
}

/// The vertices and edges written so far.
struct Topology<'a> {
    solid: &'a Solid,
    plan: &'a Plan,
    /// edges written as two halves
    halved: HashSet<usize>,
    vertices: HashMap<Vertex, usize>,
    curves: HashMap<usize, usize>,
    /// stored curves written turned round, for closed edges that run against them
    turned: HashMap<usize, usize>,
    /// the EDGE_CURVEs of each stored edge, from its start to its end
    edges: HashMap<usize, Vec<usize>>,
    seams: HashMap<usize, usize>,
}

impl Topology<'_> {
    fn vertex(&mut self, w: &mut Writer, v: Vertex) -> usize {
        if let Some(&id) = self.vertices.get(&v) {
            return id;
        }
        let p = w.point(self.plan.point(self.solid, v));
        let id = w.add(&format!("VERTEX_POINT('',#{p})"));
        self.vertices.insert(v, id);
        id
    }

    /// The EDGE_CURVEs of a stored edge from its start to its end: the edge, its two halves,
    /// or its parts between the cuts of a winding face.
    fn edge(&mut self, w: &mut Writer, e: usize) -> Vec<usize> {
        if let Some(ids) = self.edges.get(&e) {
            return ids.clone();
        }
        let solid = self.solid;
        let edge = &solid.edges[e];
        let (a, b) = (
            self.vertex(w, Vertex::Stored(edge.start)),
            self.vertex(w, Vertex::Stored(edge.end)),
        );
        // a cut spline edge: each part on its own piece of the curve
        let pieces: Option<Vec<Curve>> = self.plan.params.get(&e).and_then(|params| {
            params
                .windows(2)
                .map(|t| crate::winding::spline_between(&solid.curves[edge.curve], t[0], t[1]))
                .collect()
        });
        // SolidCraft takes a closed edge on a B-spline along its curve whatever same_sense
        // says: such an edge that runs against its curve gets the curve turned round
        let turned = !edge.forward
            && edge.start == edge.end
            && pieces.is_none()
            && self.plan.cuts.get(&e).is_none_or(|c| c.is_empty())
            && matches!(solid.curves[edge.curve], Curve::Spline { .. });
        let c = match (&pieces, self.curves.get(&edge.curve)) {
            (Some(_), _) => 0,
            (None, _) if turned => match self.turned.get(&edge.curve) {
                Some(&c) => c,
                None => {
                    let c = w.curve(&crate::brep::reverse(solid.curves[edge.curve].clone()));
                    self.turned.insert(edge.curve, c);
                    c
                }
            },
            (None, Some(&c)) => c,
            (None, None) => {
                let c = w.curve(&solid.curves[edge.curve]);
                self.curves.insert(edge.curve, c);
                c
            }
        };
        let mut through = Vec::new();
        match &solid.curves[edge.curve] {
            // a whole circle as two arcs: to the point across and back
            Curve::Ellipse { centre, .. } if self.halved.contains(&e) => {
                let p = solid.points[edge.start];
                let p = w.point(sub(mul(*centre, 2.0), p));
                through.push(w.add(&format!("VERTEX_POINT('',#{p})")));
            }
            _ => {
                let cuts = self.plan.cuts.get(&e).map_or(0, |c| c.len());
                for n in 0..cuts {
                    through.push(self.vertex(w, Vertex::Cut(e, n)));
                }
            }
        }
        let ends: Vec<usize> = std::iter::once(a).chain(through).chain([b]).collect();
        let ids: Vec<usize> = ends
            .windows(2)
            .enumerate()
            .map(|(j, pair)| {
                let c = match &pieces {
                    Some(pieces) => w.curve(&pieces[j]),
                    None => c,
                };
                w.add(&format!(
                    "EDGE_CURVE('',#{},#{},#{c},{})",
                    pair[0],
                    pair[1],
                    logical(edge.forward || turned)
                ))
            })
            .collect();
        self.edges.insert(e, ids.clone());
        ids
    }

    /// The straight seam edge between two pieces of a winding face.
    fn seam(&mut self, w: &mut Writer, s: usize) -> usize {
        if let Some(&id) = self.seams.get(&s) {
            return id;
        }
        let seam = &self.plan.seams[s];
        let (from, to) = (self.vertex(w, seam.from), self.vertex(w, seam.to));
        let (p, q) = (
            self.plan.point(self.solid, seam.from),
            self.plan.point(self.solid, seam.to),
        );
        let line = w.curve(&Curve::Line {
            origin: p,
            direction: unit(sub(q, p)).unwrap_or([0.0, 0.0, 1.0]),
        });
        let id = w.add(&format!("EDGE_CURVE('',#{from},#{to},#{line},.T.)"));
        self.seams.insert(s, id);
        id
    }
}

fn logical(v: bool) -> &'static str {
    if v {
        ".T."
    } else {
        ".F."
    }
}

fn list(ids: &[usize]) -> String {
    let parts: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    parts.join(",")
}

/// The uncertainty (mm) of a file whose edges all lie on their faces.
pub const UNCERTAINTY: f64 = 1e-5;
/// The largest uncertainty (mm) written.
pub const UNCERTAINTY_MOST: f64 = 0.1;
/// SolidCraft takes three times the distance of an edge from its face as the edge's gap and
/// gives every edge whose gap is above the file's uncertainty a tolerance of its own.
pub(crate) const GAP_PER_DISTANCE: f64 = 3.0;
/// How many times the uncertainty the shortest edge and the nearest two vertices must be
/// apart: SolidCraft does not take an uncertainty above the shortest edge ("read at" a
/// quarter of that edge), and what it then reads can be an open body.
const SMALLEST_PER_UNCERTAINTY: f64 = 2.0;

/// The length (mm) written as the file's uncertainty (docs/inventor/MAPPING.md "The uncertainty
/// written"): three times the largest distance found between an edge and a face it bounds
/// ([`Solid::edge_off`]), rounded up to two digits, so that SolidCraft counts every edge as
/// lying on its faces. [`UNCERTAINTY`] as before when no edge is that far off, when that
/// length is above [`UNCERTAINTY_MOST`] or not well below the solid's smallest edge, when it
/// reaches the size of a thin face ([`Solid::band`], [`thinnest_face`]), and when
/// a face is written in pieces (`winding.rs`: the pieces' edges are shorter than the stored).
pub fn uncertainty(solid: &Solid) -> f64 {
    let wanted = wanted_uncertainty(solid);
    if wanted > UNCERTAINTY
        && !crate::winding::plan(solid, &thin_ring_outers(solid))
            .faces
            .is_empty()
    {
        return UNCERTAINTY;
    }
    wanted
}

/// [`uncertainty`] but for the faces written in pieces.
fn wanted_uncertainty(solid: &Solid) -> f64 {
    let gap = GAP_PER_DISTANCE * solid.edge_off;
    if !(gap.is_finite() && gap > UNCERTAINTY) {
        return UNCERTAINTY;
    }
    let digit = 10f64.powf(gap.log10().floor() - 1.0);
    let up = (gap / digit).ceil() * digit;
    // the product as a short decimal: 2.5e-4, not 0.00025000000000000001
    let up: f64 = format!("{up:.1e}").parse().unwrap_or(up);
    let shortest = if solid.shortest_edge > 0.0 {
        solid.shortest_edge
    } else {
        f64::INFINITY
    };
    let smallest = shortest.min(nearest_vertices(solid));
    let band = if solid.band > 0.0 {
        solid.band
    } else {
        f64::INFINITY
    };
    let thinnest = band.min(thinnest_face(solid));
    if up > UNCERTAINTY_MOST || up * SMALLEST_PER_UNCERTAINTY > smallest || up >= thinnest {
        return UNCERTAINTY;
    }
    up
}

/// The smallest size (mm) of a face on a cone or torus that the uncertainty must stay below
/// (docs/inventor/MAPPING.md "The uncertainty written"): of a face on a cone (not a cylinder), how far
/// its vertices and edges reach along the axis (a cone so flat that it hardly rises over its
/// face); of a face on a torus, the radius of the circle its tube's centre runs on (a torus
/// whose tube nearly meets the axis). Infinite without such a face. A face on a cylinder that
/// is as thin is no harm unless two of its edges run that close ([`Solid::band`]): a sliver
/// between two edges that meet at its ends came in right with any uncertainty tried.
fn thinnest_face(solid: &Solid) -> f64 {
    let mut thinnest = f64::INFINITY;
    for face in &solid.faces {
        match &solid.surfaces[face.surface] {
            Surface::Cone {
                centre, axis, sine, ..
            } if *sine != 0.0 => {
                let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
                let mut along = |p: V3| {
                    let h = dot(sub(p, *centre), *axis);
                    low = low.min(h);
                    high = high.max(h);
                };
                for l in &face.loops {
                    match l {
                        Loop::Vertex(v) => along(solid.points[*v]),
                        Loop::Edges(uses) => {
                            for &(e, _) in uses {
                                let edge = &solid.edges[e];
                                along(solid.points[edge.start]);
                                along(solid.points[edge.end]);
                                for &p in &solid.inner[e] {
                                    along(p);
                                }
                            }
                        }
                    }
                }
                if high >= low {
                    thinnest = thinnest.min(high - low);
                }
            }
            Surface::Torus { major, .. } => thinnest = thinnest.min(major.abs()),
            _ => {}
        }
    }
    thinnest
}

/// The smallest distance (mm) between two vertices that are not in the same place (within
/// 1e-9 mm); infinite with fewer than two.
fn nearest_vertices(solid: &Solid) -> f64 {
    let mut points = solid.points.clone();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut best = f64::INFINITY;
    for (i, p) in points.iter().enumerate() {
        for q in &points[i + 1..] {
            if q[0] - p[0] >= best {
                break;
            }
            let d = sub(*q, *p);
            let d = dot(d, d).sqrt();
            if d > 1e-9 && d < best {
                best = d;
            }
        }
    }
    best
}

/// A text of [`write`] under another product name, without copying it: the text's head
/// with `name` replaced by `other`, and the rest of the text as it is. `None` when `text` is
/// not what [`write`] gives for `name`.
pub fn renamed<'a>(text: &'a str, name: &str, other: &str) -> Option<(String, &'a str)> {
    // the name stands in the file's name and in the product, which is the fourth instance
    let cut = text.find("\n#5=")? + 1;
    let (head, rest) = text.split_at(cut);
    let (name, other) = (string(name), string(other));
    let file = format!("FILE_NAME('{name}.step'");
    let product = format!("#4=PRODUCT('{name}','{name}'");
    if head.matches(&file).count() != 1 || head.matches(&product).count() != 1 {
        return None;
    }
    let head = head
        .replacen(&file, &format!("FILE_NAME('{other}.step'"), 1)
        .replacen(&product, &format!("#4=PRODUCT('{other}','{other}'"), 1);
    Some((head, rest))
}

/// The STEP file for `solid`; `name` becomes the product name.
pub fn write(solid: &Solid, name: &str) -> String {
    let name = string(name);
    let mut w = Writer {
        text: String::new(),
        next: 1,
    };
    let _ = write!(
        w.text,
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('{name}.step','',(''),(''),'autodesk2sc','autodesk2sc','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n"
    );
    let app = w.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    w.add(&format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"
    ));
    let context = w.add(&format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = w.add(&format!("PRODUCT('{name}','{name}','',(#{context}))"));
    w.add(&format!(
        "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{product}))"
    ));
    let formation = w.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let definition_context = w.add(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let definition = w.add(&format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
    ));
    let shape = w.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    let mm = w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let radian = w.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let steradian = w.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let halved = thin_ring_outers(solid);
    // faces that wind round their axis more than a turn are written in half turns
    let plan = crate::winding::plan(solid, &halved);
    let accuracy = if plan.faces.is_empty() {
        wanted_uncertainty(solid)
    } else {
        UNCERTAINTY
    };
    let accuracy = w.add(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{mm},'distance_accuracy_value','')",
        real(accuracy)
    ));
    let geometry = w.add(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{accuracy}))\
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{radian},#{steradian}))REPRESENTATION_CONTEXT('',''))"
    ));
    let origin = w.placement([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);

    let mut topology = Topology {
        solid,
        plan: &plan,
        halved,
        vertices: HashMap::new(),
        curves: HashMap::new(),
        turned: HashMap::new(),
        edges: HashMap::new(),
        seams: HashMap::new(),
    };
    let mut surfaces: HashMap<usize, (usize, bool)> = HashMap::new();
    let mut items = vec![origin];
    // a sphere is the same surface whatever its frame: turn it away from the edges
    let mut written = solid.surfaces.clone();
    // STEP has no elliptical cone: an exact rational net over the heights its faces reach
    for (index, reach) in cone_faces(solid) {
        if let Some(net) = elliptical_cone(&solid.surfaces[index], &reach) {
            written[index] = Surface::Spline(net);
        }
    }
    // a border just beside the faces is read slowly: such a surface is written further
    for (index, more) in spline_borders(solid) {
        if let Surface::Spline(net) = &written[index] {
            if let Some(longer) = net.longer(more) {
                written[index] = Surface::Spline(longer);
            }
        }
    }
    for (index, points) in sphere_points(solid) {
        if let Surface::Sphere {
            centre,
            pole,
            u,
            radius,
            ..
        } = &mut written[index]
        {
            (*pole, *u) = sphere_frame(*centre, *pole, *u, *radius, &points);
        }
    }
    for (index, outer) in solid.solids.iter().enumerate() {
        let no_voids = Vec::new();
        let voids = solid.voids.get(index).unwrap_or(&no_voids);
        let mut shells = Vec::new();
        for (nth, faces) in std::iter::once(outer).chain(voids).enumerate() {
            // a void is written as a shell seen from inside the void, then turned over
            let void = nth > 0;
            let mut face_ids = Vec::new();
            for &f in faces {
                let face = &solid.faces[f];
                if let Some(pieces) = plan.faces.get(&f) {
                    for piece in pieces {
                        let mut bounds = Vec::new();
                        for parts in &piece.loops {
                            let mut oriented = Vec::new();
                            for &part in parts {
                                let (id, along) = match part {
                                    Part::Edge { edge, piece, along } => {
                                        (topology.edge(&mut w, edge)[piece], along)
                                    }
                                    Part::Seam { seam, along } => {
                                        (topology.seam(&mut w, seam), along)
                                    }
                                };
                                oriented.push(w.add(&format!(
                                    "ORIENTED_EDGE('',*,*,#{id},{})",
                                    logical(along)
                                )));
                            }
                            let boundary = w.add(&format!("EDGE_LOOP('',({}))", list(&oriented)));
                            bounds.push(
                                w.add(&format!("FACE_BOUND('',#{boundary},{})", logical(!void))),
                            );
                        }
                        // the same surface with its seam across the axis from the piece
                        let mut surface = written[face.surface].clone();
                        if let Surface::Cone { major, .. } = &mut surface {
                            *major = piece.reference;
                        }
                        let (surface, as_stored) = w.surface(&surface);
                        face_ids.push(w.add(&format!(
                            "ADVANCED_FACE('',({}),#{surface},{})",
                            list(&bounds),
                            logical((face.forward == as_stored) != void)
                        )));
                    }
                    continue;
                }
                let mut bounds = Vec::new();
                // a face without an edge loop (a whole ring or ball) is written without
                // bounds: SolidCraft refuses one whose vertex loops are not at its poles
                let edged = face.loops.iter().any(|l| matches!(l, Loop::Edges(_)));
                // a torus face that keeps the handle: its two seam circles as the outer bound
                if let Surface::Torus {
                    centre,
                    axis,
                    u,
                    major,
                    minor,
                    outward,
                } = written[face.surface]
                {
                    let x = perpendicular(axis, u);
                    let seams = (edged && major > 0.0 && major >= minor && minor > 0.0)
                        .then(|| {
                            torus_seams(
                                solid,
                                &face.loops,
                                centre,
                                axis,
                                x,
                                major,
                                face.forward == outward,
                            )
                        })
                        .flatten();
                    if let Some((round_axis, round_tube)) = seams {
                        let away = add(
                            mul(x, round_axis.cos()),
                            mul(cross(axis, x), round_axis.sin()),
                        );
                        let along = cross(axis, away);
                        let up = mul(axis, minor * round_tube.sin());
                        let at = add(add(centre, mul(away, major + minor * round_tube.cos())), up);
                        let at = w.point(at);
                        let vertex = w.add(&format!("VERTEX_POINT('',#{at})"));
                        // the circle round the axis and the circle round the tube
                        let circles = [
                            Curve::Ellipse {
                                centre: add(centre, up),
                                normal: axis,
                                major: away,
                                radius: major + minor * round_tube.cos(),
                                ratio: 1.0,
                            },
                            Curve::Ellipse {
                                centre: add(centre, mul(away, major)),
                                normal: mul(along, -1.0),
                                major: away,
                                radius: minor,
                                ratio: 1.0,
                            },
                        ];
                        let edges = circles.map(|c| {
                            let c = w.curve(&c);
                            w.add(&format!("EDGE_CURVE('',#{vertex},#{vertex},#{c},.T.)"))
                        });
                        // counter-clockwise about the face's normal: round the axis, round the
                        // tube, and both back; the other way round seen from the tube's inside
                        let order = if face.forward == outward {
                            [(0, true), (1, true), (0, false), (1, false)]
                        } else {
                            [(1, true), (0, true), (1, false), (0, false)]
                        };
                        let oriented: Vec<usize> = order
                            .iter()
                            .map(|&(e, along)| {
                                w.add(&format!(
                                    "ORIENTED_EDGE('',*,*,#{},{})",
                                    edges[e],
                                    logical(along)
                                ))
                            })
                            .collect();
                        let boundary = w.add(&format!("EDGE_LOOP('',({}))", list(&oriented)));
                        bounds
                            .push(w.add(&format!("FACE_BOUND('',#{boundary},{})", logical(!void))));
                    }
                }
                for l in face.loops.iter().filter(|_| edged) {
                    let boundary = match l {
                        Loop::Vertex(v) => {
                            let v = topology.vertex(&mut w, Vertex::Stored(*v));
                            w.add(&format!("VERTEX_LOOP('',#{v})"))
                        }
                        Loop::Edges(uses) => {
                            let mut oriented = Vec::new();
                            for &(e, along) in uses {
                                let mut parts = topology.edge(&mut w, e);
                                if !along {
                                    parts.reverse();
                                }
                                for id in parts {
                                    oriented.push(w.add(&format!(
                                        "ORIENTED_EDGE('',*,*,#{id},{})",
                                        logical(along)
                                    )));
                                }
                            }
                            w.add(&format!("EDGE_LOOP('',({}))", list(&oriented)))
                        }
                    };
                    // a loop runs counter-clockwise about the stored normal
                    bounds.push(w.add(&format!("FACE_BOUND('',#{boundary},{})", logical(!void))));
                }
                let (surface, as_stored) = match surfaces.get(&face.surface) {
                    Some(&known) => known,
                    None => {
                        let made = w.surface(&written[face.surface]);
                        surfaces.insert(face.surface, made);
                        made
                    }
                };
                face_ids.push(w.add(&format!(
                    "ADVANCED_FACE('',({}),#{surface},{})",
                    list(&bounds),
                    logical((face.forward == as_stored) != void)
                )));
            }
            let shell = w.add(&format!("CLOSED_SHELL('',({}))", list(&face_ids)));
            shells.push(if void {
                w.add(&format!("ORIENTED_CLOSED_SHELL('',*,#{shell},.F.)"))
            } else {
                shell
            });
        }
        items.push(if shells.len() == 1 {
            w.add(&format!("MANIFOLD_SOLID_BREP('',#{})", shells[0]))
        } else {
            w.add(&format!(
                "BREP_WITH_VOIDS('',#{},({}))",
                shells[0],
                list(&shells[1..])
            ))
        });
    }
    let representation = w.add(&format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),#{geometry})",
        list(&items)
    ));
    w.add(&format!(
        "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
    ));
    w.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    w.text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reals_always_have_a_point() {
        assert_eq!(real(2.0), "2.");
        assert_eq!(real(-0.0), "0.");
        assert_eq!(real(-11.5), "-11.5");
        assert_eq!(real(2.5e-16), "2.5E-16");
        assert_eq!(real(1e-7), "1.E-7");
        assert_eq!(real(3e20), "3.E20");
    }

    #[test]
    fn strings_are_escaped() {
        assert_eq!(string("it's"), "it''s");
        assert_eq!(string("Tür\\1"), "T\\X2\\00FC\\X0\\r\\\\1");
    }

    /// Adds a box from `lo` to `hi` and returns its faces; `void`: seen from inside.
    fn cube(s: &mut Solid, lo: f64, hi: f64, void: bool) -> Vec<usize> {
        use crate::brep::{Edge, Face};
        let base = s.points.len();
        for i in 0..8 {
            let at = |bit: usize| if i & bit != 0 { hi } else { lo };
            s.points.push([at(1), at(2), at(4)]);
        }
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        let quads = [
            ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
            ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
            ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
            ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
            ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
            ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
        ];
        let mut faces = Vec::new();
        for (mut quad, mut normal) in quads {
            if void {
                quad.reverse();
                normal = mul(normal, -1.0);
            }
            let mut uses = Vec::new();
            for i in 0..4 {
                let (a, b) = (base + quad[i], base + quad[(i + 1) % 4]);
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
                    s.edges.len() - 1
                });
                uses.push((e, a == key.0));
            }
            s.surfaces.push(Surface::Plane {
                origin: s.points[base + quad[0]],
                normal,
                u: [0.0; 3],
            });
            s.faces.push(Face {
                surface: s.surfaces.len() - 1,
                forward: true,
                loops: vec![Loop::Edges(uses)],
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
            faces.push(s.faces.len() - 1);
        }
        faces
    }

    /// A cube of 10 with a hollow of 4 (936 mm³; SolidCraft measures 936 on this text).
    #[test]
    fn hollow_solid() {
        let mut s = Solid::default();
        let outer = cube(&mut s, 0.0, 10.0, false);
        let inner = cube(&mut s, 3.0, 7.0, true);
        s.solids.push(outer);
        s.voids.push(vec![inner]);
        let text = write(&s, "hollow");
        let count = |what: &str| text.matches(what).count();
        assert_eq!(count("MANIFOLD_SOLID_BREP"), 0);
        assert_eq!(count("BREP_WITH_VOIDS("), 1);
        assert_eq!(count("=CLOSED_SHELL("), 2);
        assert_eq!(count("=ORIENTED_CLOSED_SHELL('',*,#"), 1);
        // the void's faces are written seen from the material and its shell is turned over
        assert_eq!(count("=PLANE("), 12);
        let faces: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("=ADVANCED_FACE("))
            .collect();
        assert!(faces[..6].iter().all(|l| l.ends_with(",.T.);")));
        assert!(faces[6..].iter().all(|l| l.ends_with(",.F.);")));
        let bounds: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("=FACE_BOUND("))
            .collect();
        assert!(bounds[..6].iter().all(|l| l.ends_with(",.T.);")));
        assert!(bounds[6..].iter().all(|l| l.ends_with(",.F.);")));
        // a solid without voids stays a plain one
        s.voids.clear();
        assert_eq!(write(&s, "x").matches("MANIFOLD_SOLID_BREP(").count(), 1);
    }

    #[test]
    fn spline_curves() {
        let line = |weights: Option<Vec<f64>>| {
            let mut w = Writer {
                text: String::new(),
                next: 1,
            };
            w.curve(&Curve::Spline {
                degree: 2,
                knots: vec![0.0, 0.5, 1.0],
                multiplicities: vec![3, 1, 3],
                points: vec![[0.0; 3], [1.0, 2.0, 0.0], [2.0, 2.0, 0.0], [3.0, 0.0, 0.0]],
                weights,
                closed: false,
                tolerance: 0.0,
            });
            w.text.lines().last().unwrap().to_string()
        };
        assert_eq!(
            line(None),
            "#5=B_SPLINE_CURVE_WITH_KNOTS('',2,(#1,#2,#3,#4),.UNSPECIFIED.,.F.,.F.,\
             (3,1,3),(0.,0.5,1.),.UNSPECIFIED.);"
        );
        assert_eq!(
            line(Some(vec![1.0, 0.5, 0.5, 1.0])),
            "#5=(BOUNDED_CURVE()B_SPLINE_CURVE(2,(#1,#2,#3,#4),.UNSPECIFIED.,.F.,.F.)\
             B_SPLINE_CURVE_WITH_KNOTS((3,1,3),(0.,0.5,1.),.UNSPECIFIED.)CURVE()\
             GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE((1.,0.5,0.5,1.))\
             REPRESENTATION_ITEM(''));"
        );
    }

    /// An elliptical cone about the axis through (1, 2, 3) along z: half-axes 4 (along x) and
    /// 2 at its centre, the major one growing by `slope` per unit of height; the stored normal
    /// away from the axis when `cosine` > 0.
    fn oval_cone(slope: f64, cosine: f64) -> Surface {
        let length = (1.0 + slope * slope).sqrt();
        Surface::Cone {
            centre: [1.0, 2.0, 3.0],
            axis: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: 4.0,
            ratio: 0.5,
            sine: slope / length * cosine.signum(),
            cosine: cosine.signum() / length,
        }
    }

    #[test]
    fn elliptical_cone_is_an_exact_net() {
        // (slope, cosine, lowest and highest height of the faces); the apex is at -4 / slope
        for (slope, cosine, low, high) in [
            (0.5, 1.0, 1.0, 3.0),
            (-0.5, -1.0, 1.0, 3.0),
            (0.5, 1.0, -8.0, -2.0),
            (-0.25, 1.0, 10.0, 16.0),
        ] {
            let cone = oval_cone(slope, cosine);
            let reach = |low: f64, high: f64| ConeFaces {
                low,
                high,
                angles: Vec::new(),
            };
            let net = elliptical_cone(&cone, &reach(low, high)).unwrap();
            assert_eq!(net.forward, cosine > 0.0);
            let grid = net.grid().unwrap();
            let [from, to] = [net.knots[1][0], net.knots[1][1]];
            // the faces' heights are inside, the apex not between the ends
            assert!(from <= low && high <= to, "{from} {to}");
            let apex = -4.0 / slope;
            assert!(!(from < apex && apex < to), "{from} {to}");
            for i in 0..=40 {
                for j in 0..=10 {
                    let (u, v) = (0.1 * i as f64, from + (to - from) * j as f64 / 10.0);
                    let [p, du, dv] = net.point(&grid, u, v);
                    // on the cone, at the height of its v
                    let off = cone.distance(p).unwrap();
                    assert!(off < 1e-12, "{slope} {u} {v}: {off}");
                    assert!((p[2] - 3.0 - v).abs() < 1e-12);
                    // the normal away from the axis, except at the apex
                    if cone.scale(v) > 1e-9 {
                        let n = cross(du, dv);
                        assert!(dot(n, [p[0] - 1.0, p[1] - 2.0, 0.0]) > 0.0);
                    }
                }
            }
            // it starts at π/64 round the axis, and is there again after each quarter
            let s = cone.scale(from);
            for (u, quarters) in [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (4.0, 0.0)] {
                let [p, ..] = net.point(&grid, u, from);
                let t = std::f64::consts::PI / 64.0 + quarters * std::f64::consts::FRAC_PI_2;
                let at = [1.0 + 4.0 * s * t.cos(), 2.0 + 2.0 * s * t.sin(), 3.0 + from];
                assert!(crate::geom::near(p, at, 1e-12), "{p:?} {at:?}");
                // (no angle at the apex)
                if let Some(angle) = ellipse_angle(&cone, p) {
                    let turn = 2.0 * std::f64::consts::PI;
                    let off = (angle - t).rem_euclid(turn);
                    assert!(off.min(turn - off) < 1e-12, "{angle} {t}");
                }
            }
        }
        // a face that reaches the apex (to the last bit): the net ends there, in one point
        let reach = ConeFaces {
            low: -8.0 - 1e-15,
            high: -2.0,
            angles: Vec::new(),
        };
        let net = elliptical_cone(&oval_cone(0.5, 1.0), &reach).unwrap();
        assert_eq!(net.knots[1][0], -8.0);
        for i in 0..9 {
            assert!(crate::geom::near(
                net.points[2 * i],
                [1.0, 2.0, -5.0],
                1e-12
            ));
        }
        // no net for a cylinder or a circular cone
        let reach = ConeFaces {
            low: 0.0,
            high: 1.0,
            angles: Vec::new(),
        };
        assert!(elliptical_cone(&tube(2.0, 1.0, 1.0).surfaces[2], &reach).is_none());
        let Surface::Cone { sine, cosine, .. } = oval_cone(0.5, 1.0) else {
            unreachable!()
        };
        let round = Surface::Cone {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: 4.0,
            ratio: 1.0,
            sine,
            cosine,
        };
        assert!(elliptical_cone(&round, &reach).is_none());
    }

    #[test]
    fn elliptical_cone_starts_clear_of_the_axes_and_vertices() {
        let step = std::f64::consts::PI / 64.0;
        let degree = 1f64.to_radians();
        // nothing in the way: the first angle off the ellipse's axes
        assert_eq!(net_start(&[]), step);
        assert_eq!(net_start(&[0.0, std::f64::consts::PI]), step);
        // a vertex at π/64 (or a quarter turn on) is passed by
        assert_eq!(net_start(&[step + std::f64::consts::FRAC_PI_2]), 2.0 * step);
        assert_eq!(net_start(&[-step, step + 0.2 * degree]), 2.0 * step);
        assert_eq!(
            net_start(&[-step, step + 0.2 * degree, 2.0 * step - 0.3 * degree]),
            3.0 * step
        );
        // with vertices everywhere the clearest is taken
        let crowded: Vec<f64> = (0..400).map(|i| i as f64 * 0.9 * degree).collect();
        let start = net_start(&crowded);
        assert!(start > 0.0 && start < std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn elliptical_frustum_is_written_with_its_net() {
        // the tube's outer wall made an elliptical cone: half-axes 4 and 2 at the bottom,
        // 5 and 2.5 at the top
        let mut s = tube(4.0, 1.0, 2.0);
        s.surfaces[2] = oval_cone(0.5, 1.0);
        if let Surface::Cone { centre, .. } = &mut s.surfaces[2] {
            *centre = [0.0; 3];
        }
        for (curve, h) in [(0, 0.0), (1, 2.0)] {
            if let Curve::Ellipse { radius, ratio, .. } = &mut s.curves[curve] {
                *radius = 4.0 + 0.5 * h;
                *ratio = 0.5;
            }
            s.points[curve] = [4.0 + 0.5 * h, 0.0, h];
        }
        let reach = cone_faces(&s);
        assert_eq!(reach.len(), 1);
        assert_eq!((reach[&2].low, reach[&2].high), (0.0, 2.0));
        // the two vertices are on the major axis
        assert_eq!(reach[&2].angles, [0.0; 4]);
        let text = write(&s, "frustum");
        assert!(!text.contains("CONICAL_SURFACE"));
        // along the axis from 0 to 2, and a quarter of that and a thousandth of 4 more
        assert!(text.contains(
            "B_SPLINE_SURFACE_WITH_KNOTS((3,2,2,2,3),(2,2),(0.,1.,2.,3.,4.),(-0.504,2.504),\
             .UNSPECIFIED.)"
        ));
        assert!(text.contains("RATIONAL_B_SPLINE_SURFACE(((1.,1.),(0.7071067811865476,"));
    }

    #[test]
    fn elliptical_cylinder_is_a_swept_ellipse() {
        let mut w = Writer {
            text: String::new(),
            next: 1,
        };
        let (_, as_stored) = w.surface(&Surface::Cone {
            centre: [1.0, 2.0, 3.0],
            axis: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: 5.0,
            ratio: 0.4,
            sine: 0.0,
            cosine: -1.0,
        });
        // the normal points to the axis: not the STEP one
        assert!(!as_stored);
        let lines: Vec<&str> = w.text.lines().collect();
        assert_eq!(lines[4], "#5=ELLIPSE('',#4,5.,2.);");
        assert_eq!(lines[5], "#6=DIRECTION('',(0.,0.,1.));");
        assert_eq!(lines[6], "#7=VECTOR('',#6,1.);");
        assert_eq!(lines[7], "#8=SURFACE_OF_LINEAR_EXTRUSION('',#5,#7);");
    }

    /// docs/inventor/MAPPING.md "Border of a spline surface beside its faces": a border
    /// 0.0001 mm beyond the faces' vertices is written 0.005 mm further, one on them or well
    /// beyond them stays.
    #[test]
    fn a_border_just_beside_the_faces_is_moved_away() {
        let face = crate::brep::ruled_between_arcs();
        // the four corners of the face, and the lengths of its sides (mm per parameter)
        let corners = [
            face.points[0],
            face.points[5],
            face.points[11],
            face.points[6],
        ];
        let across = (1.4_f64 * 1.4 + 1.5 * 1.5).sqrt();
        let along = [
            std::f64::consts::FRAC_PI_4,
            2.4 * std::f64::consts::FRAC_PI_4,
        ];
        let solid = |net: SplineSurface| Solid {
            points: corners.to_vec(),
            edges: (0..4)
                .map(|i| crate::brep::Edge {
                    start: i,
                    end: (i + 1) % 4,
                    curve: 0,
                    forward: true,
                })
                .collect(),
            surfaces: vec![Surface::Spline(net)],
            faces: vec![crate::brep::Face {
                surface: 0,
                forward: true,
                loops: vec![Loop::Edges((0..4).map(|e| (e, true)).collect())],
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            }],
            ..Solid::default()
        };
        // the surface a given length (mm) larger than the face on every side
        let larger = |mm: f64| face.longer([[mm / across; 2], [mm / along[1]; 2]]).unwrap();
        assert!(spline_borders(&solid(face.clone())).is_empty());
        assert!(spline_borders(&solid(larger(0.01))).is_empty());
        let more = spline_borders(&solid(larger(0.0001)))[&0];
        for end in 0..2 {
            assert!(
                (more[0][end] * across - BORDER_FURTHER).abs() < 1e-6,
                "{more:?}"
            );
            // along: by the vertices on the small arc, where a parameter is fewest mm (the
            // arc's two cubic pieces run within half a percent of an even speed)
            assert!(
                (more[1][end] * along[0] - BORDER_FURTHER).abs() < 0.005 * BORDER_FURTHER,
                "{more:?}"
            );
        }
        // a solid whose edges lie further off their faces stays as stored
        let mut loose = solid(larger(0.0001));
        loose.edge_off = 0.01;
        assert!(spline_borders(&loose).is_empty());
        // a direction the surface is closed in stays
        let mut closed = larger(0.0001);
        closed.closed[1] = true;
        let more = spline_borders(&solid(closed))[&0];
        assert!(more[0][0] > 0.0 && more[1] == [0.0; 2], "{more:?}");
    }

    #[test]
    fn spline_surfaces() {
        let line = |weights: Option<Vec<f64>>| {
            let mut w = Writer {
                text: String::new(),
                next: 1,
            };
            let (_, as_stored) = w.surface(&Surface::Spline(SplineSurface {
                degree: [2, 1],
                knots: [vec![0.0, 1.0], vec![0.0, 3.0]],
                multiplicities: [vec![3, 3], vec![2, 2]],
                count: [3, 2],
                points: vec![
                    [2.0, 0.0, 0.0],
                    [2.0, 0.0, 3.0],
                    [2.0, 2.0, 0.0],
                    [2.0, 2.0, 3.0],
                    [0.0, 2.0, 0.0],
                    [0.0, 2.0, 3.0],
                ],
                weights,
                closed: [true, false],
                forward: false,
                tolerance: 0.0,
                search: [0; 2],
            }));
            assert!(!as_stored);
            w.text.lines().last().unwrap().to_string()
        };
        // one list of points per u
        assert_eq!(
            line(None),
            "#7=B_SPLINE_SURFACE_WITH_KNOTS('',2,1,((#1,#2),(#3,#4),(#5,#6)),.UNSPECIFIED.,\
             .T.,.F.,.F.,(3,3),(2,2),(0.,1.),(0.,3.),.UNSPECIFIED.);"
        );
        assert_eq!(
            line(Some(vec![1.0, 1.0, 0.5, 0.5, 1.0, 1.0])),
            "#7=(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,((#1,#2),(#3,#4),(#5,#6)),.UNSPECIFIED.,\
             .T.,.F.,.F.)B_SPLINE_SURFACE_WITH_KNOTS((3,3),(2,2),(0.,1.),(0.,3.),.UNSPECIFIED.)\
             GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(((1.,1.),(0.5,0.5),(1.,1.)))\
             REPRESENTATION_ITEM('')SURFACE());"
        );
    }

    #[test]
    fn torus_kinds() {
        let torus = |major: f64, minor: f64, outward: bool| {
            let mut w = Writer {
                text: String::new(),
                next: 1,
            };
            let (_, as_stored) = w.surface(&Surface::Torus {
                centre: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                u: [1.0, 0.0, 0.0],
                major,
                minor,
                outward,
            });
            let line = w.text.lines().last().unwrap().to_string();
            (line.split_once('=').unwrap().1.to_string(), as_stored)
        };
        assert_eq!(
            torus(5.0, 1.0, false),
            ("TOROIDAL_SURFACE('',#4,5.,1.);".to_string(), false)
        );
        // the tube crosses the axis: outer part, then inner part with its normal the other way
        assert_eq!(
            torus(1.0, 3.0, true),
            (
                "DEGENERATE_TOROIDAL_SURFACE('',#4,1.,3.,.T.);".to_string(),
                true
            )
        );
        assert_eq!(
            torus(-1.0, 3.0, true),
            (
                "DEGENERATE_TOROIDAL_SURFACE('',#4,1.,3.,.F.);".to_string(),
                false
            )
        );
    }

    /// A tube about z from 0 to `h` with the radii `ro` and `ri`: two flat rings and two
    /// cylinders, every circle one edge. The inner circles start across from the outer ones.
    fn tube(ro: f64, ri: f64, h: f64) -> Solid {
        use crate::brep::{Edge, Face};
        let mut s = Solid::default();
        let z = [0.0, 0.0, 1.0];
        // edges 0 to 3: outer bottom, outer top, inner bottom, inner top
        for (r, at, x) in [(ro, 0.0, ro), (ro, h, ro), (ri, 0.0, -ri), (ri, h, -ri)] {
            s.points.push([x, 0.0, at]);
            s.curves.push(Curve::Ellipse {
                centre: [0.0, 0.0, at],
                normal: z,
                major: [1.0, 0.0, 0.0],
                radius: r,
                ratio: 1.0,
            });
            let i = s.points.len() - 1;
            s.edges.push(Edge {
                start: i,
                end: i,
                curve: i,
                forward: true,
            });
            s.inner.push([[0.0; 3]; 3]);
        }
        let plane = |at: f64| Surface::Plane {
            origin: [0.0, 0.0, at],
            normal: z,
            u: [1.0, 0.0, 0.0],
        };
        let wall = |r: f64| Surface::Cone {
            centre: [0.0; 3],
            axis: z,
            major: [1.0, 0.0, 0.0],
            radius: r,
            ratio: 1.0,
            sine: 0.0,
            cosine: 1.0,
        };
        s.surfaces = vec![plane(h), plane(0.0), wall(ro), wall(ri)];
        let face = |surface: usize, forward: bool, loops: [(usize, bool); 2]| Face {
            surface,
            forward,
            loops: loops.iter().map(|&l| Loop::Edges(vec![l])).collect(),
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        };
        s.faces = vec![
            face(0, true, [(3, false), (1, true)]),
            face(1, false, [(0, false), (2, true)]),
            face(2, true, [(0, true), (1, false)]),
            face(3, false, [(2, false), (3, true)]),
        ];
        s.solids = vec![vec![0, 1, 2, 3]];
        s
    }

    #[test]
    fn outer_circle_of_a_thin_ring_is_two_arcs() {
        // SolidCraft 0.44.1 measures the first as written here with the area 1960.919 and the
        // volume 97.0752; with whole outer circles it says "faces turned over" and gives
        // the area less twice a ring
        let thin = write(&tube(15.5, 15.4, 10.0), "tube");
        assert_eq!(thin.matches("=EDGE_CURVE(").count(), 6);
        assert_eq!(thin.matches("=VERTEX_POINT(").count(), 6);
        assert!(thin.contains("CARTESIAN_POINT('',(-15.5,0.,10.))"));
        // the two arcs follow each other in a loop that runs along the circle, and come in
        // the other order in the loop of the cylinder that runs against it
        let loops: Vec<&str> = thin.lines().filter(|l| l.contains("=EDGE_LOOP(")).collect();
        assert_eq!(
            loops.iter().filter(|l| l.matches('#').count() == 3).count(),
            4
        );
        assert_eq!(thin.matches("=ADVANCED_FACE(").count(), 4);
        // a wide ring stays as stored
        let wide = write(&tube(15.5, 10.0, 10.0), "tube");
        assert_eq!(wide.matches("=EDGE_CURVE(").count(), 4);
        assert!(thin_ring_outers(&tube(15.5, 10.0, 10.0)).is_empty());
        assert_eq!(
            thin_ring_outers(&tube(15.5, 15.4, 10.0)),
            HashSet::from([0, 1])
        );
    }

    /// SolidCraft 0.52.0 takes a closed edge on a B-spline along its curve whatever
    /// same_sense says (a round bar with cubic rims: right with `.T.`, "faces turned over" or
    /// "a face with several loops around its axis" with `.F.` on the curve turned round).
    #[test]
    fn closed_spline_edge_runs_along_its_curve() {
        let mut s = tube(15.5, 10.0, 10.0);
        // the outer top circle as a closed rational spline that runs clockwise about z,
        // its edge against it
        let (r, d) = (15.5, 15.5 * std::f64::consts::SQRT_2);
        let ring = [
            [r, 0.0],
            [d, -d],
            [0.0, -r],
            [-d, -d],
            [-r, 0.0],
            [-d, d],
            [0.0, r],
            [d, d],
            [r, 0.0],
        ];
        let spline = |closed: bool| Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0, 2.0, 3.0, 4.0],
            multiplicities: vec![3, 2, 2, 2, 3],
            points: ring.iter().map(|p| [p[0], p[1], 10.0]).collect(),
            weights: Some(
                (0..9)
                    .map(|i| if i % 2 == 0 { 1.0 } else { 0.5_f64.sqrt() })
                    .collect(),
            ),
            closed,
            tolerance: 0.0,
        };
        s.curves[1] = spline(true);
        s.edges[1].forward = false;
        let text = write(&s, "bar");
        let edges: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("=EDGE_CURVE("))
            .collect();
        assert_eq!(edges.len(), 4);
        assert!(edges.iter().all(|l| l.ends_with(",.T.);")), "{edges:?}");
        // the curve is written once, turned round: counter-clockwise, knots -4 to 0
        assert_eq!(text.matches("RATIONAL_B_SPLINE_CURVE(").count(), 1);
        assert!(text.contains("B_SPLINE_CURVE_WITH_KNOTS((3,2,2,2,3),(-4.,-3.,-2.,-1.,0.)"));
        // its second point is the one before the last of the stored curve
        let lines: Vec<&str> = text.lines().collect();
        let second = lines
            .iter()
            .position(|l| l.contains("(21.9203102167829") && !l.contains(",-21.92"))
            .unwrap();
        assert!(lines[second - 1].contains("(15.5,0.,10.))"));
        assert!(lines[second + 1].contains("(0.,15.5,10.))"));
        // an edge along its curve, and an open edge against its curve, stay as stored
        s.edges[1].forward = true;
        let text = write(&s, "bar");
        assert!(text.contains("B_SPLINE_CURVE_WITH_KNOTS((3,2,2,2,3),(0.,1.,2.,3.,4.)"));
        s.edges[1].forward = false;
        s.points.push([-15.5, 0.0, 10.0]);
        s.edges[1].end = s.points.len() - 1;
        s.curves[1] = spline(false);
        let text = write(&s, "bar");
        assert!(text.contains("B_SPLINE_CURVE_WITH_KNOTS((3,2,2,2,3),(0.,1.,2.,3.,4.)"));
        let against = text
            .lines()
            .filter(|l| l.contains("=EDGE_CURVE(") && l.ends_with(",.F.);"));
        assert_eq!(against.count(), 1);
    }

    /// A face on the torus about z (radii 20 and 5) bounded by one loop of two edges round
    /// the place (angle round the axis 1.5, round the tube 0): a small four-sided patch when
    /// `patch`, else all of the torus but that patch.
    fn torus_face(patch: bool) -> Solid {
        use crate::brep::{Edge, Face};
        let on = |u: f64, v: f64| {
            let rho = 20.0 + 5.0 * v.cos();
            [rho * u.cos(), rho * u.sin(), 5.0 * v.sin()]
        };
        let polyline = |uv: [[f64; 2]; 3]| Curve::Spline {
            degree: 1,
            knots: vec![0.0, 1.0, 2.0],
            multiplicities: vec![2, 1, 2],
            points: uv.iter().map(|q| on(q[0], q[1])).collect(),
            weights: None,
            closed: false,
            tolerance: 0.0,
        };
        let mut s = Solid::default();
        s.points = vec![on(1.4, -0.3), on(1.6, 0.3)];
        // up the side at 1.4 and along the top; down the side at 1.6 and back along the bottom
        s.curves = vec![
            polyline([[1.4, -0.3], [1.4, 0.3], [1.6, 0.3]]),
            polyline([[1.6, 0.3], [1.6, -0.3], [1.4, -0.3]]),
        ];
        s.edges = vec![
            Edge {
                start: 0,
                end: 1,
                curve: 0,
                forward: true,
            },
            Edge {
                start: 1,
                end: 0,
                curve: 1,
                forward: true,
            },
        ];
        s.inner = vec![[[0.0; 3]; 3]; 2];
        s.surfaces = vec![Surface::Torus {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
            major: 20.0,
            minor: 5.0,
            outward: true,
        }];
        // seen from outside the loop above runs clockwise: the face is outside it
        let uses = if patch {
            vec![(1, false), (0, false)]
        } else {
            vec![(0, true), (1, true)]
        };
        s.faces = vec![Face {
            surface: 0,
            forward: true,
            loops: vec![Loop::Edges(uses)],
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        }];
        s.solids = vec![vec![0]];
        s
    }

    /// A sliver on the torus about z whose tube reaches the axis (radii 2 and 2), from the
    /// axis point out between the angles 0.03 and 0 round the axis. The axis point is stored
    /// off the axis by rounding: the vertex towards the angle `vertex`, the end of the edge
    /// that comes back to it towards `end`.
    fn sliver_from_the_axis_point(vertex: f64, end: f64) -> Solid {
        use std::f64::consts::PI;
        let mut s = torus_face(true);
        let on = |u: f64, v: f64| {
            let rho = 2.0 + 2.0 * v.cos();
            [rho * u.cos(), rho * u.sin(), 2.0 * v.sin()]
        };
        let line = |points: Vec<V3>| Curve::Spline {
            degree: 1,
            knots: (0..points.len()).map(|k| k as f64).collect(),
            multiplicities: (0..points.len())
                .map(|k| if k == 0 || k + 1 == points.len() { 2 } else { 1 })
                .collect(),
            points,
            weights: None,
            closed: false,
            tolerance: 0.0,
        };
        let noise = |a: f64| [1e-15 * a.cos(), 1e-15 * a.sin(), 0.0];
        s.points = vec![noise(vertex), on(0.0, 1.5 * PI)];
        s.curves = vec![
            line(vec![noise(vertex), on(0.03, 1.02 * PI), on(0.03, 1.5 * PI), on(0.0, 1.5 * PI)]),
            line(vec![on(0.0, 1.5 * PI), on(0.0, 1.02 * PI), noise(end)]),
        ];
        let Surface::Torus { major, minor, .. } = &mut s.surfaces[0] else {
            unreachable!()
        };
        (*major, *minor) = (2.0, 2.0);
        s.faces[0].loops = vec![Loop::Edges(vec![(0, true), (1, true)])];
        s
    }

    /// The angle round the axis of a point on the axis is rounding noise, and another in the
    /// plugin than on the command line (`Life Fitness IC7.f3d`: such a sliver was the whole
    /// torus but the sliver in the plugin, 158 mm³ less, and SolidCraft read both).
    #[test]
    fn a_torus_loop_through_the_axis_point_does_not_follow_its_rounding() {
        let mut answers = Vec::new();
        for vertex in [0.0, 1.5, 3.0, -1.5, -3.0] {
            for end in [0.0, 1.5, 3.0, -1.5, -3.0] {
                for forward in [true, false] {
                    let mut s = sliver_from_the_axis_point(vertex, end);
                    s.faces[0].forward = forward;
                    let text = write(&s, "sliver");
                    answers.push((forward, text.matches("=CIRCLE(").count(), text.matches("=EDGE_LOOP(").count()));
                }
            }
        }
        // the same for every rounding; one way round it is the sliver, bounded by its loop
        for pair in answers.chunks(2) {
            assert_eq!(pair, &answers[..2], "{answers:?}");
        }
        assert!(answers[..2].iter().any(|a| (a.1, a.2) == (0, 1)), "{answers:?}");
    }

    /// SolidCraft 0.52.0 reads a torus face that is the torus but for some holes as those
    /// holes ("faces turned over", the ring without mass) unless its two seam circles bound
    /// it (an eyebolt: 15489.1596 mm³ with them, as its history builds; 6960.2 without).
    #[test]
    fn torus_face_that_keeps_the_handle_gets_its_seam_circles() {
        let text = write(&torus_face(false), "ring");
        // the circle round the axis and the circle round the tube, on one vertex, each once
        // along and once against, as the first bound
        assert_eq!(text.matches("=CIRCLE(").count(), 2);
        let face = text
            .lines()
            .find(|l| l.contains("=ADVANCED_FACE("))
            .unwrap();
        assert_eq!(face.matches('#').count(), 4, "{face}");
        let loops: Vec<&str> = text.lines().filter(|l| l.contains("=EDGE_LOOP(")).collect();
        assert_eq!(loops.len(), 2);
        assert_eq!(loops[0].matches('#').count(), 5);
        let senses: Vec<bool> = text
            .lines()
            .filter(|l| l.contains("=ORIENTED_EDGE("))
            .take(4)
            .map(|l| l.ends_with(",.T.);"))
            .collect();
        assert_eq!(senses, [true, true, false, false]);
        // they keep clear of the hole: across the axis and across the tube from it
        let (round_axis, round_tube) = torus_seams(
            &torus_face(false),
            &torus_face(false).faces[0].loops,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            20.0,
            true,
        )
        .unwrap();
        assert!((round_axis - (1.5 + std::f64::consts::PI)).abs() < 1e-9);
        assert!((round_tube - std::f64::consts::PI).abs() < 1e-9);
        // a patch is bounded by its loop alone
        let text = write(&torus_face(true), "patch");
        assert_eq!(text.matches("=CIRCLE(").count(), 0);
        assert_eq!(text.matches("=EDGE_LOOP(").count(), 1);
        // seen from the tube's inside the same loop bounds the patch
        let mut inside = torus_face(false);
        inside.faces[0].forward = false;
        assert_eq!(write(&inside, "patch").matches("=CIRCLE(").count(), 0);
    }

    /// SolidCraft takes three times an edge's distance from its face as the edge's gap and
    /// compares it with the file's uncertainty (measured 2026-11-26 on 0.49.1).
    #[test]
    fn uncertainty_is_the_gap_of_the_edges() {
        let mut s = tube(15.5, 10.0, 10.0);
        // every edge on its faces: as before
        assert_eq!(uncertainty(&s), 1e-5);
        assert!(write(&s, "tube").contains(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#10,'distance_accuracy_value','')"
        ));
        // below the default it stays
        s.edge_off = 3e-6;
        assert_eq!(uncertainty(&s), 1e-5);
        // three times the distance, rounded up to two digits
        s.edge_off = 8.076611694551872e-5;
        assert_eq!(uncertainty(&s), 2.5e-4);
        assert!(write(&s, "tube").contains("LENGTH_MEASURE(0.00025),"));
        s.edge_off = 0.004559918376643851;
        assert_eq!(uncertainty(&s), 0.014);
        s.edge_off = 0.002;
        assert_eq!(uncertainty(&s), 0.006);
        s.edge_off = 1.0 / 3.0 * 1e-3;
        assert_eq!(uncertainty(&s), 0.001);
        // nothing else in the text depends on it
        let (a, b) = (write(&tube(15.5, 10.0, 10.0), "tube"), write(&s, "tube"));
        assert_eq!(
            a.lines()
                .filter(|l| !l.contains("UNCERTAINTY_MEASURE"))
                .collect::<Vec<_>>(),
            b.lines()
                .filter(|l| !l.contains("UNCERTAINTY_MEASURE"))
                .collect::<Vec<_>>()
        );
        // more than the most, or a distance that is no number: as before, never a part of it
        s.edge_off = 0.0334;
        assert_eq!(uncertainty(&s), 1e-5);
        s.edge_off = 0.0333;
        assert_eq!(uncertainty(&s), 0.1);
        s.edge_off = f64::NAN;
        assert_eq!(uncertainty(&s), 1e-5);
    }

    /// SolidCraft does not take an uncertainty above the shortest edge, and near it a body
    /// came in open: the uncertainty stays as before unless the smallest edge and the nearest
    /// two vertices are twice as far apart.
    #[test]
    fn uncertainty_stays_below_the_smallest_edge() {
        // the tube's four vertices: (15.5, 0, 0), (15.5, 0, 10), (-10, 0, 0), (-10, 0, 10)
        let mut s = tube(15.5, 10.0, 10.0);
        assert_eq!(nearest_vertices(&s), 10.0);
        s.edge_off = 0.002;
        s.shortest_edge = 0.012;
        assert_eq!(uncertainty(&s), 0.006);
        s.shortest_edge = 0.0119;
        assert_eq!(uncertainty(&s), 1e-5);
        assert!(write(&s, "tube").contains("LENGTH_MEASURE(1.E-5),"));
        // two vertices nearer than any edge is long, but not two in the same place
        s.shortest_edge = 1.0;
        s.points.push([15.5, 0.0, 0.0]);
        assert_eq!(uncertainty(&s), 0.006);
        s.points.push([15.5, 0.011, 0.0]);
        assert_eq!(nearest_vertices(&s), 0.011);
        assert_eq!(uncertainty(&s), 1e-5);
    }

    /// A thin band between two edges of a face, a nearly flat cone and a torus whose tube
    /// nearly meets its axis each keep the uncertainty as before once it reaches them
    /// (SolidCraft then read open bodies or another volume).
    #[test]
    fn uncertainty_stays_below_the_thinnest_face() {
        let mut s = tube(15.5, 10.0, 10.0);
        s.shortest_edge = 1.0;
        s.edge_off = 0.002;
        assert_eq!(uncertainty(&s), 0.006);
        // a band: the uncertainty must stay below it
        s.band = 0.0061;
        assert_eq!(uncertainty(&s), 0.006);
        s.band = 0.006;
        assert_eq!(uncertainty(&s), 1e-5);
        s.band = 0.0;
        // the tube's walls are cylinders: their height is no limit, a cone's is
        let cone = |sine: f64| Surface::Cone {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius: 15.5,
            ratio: 1.0,
            sine,
            cosine: (1.0 - sine * sine).sqrt(),
        };
        s.edge_off = 2.0;
        s.shortest_edge = 100.0;
        assert_eq!(thinnest_face(&s), f64::INFINITY);
        s.surfaces[2] = cone(0.999);
        assert_eq!(thinnest_face(&s), 10.0);
        s.edge_off = 0.002;
        // the outer wall's circles 0.004 apart along the axis
        s.points[1][2] = 0.004;
        s.inner[0] = [[15.5, 0.0, 0.0]; 3];
        s.inner[1] = [[15.5, 0.0, 0.004]; 3];
        assert!((thinnest_face(&s) - 0.004).abs() < 1e-12);
        assert_eq!(uncertainty(&s), 1e-5);
        // as thin a cylinder is no limit
        s.surfaces[2] = cone(0.0);
        assert_eq!(thinnest_face(&s), f64::INFINITY);
        s.points[1][2] = 10.0;
        s.inner[1] = [[15.5, 0.0, 10.0]; 3];
        // a torus whose tube's centre runs on a circle smaller than the uncertainty
        s.surfaces[2] = Surface::Torus {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
            major: 0.0059,
            minor: 7.0,
            outward: true,
        };
        assert_eq!(uncertainty(&s), 1e-5);
        s.surfaces[2] = Surface::Torus {
            centre: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
            major: 0.0061,
            minor: 7.0,
            outward: true,
        };
        assert_eq!(uncertainty(&s), 0.006);
    }

    #[test]
    fn sphere_frame_avoids_edges_through_a_pole() {
        let (pole, u) = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        // no loop to go by: the stored frame stays when no edge comes near its poles
        let mut points = SpherePoints::default();
        for i in 0..8 {
            let t = i as f64 * std::f64::consts::TAU / 8.0;
            points.on_edges.push([2.0 * t.cos(), 2.0 * t.sin(), 0.0]);
        }
        assert_eq!(sphere_frame([0.0; 3], pole, u, 2.0, &points), (pole, u));
        // a whole circle through both stored poles (the end of a round pin): the pole goes
        // to its normal, the circle then runs around the pole
        let mut points = SpherePoints::default();
        for i in 0..8 {
            let t = i as f64 * std::f64::consts::TAU / 8.0;
            points.on_edges.push([2.0 * t.cos(), 0.0, 2.0 * t.sin()]);
        }
        points.loops.push([0.0, -1.0, 0.0]);
        let (axis, x) = sphere_frame([0.0; 3], pole, u, 2.0, &points);
        assert_eq!(axis, [0.0, -1.0, 0.0]);
        assert!(dot(axis, x).abs() < 1e-12);
        // of two loops the one whose direction is clearer of all edges
        points.loops.push([1.0, 0.0, 0.0]);
        assert_eq!(
            sphere_frame([0.0; 3], pole, u, 2.0, &points).0,
            [0.0, -1.0, 0.0]
        );
        // edges through the stored poles and no loop direction: a direction clear of them
        points.loops.clear();
        let (axis, _) = sphere_frame([0.0; 3], pole, u, 2.0, &points);
        assert!(axis[1].abs() > 0.5);
    }

    /// Solids on a sphere of radius 100 about the origin, cut by planes: built for the frame
    /// rule (MAPPING.md "Frame of a sphere"), with the stored frame (pole z, seam x).
    struct Ball {
        s: Solid,
    }

    impl Ball {
        const R: f64 = 100.0;

        fn new() -> Ball {
            let mut s = Solid::default();
            s.surfaces.push(Surface::Sphere {
                centre: [0.0; 3],
                pole: [0.0, 0.0, 1.0],
                u: [1.0, 0.0, 0.0],
                radius: Self::R,
                outward: true,
            });
            Ball { s }
        }

        fn point(&mut self, p: V3) -> usize {
            self.s.points.push(p);
            self.s.points.len() - 1
        }

        fn curve(&mut self, c: Curve) -> usize {
            self.s.curves.push(c);
            self.s.curves.len() - 1
        }

        fn edge(&mut self, start: usize, end: usize, curve: usize) -> usize {
            use crate::brep::Edge;
            self.s.edges.push(Edge {
                start,
                end,
                curve,
                forward: true,
            });
            self.s.inner.push([[0.0; 3]; 3]);
            self.s.edges.len() - 1
        }

        fn surface(&mut self, surface: Surface) -> usize {
            self.s.surfaces.push(surface);
            self.s.surfaces.len() - 1
        }

        fn plane(&mut self, origin: V3, normal: V3) -> usize {
            let u = perpendicular(normal, [1.0, 0.0, 0.0]);
            self.surface(Surface::Plane { origin, normal, u })
        }

        fn face(&mut self, surface: usize, loops: Vec<Vec<(usize, bool)>>) -> usize {
            use crate::brep::Face;
            self.s.faces.push(Face {
                surface,
                forward: true,
                loops: loops.into_iter().map(Loop::Edges).collect(),
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
            self.s.faces.len() - 1
        }

        /// The circle where the plane n · x = d meets the sphere, one closed edge running
        /// anticlockwise about n.
        fn circle(&mut self, n: V3, d: f64) -> usize {
            let n = unit(n).unwrap();
            let major = perpendicular(n, [0.0, 0.0, 1.0]);
            let rho = (Self::R * Self::R - d * d).sqrt();
            let v = self.point(add(mul(n, d), mul(major, rho)));
            let c = self.curve(Curve::Ellipse {
                centre: mul(n, d),
                normal: n,
                major,
                radius: rho,
                ratio: 1.0,
            });
            self.edge(v, v, c)
        }

        /// The ball where n · x ≥ d: the sphere's cap and a disc.
        fn cap(mut self, n: V3, d: f64) -> Solid {
            let e = self.circle(n, d);
            let n = unit(n).unwrap();
            let cap = self.face(0, vec![vec![(e, true)]]);
            let p = self.plane(mul(n, d), mul(n, -1.0));
            let disc = self.face(p, vec![vec![(e, false)]]);
            self.s.solids.push(vec![cap, disc]);
            self.s
        }

        /// The ball where n · x ≥ d as a hollow in a cube of 300 (the sphere's face then looks
        /// at its centre).
        fn cap_hollow(self, n: V3, d: f64) -> Solid {
            let mut s = self.cap(n, d);
            for face in s.faces.iter_mut() {
                face.forward = !face.forward;
                for l in face.loops.iter_mut() {
                    if let Loop::Edges(uses) = l {
                        uses.reverse();
                        for u in uses.iter_mut() {
                            u.1 = !u.1;
                        }
                    }
                }
            }
            let hollow = s.solids.remove(0);
            let outer = cube(&mut s, -150.0, 150.0, false);
            s.solids.push(outer);
            s.voids.push(vec![hollow]);
            s
        }

        /// The ball where a ≤ n · x ≤ b.
        fn band(mut self, n: V3, a: f64, b: f64) -> Solid {
            let (ea, eb) = (self.circle(n, a), self.circle(n, b));
            let n = unit(n).unwrap();
            let band = self.face(0, vec![vec![(ea, true)], vec![(eb, false)]]);
            let p = self.plane(mul(n, b), n);
            let top = self.face(p, vec![vec![(eb, true)]]);
            let p = self.plane(mul(n, a), mul(n, -1.0));
            let bottom = self.face(p, vec![vec![(ea, false)]]);
            self.s.solids.push(vec![band, top, bottom]);
            self.s
        }

        /// The whole ball: one sphere face without loops.
        fn whole(mut self) -> Solid {
            let f = self.face(0, Vec::new());
            self.s.solids.push(vec![f]);
            self.s
        }

        /// The ball where n1 · x ≥ d and n2 · x ≥ d: a lens of the sphere between two arcs
        /// and two flat faces meeting in a line.
        fn lens(mut self, n1: V3, n2: V3, d: f64) -> Solid {
            let (n1, n2) = (unit(n1).unwrap(), unit(n2).unwrap());
            let along = unit(cross(n1, n2)).unwrap();
            // the point of both planes nearest to the centre, then along their line
            let (c12, nn) = (dot(n1, n2), 1.0 - dot(n1, n2).powi(2));
            let base = add(mul(n1, d * (1.0 - c12) / nn), mul(n2, d * (1.0 - c12) / nn));
            let half = (Self::R * Self::R - dot(base, base)).sqrt();
            let pa = add(base, mul(along, -half));
            let pb = add(base, mul(along, half));
            let (a, b) = (self.point(pa), self.point(pb));
            let arc = |ball: &mut Ball, n: V3, other: V3| {
                let rho = (Self::R * Self::R - d * d).sqrt();
                let centre = mul(n, d);
                let major = unit(sub(pa, centre)).unwrap();
                let c = ball.curve(Curve::Ellipse {
                    centre,
                    normal: n,
                    major,
                    radius: rho,
                    ratio: 1.0,
                });
                // the arc from a to b anticlockwise about n, or from b to a: the one in the other half space
                let minor = cross(n, major);
                let tb = dot(sub(pb, centre), minor).atan2(dot(sub(pb, centre), major));
                let tb = tb.rem_euclid(std::f64::consts::TAU);
                let mid = add(
                    centre,
                    add(
                        mul(major, rho * (tb / 2.0).cos()),
                        mul(minor, rho * (tb / 2.0).sin()),
                    ),
                );
                if dot(mid, other) >= d {
                    (ball.edge(a, b, c), true)
                } else {
                    (ball.edge(b, a, c), false)
                }
            };
            let (e1, a_to_b1) = arc(&mut self, n1, n2);
            let (e2, a_to_b2) = arc(&mut self, n2, n1);
            assert_ne!(a_to_b1, a_to_b2);
            let l = self.curve(Curve::Line {
                origin: pa,
                direction: along,
            });
            let line = self.edge(a, b, l);
            let lens = self.face(0, vec![vec![(e1, true), (e2, true)]]);
            // the flat faces: the arc against itself, then the line from the arc's start
            let p1 = self.plane(mul(n1, d), mul(n1, -1.0));
            let f1 = self.face(p1, vec![vec![(e1, false), (line, a_to_b1)]]);
            let p2 = self.plane(mul(n2, d), mul(n2, -1.0));
            let f2 = self.face(p2, vec![vec![(e2, false), (line, a_to_b2)]]);
            self.s.solids.push(vec![lens, f1, f2]);
            self.s
        }

        /// Two solids from one sphere: the ball where n · x ≥ d and where n · x ≤ -d.
        fn two_caps(mut self, n: V3, d: f64) -> Solid {
            let e = self.circle(n, d);
            let f = self.circle(mul(n, -1.0), d);
            let n = unit(n).unwrap();
            let cap = self.face(0, vec![vec![(e, true)]]);
            let p = self.plane(mul(n, d), mul(n, -1.0));
            let disc = self.face(p, vec![vec![(e, false)]]);
            let cap2 = self.face(0, vec![vec![(f, true)]]);
            let p = self.plane(mul(n, -d), n);
            let disc2 = self.face(p, vec![vec![(f, false)]]);
            self.s.solids = vec![vec![cap, disc], vec![cap2, disc2]];
            self.s
        }

        /// The ball with a groove round it: where |n · x| < g the material ends at the
        /// radius rho from the axis n. Two sphere faces, two flat rings and a cylinder.
        fn groove(mut self, n: V3, g: f64, rho: f64) -> Solid {
            let n = unit(n).unwrap();
            let (eu, el) = (self.circle(n, g), self.circle(n, -g));
            let major = perpendicular(n, [0.0, 0.0, 1.0]);
            let inner = |ball: &mut Ball, at: f64| {
                let v = ball.point(add(mul(n, at), mul(major, rho)));
                let c = ball.curve(Curve::Ellipse {
                    centre: mul(n, at),
                    normal: n,
                    major,
                    radius: rho,
                    ratio: 1.0,
                });
                ball.edge(v, v, c)
            };
            let (it, ib) = (inner(&mut self, g), inner(&mut self, -g));
            let upper = self.face(0, vec![vec![(eu, true)]]);
            let lower = self.face(0, vec![vec![(el, false)]]);
            let p = self.plane(mul(n, g), mul(n, -1.0));
            let top = self.face(p, vec![vec![(eu, false)], vec![(it, true)]]);
            let p = self.plane(mul(n, -g), n);
            let bottom = self.face(p, vec![vec![(el, true)], vec![(ib, false)]]);
            let wall = self.surface(Surface::Cone {
                centre: [0.0; 3],
                axis: n,
                major,
                radius: rho,
                ratio: 1.0,
                sine: 0.0,
                cosine: 1.0,
            });
            let cylinder = self.face(wall, vec![vec![(it, false)], vec![(ib, true)]]);
            self.s
                .solids
                .push(vec![upper, lower, top, bottom, cylinder]);
            self.s
        }
    }

    /// The shapes of the frame rule: a name and whether one of its faces must hold a pole.
    fn sphere_shapes() -> Vec<(&'static str, bool, Solid)> {
        let (th, al) = (9.7f64.to_radians(), 10f64.to_radians());
        let d = Ball::R * al.cos();
        let n = [1.0, 0.2, 0.1];
        vec![
            ("cap_small", false, Ball::new().cap(n, 60.0)),
            ("cap_flat", false, Ball::new().cap(n, 99.0)),
            ("cap_half", true, Ball::new().cap(n, 0.0)),
            // the stored pole on its edge, and every axis round it between the circle's samples
            ("half_y", true, Ball::new().cap([0.0, 1.0, 0.0], 0.0)),
            ("cap_big", true, Ball::new().cap(n, -60.0)),
            ("cap_almost_whole", true, Ball::new().cap(n, -99.0)),
            ("cap_on_pole", false, Ball::new().cap([0.0, 0.0, 1.0], 60.0)),
            ("band", false, Ball::new().band(n, -30.0, 50.0)),
            ("band_thin", false, Ball::new().band(n, -1.0, 1.0)),
            ("whole", true, Ball::new().whole()),
            // a lens 0.6 degrees wide, as the face of VE-151 LiftingLug
            (
                "lens",
                false,
                Ball::new().lens([th.cos(), 0.0, th.sin()], [th.cos(), 0.0, -th.sin()], d),
            ),
            (
                "lens_wide",
                false,
                Ball::new().lens(
                    [0.9f64.cos(), 0.0, 0.9f64.sin()],
                    [0.9f64.cos(), 0.0, -0.9f64.sin()],
                    20.0,
                ),
            ),
            (
                "lens_pole",
                false,
                Ball::new().lens([0.0, th.sin(), th.cos()], [0.0, -th.sin(), th.cos()], d),
            ),
            (
                "lens_big",
                true,
                Ball::new().lens([th.cos(), 0.0, th.sin()], [th.cos(), 0.0, -th.sin()], -d),
            ),
            (
                "x_almost_whole",
                true,
                Ball::new().cap([1.0, 0.0, 0.0], -99.0),
            ),
            ("x_flat", false, Ball::new().cap([1.0, 0.0, 0.0], 99.0)),
            ("hollow_cap", false, Ball::new().cap_hollow(n, 60.0)),
            (
                "hollow_cap_y",
                false,
                Ball::new().cap_hollow([0.0, -1.0, 0.0], 85.0),
            ),
            ("two_caps", false, Ball::new().two_caps(n, 10.0)),
            ("groove", false, Ball::new().groove(n, 3.0, 90.0)),
        ]
    }

    fn frame_of(solid: &Solid) -> (V3, V3, SpherePoints) {
        let Surface::Sphere {
            centre,
            pole,
            u,
            radius,
            ..
        } = solid.surfaces[0]
        else {
            panic!()
        };
        let points = sphere_points(solid).remove(&0).unwrap();
        let (axis, x) = sphere_frame(centre, pole, u, radius, &points);
        (axis, x, points)
    }

    #[test]
    fn sphere_faces_seen_from_their_side() {
        let (_, _, cap) = frame_of(&Ball::new().cap([1.0, 0.0, 0.0], 60.0));
        assert!(on_a_face([0.0; 3], &cap, [100.0, 0.0, 0.0]));
        assert!(!on_a_face([0.0; 3], &cap, [-100.0, 0.0, 0.0]));
        assert!(!on_a_face([0.0; 3], &cap, [0.0, 100.0, 0.0]));
        let (_, _, band) = frame_of(&Ball::new().band([1.0, 0.0, 0.0], -30.0, 50.0));
        assert!(on_a_face([0.0; 3], &band, [0.0, 0.0, 100.0]));
        assert!(!on_a_face([0.0; 3], &band, [100.0, 0.0, 0.0]));
        assert!(!on_a_face([0.0; 3], &band, [-100.0, 0.0, 0.0]));
        let (_, _, whole) = frame_of(&Ball::new().whole());
        assert!(on_a_face([0.0; 3], &whole, [0.0, 0.0, 100.0]));
        // the lens holds its middle, not a point a degree beside it
        let th = 9.7f64.to_radians();
        let d = Ball::R * 10f64.to_radians().cos();
        let (_, _, lens) =
            frame_of(&Ball::new().lens([th.cos(), 0.0, th.sin()], [th.cos(), 0.0, -th.sin()], d));
        assert!(on_a_face([0.0; 3], &lens, [100.0, 0.0, 0.0]));
        let a = 1f64.to_radians();
        assert!(!on_a_face(
            [0.0; 3],
            &lens,
            [100.0 * a.cos(), 0.0, 100.0 * a.sin()]
        ));
    }

    #[test]
    fn sphere_pole_outside_the_faces_when_it_can_be() {
        // SolidCraft 0.48.1 refuses many a face that holds its frame's pole, and read every
        // face whose poles were outside (MAPPING.md "Frame of a sphere")
        for (name, must_hold, solid) in sphere_shapes() {
            let (axis, x, points) = frame_of(&solid);
            assert!(
                (dot(axis, axis) - 1.0).abs() < 1e-12 && dot(axis, x).abs() < 1e-12,
                "{name}"
            );
            let held = [axis, mul(axis, -1.0)]
                .iter()
                .any(|&d| on_a_face([0.0; 3], &points, mul(d, Ball::R)));
            assert_eq!(held, must_hold, "{name}");
            if must_hold && !points.loops.is_empty() {
                // as before: round the loop that is clearest of the edges
                assert!(points.loops.contains(&axis), "{name}");
            }
        }
        // the lens of the lifting lug: the pole goes beside it, far from its arcs
        let (axis, _, _) = frame_of(&sphere_shapes()[10].2);
        assert!(axis[1].abs() > 0.99, "{axis:?}");
    }

    #[test]
    fn face_without_edge_loop_has_no_bounds() {
        // a whole ball whose face holds two vertices: written without bounds, whatever frame
        let mut ball = Ball::new();
        let (n, s) = (
            ball.point([Ball::R, 0.0, 0.0]),
            ball.point([-Ball::R, 0.0, 0.0]),
        );
        let mut solid = ball.whole();
        solid.faces[0].loops = vec![Loop::Vertex(n), Loop::Vertex(s)];
        let text = write(&solid, "ball");
        assert!(text.contains("ADVANCED_FACE('',(),#"), "{text}");
        assert!(!text.contains("VERTEX_LOOP") && !text.contains("FACE_BOUND"));
        assert!(text.contains("SPHERICAL_SURFACE('',#"));
    }

    /// The shapes as STEP into $SHAPES_OUT, to be read by solidcraft-cli eval.
    #[test]
    #[ignore]
    fn write_sphere_shapes() {
        let out = std::env::var("SHAPES_OUT").unwrap();
        for (name, _, solid) in sphere_shapes() {
            std::fs::write(format!("{out}/{name}.step"), write(&solid, name)).unwrap();
        }
    }

    #[test]
    fn perpendicular_falls_back() {
        let x = perpendicular([0.0, 0.0, 1.0], [0.0, 0.0, 5.0]);
        assert_eq!(x, [1.0, 0.0, 0.0]);
        let y = perpendicular([0.0, 0.0, 1.0], [0.0, 2.0, 5.0]);
        assert_eq!(y, [0.0, 1.0, 0.0]);
    }
}
