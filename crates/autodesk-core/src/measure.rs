//! What SolidCraft measures of a design or of a stored solid's STEP ([`Measure`]), whether its
//! reading of that STEP can be the reference ([`unusable`]) and how far the stored solid may be
//! from the true shape ([`Tolerance`]). The same for every system: the reference is the solid
//! stored in the file (CLAUDE.md).

use serde_json::{json, Value};

use crate::brep::{Solid, SplineSurface, Surface};
use crate::geom::{cross, dot, V3};

/// What SolidCraft measures of a design or STEP file, all bodies together.
#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub bodies: usize,
    pub volume: f64,
    pub area: f64,
    pub faces: u64,
    /// The faces its kernel holds (`kernel.faces`); `None` when a body does not say. `faces`
    /// counts neighbouring faces on one surface (the halves of a hole) as one.
    pub kernel_faces: Option<u64>,
    /// The shells its kernel holds (`kernel.shells`): one per separate piece and one per void,
    /// so splitting pieces into bodies leaves the total as it is; `None` when a body does not say.
    pub shells: Option<u64>,
    /// For the stored solid: its separate pieces as the reader counts them
    /// (`Reference::pieces`, set with [`Measure::with_pieces`]); SolidCraft's reply does not
    /// say, so `None` from [`Measure::from_reply`].
    pub pieces: Option<usize>,
    pub min: V3,
    pub max: V3,
    /// Centre of mass of all bodies; `None` when they have no volume.
    pub com: Option<V3>,
    /// Bodies SolidCraft reports as not closed or skipped as open.
    pub open: usize,
    /// The bodies it lists that it does not report as not closed: the solid bodies.
    pub closed: usize,
    /// The bodies' notes and the reply's warnings.
    pub notes: Vec<String>,
}

fn triple(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

impl Measure {
    /// From the reply of `solidcraft-cli eval` or of the command `inspect.measure`
    /// (`bodies[]` with `volume_mm3`, `area_mm2`, `faces`, `bbox` and `center_of_mass`).
    /// `None` when there is no body.
    pub fn from_reply(reply: &Value) -> Option<Measure> {
        let bodies = reply.get("bodies")?.as_array()?;
        let mut m = Measure {
            bodies: 0,
            volume: 0.0,
            area: 0.0,
            faces: 0,
            kernel_faces: Some(0),
            shells: Some(0),
            pieces: None,
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
            com: None,
            open: reply
                .pointer("/total/open_bodies_skipped")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            closed: 0,
            notes: Vec::new(),
        };
        let texts = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|n| n.as_str().map_or_else(|| n.to_string(), str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        m.notes.extend(texts(reply.get("warnings")));
        // what the import of a STEP file says ("N faces turned over") stands on its feature
        for step in reply
            .get("timeline")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            m.notes.extend(
                step.get("warning")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
        }
        let mut moment = [0.0; 3];
        for b in bodies {
            let volume = b.get("volume_mm3").and_then(Value::as_f64).unwrap_or(0.0);
            m.bodies += 1;
            if b.get("closed") == Some(&Value::Bool(false)) {
                m.open += 1;
            } else {
                m.closed += 1;
            }
            m.notes.extend(texts(b.get("notes")));
            m.volume += volume;
            m.area += b.get("area_mm2").and_then(Value::as_f64).unwrap_or(0.0);
            m.faces += b.get("faces").and_then(Value::as_u64).unwrap_or(0);
            m.kernel_faces = match (
                m.kernel_faces,
                b.pointer("/kernel/faces").and_then(Value::as_u64),
            ) {
                (Some(sum), Some(n)) => Some(sum + n),
                _ => None,
            };
            m.shells = match (
                m.shells,
                b.pointer("/kernel/shells").and_then(Value::as_u64),
            ) {
                (Some(sum), Some(n)) => Some(sum + n),
                _ => None,
            };
            if let (Some(lo), Some(hi)) = (
                triple(b.pointer("/bbox/min")),
                triple(b.pointer("/bbox/max")),
            ) {
                for i in 0..3 {
                    m.min[i] = m.min[i].min(lo[i]);
                    m.max[i] = m.max[i].max(hi[i]);
                }
            }
            if let Some(c) = triple(b.get("center_of_mass")) {
                for i in 0..3 {
                    moment[i] += c[i] * volume;
                }
            }
        }
        if m.bodies == 0 {
            return None;
        }
        if m.volume != 0.0 {
            m.com = Some(moment.map(|v| v / m.volume));
        }
        Some(m)
    }

    /// The stored solid's measure with the number of its pieces (`Reference::pieces`).
    pub fn with_pieces(mut self, pieces: usize) -> Measure {
        self.pieces = Some(pieces);
        self
    }

    pub fn bbox(&self) -> [V3; 2] {
        [self.min, self.max]
    }

    pub fn to_json(&self) -> Value {
        json!({ "bodies": self.bodies, "volume": self.volume, "area": self.area, "faces": self.faces,
                "min": self.min, "max": self.max, "com": self.com })
    }
}

/// Why SolidCraft's reading of the stored solid's STEP (`stored`, measured) cannot be the
/// reference although the STEP is written: an open body, another number of bodies or fewer
/// faces than were written (`solids`, `faces`), or faces turned over. Empty when it can.
/// The faces counted are the kernel's when SolidCraft gives them: its own count takes
/// neighbouring faces on one surface as one face, so it is smaller for a body that is whole.
pub fn unusable(stored: &Measure, solids: usize, faces: usize) -> Vec<String> {
    let mut why = Vec::new();
    if stored.open > 0 {
        why.push("SolidCraft reads the stored solid as an open body".to_string());
    }
    // the reasons are the same words for every part, so they can be counted
    if stored.bodies != solids {
        why.push("SolidCraft reads another number of bodies than stored".to_string());
    }
    // more faces is fine: SolidCraft may split a closed face at its seam
    if (stored.kernel_faces.unwrap_or(0).max(stored.faces) as usize) < faces {
        why.push("SolidCraft leaves faces of the stored solid out".to_string());
    }
    if stored.notes.iter().any(|n| n.contains("turned over")) {
        why.push("SolidCraft turns faces of the stored solid over".to_string());
    }
    why
}

/// How far the stored solid may be from the true part, from what the stored data say
/// (docs/inventor/MAPPING.md "Approximated faces"). All 0 when the stored solid is exact.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tolerance {
    /// The largest fit tolerance of a face and gap of a tolerant vertex or edge (mm).
    pub mm: f64,
    /// Σ over the approximated spline surfaces of fit tolerance × area of the whole net (mm³):
    /// at least the volume between those faces and the true ones, since a face is a part of
    /// its net.
    pub approximated_mm3: f64,
    /// The largest gap of a tolerant vertex or edge (mm).
    pub gap_mm: f64,
    /// How far the stored edges lie off their faces where that is written into the STEP as
    /// its uncertainty (`step::uncertainty` above `step::UNCERTAINTY`; mm), else 0. SolidCraft
    /// names only the edges further off than that ([`reported_gap`]), so the comparison takes
    /// the larger of the two ([`edge_gap`]).
    pub edge_off_mm: f64,
}

/// Area of a whole spline net (mm²), by 3-point Gauss rules on every knot span; 0 when the
/// net does not fit its knots.
pub fn net_area(net: &SplineSurface) -> f64 {
    // (the knots alone: a grid of the net's points, built to be thrown away, was a quarter
    // of the work on a body with a thread)
    let Some(grid) = net.knots_alone() else {
        return 0.0;
    };
    // the knot range of each direction: from the knot after the first `degree` to the one
    // before the last `degree` (counted with multiplicity)
    let spans = [0, 1].map(|d| {
        let full: Vec<f64> = net.knots[d]
            .iter()
            .zip(&net.multiplicities[d])
            .flat_map(|(k, m)| std::iter::repeat(*k).take(*m))
            .collect();
        let (lo, hi) = (full[net.degree[d]], full[net.count[d]]);
        net.knots[d]
            .windows(2)
            .map(|w| (w[0].max(lo), w[1].min(hi)))
            .filter(|(a, b)| b > a)
            .collect::<Vec<_>>()
    });
    const X: [f64; 3] = [-0.774_596_669_241_483_4, 0.0, 0.774_596_669_241_483_4];
    const W: [f64; 3] = [5.0 / 9.0, 8.0 / 9.0, 5.0 / 9.0];
    let mut area = 0.0;
    for &(u0, u1) in &spans[0] {
        for &(v0, v1) in &spans[1] {
            let (hu, hv) = ((u1 - u0) / 2.0, (v1 - v0) / 2.0);
            for (xu, wu) in X.iter().zip(W) {
                for (xv, wv) in X.iter().zip(W) {
                    let [_, du, dv] = net.point(&grid, u0 + hu * (1.0 + xu), v0 + hv * (1.0 + xv));
                    let n = cross(du, dv);
                    area += wu * wv * hu * hv * dot(n, n).sqrt();
                }
            }
        }
    }
    if area.is_finite() {
        area
    } else {
        0.0
    }
}

impl Tolerance {
    /// What `solid` allows: its tolerances and the area of its approximated nets.
    pub fn of(solid: &Solid) -> Tolerance {
        let mut seen = Vec::new();
        let mut approximated = 0.0;
        for face in &solid.faces {
            if let Surface::Spline(net) = &solid.surfaces[face.surface] {
                if net.tolerance > 0.0 && !seen.contains(&face.surface) {
                    seen.push(face.surface);
                    approximated += net.tolerance * net_area(net);
                }
            }
        }
        Tolerance {
            mm: solid.surface_tolerance().max(solid.gap),
            approximated_mm3: approximated,
            gap_mm: solid.gap,
            edge_off_mm: Some(crate::step::uncertainty(solid))
                .filter(|u| *u > crate::step::UNCERTAINTY)
                .unwrap_or(0.0),
        }
    }
}

/// What SolidCraft says when it reads a STEP body whose edges lie off their faces (the
/// approximate intersection curves of a stored solid), as a warning of the import feature:
/// "solid #139: 4 edges lie off their faces' surfaces by more than 0.00001 mm: their
/// tolerances are the gaps they have (up to 1.417e-3 mm)" (0.45.0; docs/inventor/MAPPING.md "The gap
/// SolidCraft finds").
pub const EDGE_GAP: &str = "edges lie off their faces' surfaces";

/// The largest gap (mm) between edges and faces SolidCraft reports in the notes of the stored
/// solid's measure ([`EDGE_GAP`], the "up to" of each); 0 when it reports none.
pub fn reported_gap(want: &Measure) -> f64 {
    want.notes
        .iter()
        .flat_map(|n| n.split("; "))
        .filter(|n| n.contains(EDGE_GAP))
        .filter_map(|n| {
            let (_, rest) = n.split_once("(up to ")?;
            let (number, _) = rest.split_once(" mm)")?;
            number.trim().parse::<f64>().ok()
        })
        .filter(|g| g.is_finite() && *g > 0.0)
        .fold(0.0, f64::max)
}

/// The gap (mm) between the stored body's edges and their faces that the comparison widens the
/// area by: what SolidCraft reports on `want` ([`reported_gap`]: the edges further off than the
/// STEP's uncertainty) or the uncertainty written ([`Tolerance::edge_off_mm`]), the larger.
pub fn edge_gap(want: &Measure, tolerance: &Tolerance) -> f64 {
    reported_gap(want).max(tolerance.edge_off_mm)
}

/// The tolerance (mm) the comparison with the stored solid `want` uses, for the reports: the
/// reader's, or the gap between `want`'s edges and faces ([`edge_gap`]) when that is larger.
pub fn tolerance_mm(want: &Measure, tolerance: &Tolerance) -> f64 {
    tolerance.mm.max(edge_gap(want, tolerance))
}
