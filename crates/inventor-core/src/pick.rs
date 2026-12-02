//! A point that picks a face of a stored body (docs/inventor/MAPPING.md "Faces").
//!
//! SolidCraft takes a face as a point on it. The point is looked for well inside the face:
//! from places on its edges straight into the face, as far as the way stays clear of every
//! edge of the face. Lengths are mm.

use crate::blend::nearest;
use crate::brep::{distance_from_curve, Face, Loop, Solid, Surface};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};

/// A place on the way from the edge counts as inside the face while every edge of the face is
/// at least this share of the way gone away from it.
const CLEAR: f64 = 0.6;

/// How many lengths of the way into the face are tried from each place: the size of the face,
/// then each time the square root of a half of the one before.
const LENGTHS: i32 = 28;

fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// A point of `face` that lies as far from the face's edges as the places tried allow, or
/// `None` when no point is worked out (a surface without a nearest-point rule, a face
/// without edges, a face too thin for the places tried).
///
/// The way from a place `b` on an edge to the point never comes nearer to an edge of the face
/// than [`CLEAR`] of the distance from `b`, so it does not leave the face; edges are taken as
/// their whole curves, which only makes the test stricter.
pub fn face_point(solid: &Solid, face: &Face) -> Option<V3> {
    let surface = solid.surfaces.get(face.surface)?;
    let grid = match surface {
        Surface::Spline(net) => Some(net.grid()?),
        _ => None,
    };
    // the point of the surface nearest to `p` and the outward normal of the face there
    let foot = |p: V3| -> Option<(V3, V3)> {
        let (q, normal) = match (surface, &grid) {
            (Surface::Spline(net), Some(grid)) => {
                let (_, [u, v]) = net.nearest(grid, p);
                let [q, du, dv] = net.point(grid, u, v);
                let n = unit(cross(du, dv))?;
                (q, if net.forward { n } else { mul(n, -1.0) })
            }
            _ => nearest(surface, p)?,
        };
        Some((
            q,
            if face.forward {
                normal
            } else {
                mul(normal, -1.0)
            },
        ))
    };
    let mut curves: Vec<usize> = Vec::new();
    // places on the edges: the point and the direction into the face
    let mut starts: Vec<(V3, V3)> = Vec::new();
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for l in &face.loops {
        let Loop::Edges(uses) = l else { continue };
        for &(e, along) in uses {
            let edge = solid.edges.get(e)?;
            if !curves.contains(&edge.curve) {
                curves.push(edge.curve);
            }
            let inner = solid.inner.get(e)?;
            let mut points = [
                *solid.points.get(edge.start)?,
                inner[0],
                inner[1],
                inner[2],
                *solid.points.get(edge.end)?,
            ];
            if !along {
                points.reverse();
            }
            for p in points {
                for i in 0..3 {
                    low[i] = low[i].min(p[i]);
                    high[i] = high[i].max(p[i]);
                }
            }
            for k in 1..4 {
                let Some(tangent) = unit(sub(points[k + 1], points[k - 1])) else {
                    continue;
                };
                let Some((b, normal)) = foot(points[k]) else {
                    continue;
                };
                // the face lies on the left of its loops, seen against its outward normal
                if let Some(into) = unit(cross(normal, tangent)) {
                    starts.push((b, into));
                }
            }
        }
    }
    let size = length(sub(high, low));
    if starts.is_empty() || !size.is_finite() || size <= 0.0 {
        return None;
    }
    let clear = |p: V3| {
        curves
            .iter()
            .map(|&c| distance_from_curve(&solid.curves[c], p))
            .fold(f64::INFINITY, f64::min)
    };
    // (how far from the edges, the point, where it was reached from, how far that is)
    let mut found: Vec<(f64, V3, usize, f64)> = Vec::new();
    for (index, &(b, into)) in starts.iter().enumerate() {
        for i in 0..=LENGTHS {
            let way = size * 0.5f64.powf(i as f64 / 2.0);
            let Some((p, _)) = foot(add(b, mul(into, way))) else {
                continue;
            };
            let room = clear(p);
            if room > 1e-9 * size && room >= CLEAR * length(sub(p, b)) {
                found.push((room, p, index, way));
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    // the shares of the way that are looked at: close to the edge first, then evenly
    let shares: Vec<f64> = (1..=16)
        .rev()
        .map(|k| 0.5f64.powi(k))
        .chain((5..8).map(|j| j as f64 / 8.0))
        .collect();
    found
        .into_iter()
        .find(|&(_, _, index, way)| {
            let (b, into) = starts[index];
            shares.iter().all(|share| {
                foot(add(b, mul(into, way * share)))
                    .is_some_and(|(q, _)| clear(q) >= CLEAR * length(sub(q, b)))
            })
        })
        .map(|(_, p, _, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Solid {
        let path = format!(
            "{}/../../tests/fixtures/{name}.ipt",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        crate::stored_solid(&data, None).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// Nearly every face of the fixtures gets a point; it lies on the face's surface and off
    /// every edge of the face.
    #[test]
    fn points_lie_inside_their_faces() {
        for name in ["seitenteil", "verbinder", "bar"] {
            let solid = fixture(name);
            let mut picked = 0;
            for face in &solid.faces {
                let Some(p) = face_point(&solid, face) else {
                    continue;
                };
                picked += 1;
                let surface = &solid.surfaces[face.surface];
                if let Some((q, _)) = nearest(surface, p) {
                    assert!(length(sub(p, q)) < 1e-6, "{name}: off its surface");
                }
                for l in &face.loops {
                    let Loop::Edges(uses) = l else { continue };
                    for &(e, _) in uses {
                        let curve = &solid.curves[solid.edges[e].curve];
                        assert!(distance_from_curve(curve, p) > 1e-6, "{name}: on an edge");
                    }
                }
            }
            assert!(
                picked * 10 >= solid.faces.len() * 9,
                "{name}: {picked} of {}",
                solid.faces.len()
            );
        }
    }
}
