//! Checking a rebuild against the solid stored in the file (docs/inventor/MAPPING.md "Checking a
//! rebuild"). The reference is the stored solid, written as STEP and measured by SolidCraft
//! like the rebuild: [`Measure`] and [`differences`]. Only when the stored solid cannot be
//! carried over is the bounding box of its vertices used ([`bounding_box`], [`compare`]); that
//! check is weak ("bbox only") and never makes a part correct.

use serde_json::{json, Value};

use crate::brep::{Solid, SplineSurface, Surface};
use crate::geom::{cross, dot, num, V3};
use crate::model::{FeatureNote, Loss, SolidEffect};

const MARK: &[u8] = b"\x0d\x05point";

/// Relative tolerance for volume and area.
pub const REL: f64 = 1e-5;
/// Tolerance (mm) for the bounding box and the centre of mass.
pub const ABS: f64 = 1e-3;
/// Prefix of every verdict and note that rests on the bounding box of stored vertices alone.
pub const BBOX_ONLY: &str = "bbox only";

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
    let Some(grid) = net.grid() else {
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

/// How far each number of a rebuild may be from the stored solid's (absolute: mm³, mm², mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub volume: f64,
    pub area: f64,
    pub bbox: f64,
    pub com: f64,
}

impl Limits {
    /// The limits of an exact match: volume and area [`REL`] relative (at least [`REL`]
    /// absolute), bounding box and centre of mass [`ABS`] mm.
    pub fn exact(want: &Measure) -> Limits {
        Limits {
            volume: REL * want.volume.abs().max(1.0),
            area: REL * want.area.abs().max(1.0),
            bbox: ABS,
            com: ABS,
        }
    }

    /// The limits widened for a stored solid that may be off the true part
    /// (docs/inventor/MAPPING.md "Approximated faces"). The volume between the stored and the true faces
    /// is at most S = min(t·A, approximated + gap·A) (t the largest tolerance, A the area of
    /// the body); for a uniform offset of a convex body the relative change of area stays
    /// below that of the volume (ball 2/3, cylinder 1/2, slab 0), so area gets the same
    /// relative limit S/V; that material lies within the box diagonal D of the centre, so the
    /// centre of mass moves by at most S·D/V; the box by t. Never tighter than
    /// [`Limits::exact`]; with t = 0 these are the exact limits.
    /// The gap SolidCraft reports between the stored body's edges and faces widens the area
    /// only ([`Limits::with_edge_gap`]).
    pub fn widened(want: &Measure, tolerance: &Tolerance) -> Limits {
        let exact = Limits::exact(want);
        let t = tolerance.mm.max(0.0);
        if t == 0.0 {
            return exact;
        }
        let a = want.area.abs();
        let shell =
            (t * a).min(tolerance.approximated_mm3.max(0.0) + tolerance.gap_mm.max(0.0) * a);
        let rel = if want.volume.abs() > 0.0 {
            shell / want.volume.abs()
        } else {
            0.0
        };
        let d: f64 = (0..3)
            .map(|i| (want.max[i] - want.min[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        let com = if d.is_finite() { rel * d } else { 0.0 };
        Limits {
            volume: exact.volume.max(shell),
            area: exact.area.max(rel * a),
            bbox: exact.bbox.max(t),
            com: exact.com.max(com),
        }
    }
}

impl Limits {
    /// The limits with the area widened by the gap `gap` (mm) SolidCraft reports between the
    /// stored body's edges and their faces ([`reported_gap`]): its faces are exact surfaces
    /// trimmed by edges up to `gap` off them, so what SolidCraft measures of their area is off,
    /// the material they bound is not (the parts that show it have volume, bounding box and
    /// centre of mass equal, docs/inventor/MAPPING.md "The gap SolidCraft finds"). The area gets the
    /// relative limit the reader's gaps give it in [`Limits::widened`], gap·A/V; volume, box
    /// and centre of mass stay as they are.
    pub fn with_edge_gap(self, want: &Measure, gap: f64) -> Limits {
        if !(gap > 0.0) || want.volume.abs() == 0.0 {
            return self;
        }
        let a = want.area.abs();
        Limits {
            area: self.area.max(gap * a / want.volume.abs() * a),
            ..self
        }
    }
}

/// The result of comparing a rebuild with the stored solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Equal within [`Limits::exact`].
    Exact,
    /// Not exact, but equal within the limits widened by the stored solid's tolerance: the
    /// stored solid is an approximation and the rebuild agrees with it as far as that goes.
    WithinTolerance,
    Differs,
}

impl Verdict {
    /// As written in the reports: `exact`, `within tolerance`, `differs`.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Exact => "exact",
            Verdict::WithinTolerance => "within tolerance",
            Verdict::Differs => "differs",
        }
    }
}

/// Compares the rebuild `got` with the stored solid `want`, which may be off the true part by
/// `tolerance` (`Reference::tolerance`; all 0 when exact).
/// The differences are those beyond the exact limits for [`Verdict::WithinTolerance`] (what
/// needed the wider limits) and beyond the widened limits for [`Verdict::Differs`].
/// A rebuild with fewer bodies than the stored solid counts as equal when everything else is
/// (owner's decision, 2026-11-20): a join that touches nothing gives one SolidCraft body in
/// several pieces, the STEP one body per piece. So does one with more bodies when the stored
/// solid's pieces account for them (owner's decision, 2026-11-21): a stored body whose pieces
/// touch only along an edge or at a point is one body in the STEP, the rebuild a body per
/// piece ([`in_stored_pieces`]). [`note`] says so in the report.
/// The area limit is widened besides by the gap SolidCraft reports between the stored body's
/// edges and faces ([`Limits::with_edge_gap`]); [`gap_note`] says when that gap made the
/// verdict.
pub fn verdict(
    want: &Measure,
    got: Option<&Measure>,
    tolerance: &Tolerance,
) -> (Verdict, Vec<String>) {
    verdict_within(want, got, tolerance, edge_gap(want, tolerance))
}

/// What the report says beside a verdict within tolerance that only the gap SolidCraft
/// reports between the stored body's edges and faces made one (with the reader's
/// `tolerance` alone it differs); `None` otherwise.
pub fn gap_note(want: &Measure, got: Option<&Measure>, tolerance: &Tolerance) -> Option<String> {
    let gap = edge_gap(want, tolerance);
    (verdict(want, got, tolerance).0 == Verdict::WithinTolerance && verdict_within(want, got, tolerance, 0.0).0 == Verdict::Differs).then(|| {
        format!("the area is compared within the gap of up to {gap} mm between the stored body's edges and their faces (its intersection curves are approximations)")
    })
}

fn verdict_within(
    want: &Measure,
    got: Option<&Measure>,
    tolerance: &Tolerance,
    gap: f64,
) -> (Verdict, Vec<String>) {
    let strict = differences(want, got);
    if strict.is_empty() {
        return (Verdict::Exact, strict);
    }
    if tolerance.mm <= 0.0 && !(gap > 0.0) {
        return (Verdict::Differs, strict);
    }
    let reader = (tolerance.mm > 0.0)
        .then(|| differences_within(want, got, &Limits::widened(want, tolerance)));
    // the gap explains an area that is off and nothing else: it widens the exact limits of
    // the area only, never on top of the reader's tolerance
    let gapped = || {
        gap > 0.0
            && differences_within(want, got, &Limits::exact(want).with_edge_gap(want, gap))
                .is_empty()
    };
    let wide = match reader {
        Some(wide) if wide.is_empty() => wide,
        _ if gapped() => Vec::new(),
        Some(wide) => wide,
        None => strict.clone(),
    };
    if wide.is_empty() {
        // what needed the wider limits; a body count in pieces did not ([`note`])
        let count = got.map(|g| bodies_line(want, g));
        let strict = strict
            .into_iter()
            .filter(|d| Some(d) != count.as_ref())
            .collect();
        (Verdict::WithinTolerance, strict)
    } else {
        (Verdict::Differs, wide)
    }
}

/// Whether the stored-solid reader's reasons (`inventor_core::reference`) say only that the file
/// holds no solid body: every body was read and none is a solid of the part.
pub fn no_solid(blocked: &[String]) -> bool {
    matches!(blocked, [only] if only == crate::brep::NO_SOLID)
}

/// For a file with no solid body ([`no_solid`]): whether the rebuild `got` has a solid body
/// (one SolidCraft does not report as not closed). The verdict is **no solid** when it has
/// none, and the rebuild differs when it has one: nothing in the file stands for it.
pub fn builds_solid(got: Option<&Measure>) -> bool {
    got.is_some_and(|g| g.closed > 0)
}

/// What the report says when the file holds no solid body and the rebuild builds one.
pub fn solid_where_none(got: &Measure) -> String {
    format!(
        "the history builds {} solid bod{} ({:.4} mm³) where the file holds no solid body",
        got.closed,
        if got.closed == 1 { "y" } else { "ies" },
        got.volume
    )
}

/// What the comparison in SolidCraft gave, as far as the choice between the history and the
/// exact body looks at it ([`given`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// The stored solid cannot be carried over, or SolidCraft does not read it right
    /// ([`unusable`]).
    NoReference,
    /// The file holds no solid body ([`no_solid`]) and the history builds none: nothing is
    /// compared, and nothing is wrong.
    NoSolid,
    /// The file holds no solid body, but the history builds one ([`builds_solid`]): it
    /// differs, and there is no exact body to give in its place.
    SolidWhereNone,
    /// Both were measured: [`verdict`].
    Compared(Verdict),
    /// The history or the stored solid could not be measured at all.
    Failed,
}

/// The design the importer hands the user, and why (docs/inventor/MAPPING.md "What the user gets").
/// The plugin decides with [`given`]; `autodesk2sc --as-plugin` reports the same for the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    /// The history: it equals the stored solid and no feature that counts was lost
    /// ([`lost_that_count`]).
    HistoryExact,
    /// As [`Given::HistoryExact`], but the history is nothing but bodies brought in whole.
    HistoryImportOnly,
    /// The history: it equals the stored solid within its tolerance and no feature that
    /// counts was lost.
    HistoryWithinTolerance,
    /// The history, unchecked: there is no reference.
    HistoryNoReference,
    /// The history (sketches, parameters, what was converted): the file holds no solid and
    /// the history builds none, so there is nothing to compare.
    HistoryNoSolid,
    /// The history, although it builds a solid where the file holds none: there is no exact
    /// body to give in its place.
    HistorySolidWhereNone,
    /// The history, unchecked: nothing could be measured, and no feature that counts was lost.
    HistoryNotChecked,
    /// The exact body: the history differs from the stored solid.
    ExactBodyDiffers,
    /// The exact body: the history equals the stored solid (or is within its tolerance), but
    /// a feature was lost that changed the solid, or of which that is not known.
    ExactBodyLost,
    /// The exact body: nothing could be measured, and a feature that counts was lost.
    ExactBodyNotChecked,
    /// The exact body, with the history not checked at all: the part is too large for the
    /// check within the plugin's limits (`budget::Level::ExactBody`).
    ExactBodyUnchecked,
    /// The parameters and sketches only: the part is too large for its stored solid to be
    /// read within the plugin's limits (`budget::Level::SketchesOnly`).
    SketchesOnly,
}

impl Given {
    /// Whether the user gets the exact body in place of the history (before the plugin's
    /// option `content` set to `history`).
    pub fn exact_body(self) -> bool {
        matches!(
            self,
            Given::ExactBodyDiffers
                | Given::ExactBodyLost
                | Given::ExactBodyNotChecked
                | Given::ExactBodyUnchecked
        )
    }

    /// As written in the check's reports: `history`, `import only`, `history unchecked`,
    /// `exact body` or `sketches only`.
    pub fn as_str(self) -> &'static str {
        match self {
            Given::HistoryExact | Given::HistoryWithinTolerance => "history",
            Given::HistoryImportOnly => "import only",
            Given::HistoryNoReference
            | Given::HistoryNoSolid
            | Given::HistorySolidWhereNone
            | Given::HistoryNotChecked => "history unchecked",
            Given::ExactBodyDiffers
            | Given::ExactBodyLost
            | Given::ExactBodyNotChecked
            | Given::ExactBodyUnchecked => "exact body",
            Given::SketchesOnly => "sketches only",
        }
    }

    /// The reason, as written in the check's reports.
    pub fn reason(self) -> &'static str {
        match self {
            Given::HistoryExact | Given::HistoryImportOnly => "exact",
            Given::HistoryWithinTolerance => "within tolerance",
            Given::HistoryNoReference => "no reference",
            Given::HistoryNoSolid => "no solid",
            Given::HistorySolidWhereNone => "a solid where the file has none",
            Given::HistoryNotChecked => "not measured, no feature lost",
            Given::ExactBodyDiffers => "differs",
            Given::ExactBodyLost => "a feature lost",
            Given::ExactBodyNotChecked => "not measured, a feature lost",
            Given::ExactBodyUnchecked => "too large to check",
            Given::SketchesOnly => "too large for the stored solid",
        }
    }
}

/// Which design the user gets: the history only when it was compared with the stored solid,
/// equals it (or is within its tolerance) and no feature was `lost` that counts
/// ([`lost_that_count`]: one that changed a solid of the part, or of which the stored
/// history does not prove that it did not); unchecked when there is nothing to compare with,
/// or when nothing could be measured and no such feature was lost; otherwise the exact body.
/// `import_only`: `Part::import_only`.
pub fn given(checked: Checked, lost: bool, import_only: bool) -> Given {
    match checked {
        Checked::NoReference => Given::HistoryNoReference,
        Checked::NoSolid => Given::HistoryNoSolid,
        Checked::SolidWhereNone => Given::HistorySolidWhereNone,
        Checked::Compared(Verdict::Exact) if !lost && import_only => Given::HistoryImportOnly,
        Checked::Compared(Verdict::Exact) if !lost => Given::HistoryExact,
        Checked::Compared(Verdict::WithinTolerance) if !lost => Given::HistoryWithinTolerance,
        Checked::Compared(Verdict::Differs) => Given::ExactBodyDiffers,
        Checked::Compared(_) => Given::ExactBodyLost,
        Checked::Failed if !lost => Given::HistoryNotChecked,
        Checked::Failed => Given::ExactBodyNotChecked,
    }
}

/// Every feature that is lost: those noted as not carried over, and the subject of every
/// `dropped` loss with a code `feature…` or `mirror-source`. Which of them stand in the way
/// of the history: [`lost_that_count`].
pub fn lost_features<'a>(
    features: &[FeatureNote],
    losses: impl IntoIterator<Item = &'a Loss>,
) -> Vec<String> {
    lost(features, losses, false)
}

/// The lost features that count for [`given`]: those of [`lost_features`] without the
/// features of which the history kept with the stored solid proves that they left every
/// solid of the part as it was (`FeatureNote::solid`, [`SolidEffect::unchanged`]: no step, no
/// part solid changed, or faces divided only). A feature that changed a solid counts, also
/// when a later one undid it; so does one of which the history does not say, and one that
/// SolidCraft refused or that lost a source (it is in the design, not as the file has it).
pub fn lost_that_count<'a>(
    features: &[FeatureNote],
    losses: impl IntoIterator<Item = &'a Loss>,
) -> Vec<String> {
    lost(features, losses, true)
}

fn lost<'a>(
    features: &[FeatureNote],
    losses: impl IntoIterator<Item = &'a Loss>,
    counting: bool,
) -> Vec<String> {
    // every lost feature of that name is proven to have left the solid as it was
    let proven = |name: &str| {
        let mut noted = features
            .iter()
            .filter(|f| f.lost.is_some() && f.name == name)
            .peekable();
        counting
            && noted.peek().is_some()
            && noted.all(|f| f.solid.as_ref().is_some_and(SolidEffect::unchanged))
    };
    let mut names: Vec<String> = Vec::new();
    for f in features.iter().filter(|f| f.lost.is_some()) {
        if !proven(&f.name) && !names.contains(&f.name) {
            names.push(f.name.clone());
        }
    }
    for l in losses {
        let on_feature = l.code.starts_with("feature") || l.code == "mirror-source";
        // the loss that says a proven feature is not carried over
        let own = matches!(l.code, "feature-kind" | "feature-error") && proven(&l.subject);
        if l.severity == "dropped" && on_feature && !own && !names.contains(&l.subject) {
            names.push(l.subject.clone());
        }
    }
    names
}

/// Whether `got` may be the stored solid's bodies in fewer bodies of several pieces: fewer
/// bodies, and the same number of kernel shells (pieces and voids) when both sides give it.
/// SolidCraft does not tell the pieces of a body apart from its voids, so this is no proof on
/// its own: [`differences_within`] takes it only when every other number is equal.
fn in_pieces(want: &Measure, got: &Measure) -> bool {
    got.bodies < want.bodies
        && match (want.shells, got.shells) {
            (Some(w), Some(g)) => w == g,
            _ => true,
        }
}

/// Whether `got` may be the stored solid's bodies with each of their pieces a body of its own:
/// more bodies, no more than the stored solid has pieces ([`Measure::pieces`], from the
/// reader; without it this is never taken), and one kernel shell more for each piece beyond
/// the first of a stored body (pieces and voids) when both sides give the shells. As
/// [`in_pieces`], [`differences_within`] takes it only when every other number is equal.
fn in_stored_pieces(want: &Measure, got: &Measure) -> bool {
    let Some(pieces) = want.pieces else {
        return false;
    };
    got.bodies > want.bodies
        && got.bodies <= pieces
        && match (want.shells, got.shells) {
            (Some(w), Some(g)) => g as usize + want.bodies == w as usize + pieces,
            _ => true,
        }
}

/// What the report says beside a verdict that is not [`Verdict::Differs`] although the body
/// counts differ: "bodies 1, stored solid has 2: one body in several pieces", or for more
/// bodies than stored "bodies 2, stored solid has 1: one stored body in several pieces".
pub fn note(want: &Measure, got: Option<&Measure>, verdict: Verdict) -> Option<String> {
    let got = got?;
    (verdict != Verdict::Differs && got.bodies != want.bodies).then(|| {
        let which = if got.bodies > want.bodies {
            "one stored body"
        } else {
            "one body"
        };
        format!("{}: {which} in several pieces", bodies_line(want, got))
    })
}

/// How the rebuild `got` differs from the stored solid `want`: body count, volume and area
/// (relative [`REL`]), bounding box and centre of mass ([`ABS`] mm). Empty when it is exact.
pub fn differences(want: &Measure, got: Option<&Measure>) -> Vec<String> {
    differences_within(want, got, &Limits::exact(want))
}

/// Like [`differences`] with the given limits. The body count must be equal, except that fewer
/// bodies of the same shells ([`in_pieces`]), or more bodies that the stored solid's pieces
/// account for ([`in_stored_pieces`]), are no difference when nothing else differs.
pub fn differences_within(want: &Measure, got: Option<&Measure>, limits: &Limits) -> Vec<String> {
    let Some(got) = got else {
        return vec!["no body was built".into()];
    };
    let mut d = Vec::new();
    for (name, w, g, limit) in [
        ("volume", want.volume, got.volume, limits.volume),
        ("area", want.area, got.area, limits.area),
    ] {
        if (w - g).abs() > limit {
            let rel = if w != 0.0 {
                format!("{:+.4}%", 100.0 * (g - w) / w)
            } else {
                format!("{g:.4} instead of 0")
            };
            d.push(format!("{name} {rel}"));
        }
    }
    let far = |a: &V3, b: &V3| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
    let off = far(&want.min, &got.min).max(far(&want.max, &got.max));
    if off > limits.bbox {
        d.push(format!("bounding box off by {off:.4} mm"));
    }
    match (&want.com, &got.com) {
        (Some(a), Some(b)) if far(a, b) > limits.com => {
            d.push(format!("centre of mass off by {:.4} mm", far(a, b)))
        }
        _ => {}
    }
    if want.bodies != got.bodies
        && !(d.is_empty() && (in_pieces(want, got) || in_stored_pieces(want, got)))
    {
        d.insert(0, bodies_line(want, got));
    }
    d
}

fn bodies_line(want: &Measure, got: &Measure) -> String {
    format!("bodies {}, stored solid has {}", got.bodies, want.bodies)
}

/// x, y, z (cm) of the vertex record whose fields start at `pos`.
fn vertex_after(data: &[u8], pos: usize) -> Option<V3> {
    let end = (pos + 40).min(data.len());
    // walk the tagged fields in front of the position
    let mut p = Some(pos);
    while let Some(q) = p {
        if q >= end {
            break;
        }
        match data[q] {
            0x13 | 0x14 => break,
            0x0c | 0x04 => p = Some(q + 5),
            _ => p = None,
        }
    }
    // unknown field in front: plain search
    let p = match p {
        Some(q) if q < end => q,
        _ => (pos..end).find(|&q| matches!(data[q], 0x13 | 0x14))?,
    };
    let bytes = data.get(p + 1..p + 25)?;
    let mut xyz = [0.0; 3];
    for (i, c) in bytes.as_chunks::<8>().0.iter().enumerate() {
        xyz[i] = f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
    }
    xyz.iter()
        .all(|v| v.is_finite() && v.abs() < 1e6)
        .then_some(xyz)
}

/// All vertex positions (mm) found in the inflated solid segment.
pub fn vertices(brep: &[u8]) -> Vec<V3> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + MARK.len() <= brep.len() {
        if brep[pos..].starts_with(MARK) {
            pos += MARK.len();
            if let Some(v) = vertex_after(brep, pos) {
                out.push([v[0] * 10.0, v[1] * 10.0, v[2] * 10.0]);
            }
        } else {
            // on to the next byte that can start the mark (the segment is tens of MB)
            let rest = &brep[pos + 1..];
            pos += 1 + rest
                .iter()
                .position(|&b| b == MARK[0])
                .unwrap_or(rest.len());
        }
    }
    out
}

/// `[min, max]` in mm, or `None` when the segment has no vertices.
pub fn bounding_box(brep: &[u8]) -> Option<[V3; 2]> {
    let pts = vertices(brep);
    if pts.is_empty() {
        return None;
    }
    let mut b = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for p in &pts {
        for i in 0..3 {
            b[0][i] = b[0][i].min(p[i]);
            b[1][i] = b[1][i].max(p[i]);
        }
    }
    Some([b[0].map(num_keep_sign), b[1].map(num_keep_sign)])
}

fn num_keep_sign(v: f64) -> f64 {
    num(v)
}

/// The weak fallback when the stored solid cannot be carried over: how a rebuilt bounding box
/// relates to the box of the stored vertices: `match`, `contains` (the rebuild reaches at least
/// as far), `inside` (the rebuild is smaller), `differs` or `unknown`. Shown as
/// `bbox only: <result>` ([`bbox_only`]); never a reason to call a part correct.
pub fn bbox_only(file: Option<&[V3; 2]>, built: Option<&[V3; 2]>) -> String {
    format!("{BBOX_ONLY}: {}", compare(file, built, ABS))
}

/// See [`bbox_only`].
pub fn compare(file: Option<&[V3; 2]>, built: Option<&[V3; 2]>, tol: f64) -> &'static str {
    let (Some([alo, ahi]), Some([blo, bhi])) = (file, built) else {
        return "unknown";
    };
    if (0..3).all(|i| (alo[i] - blo[i]).abs() <= tol && (ahi[i] - bhi[i]).abs() <= tol) {
        "match"
    } else if (0..3).all(|i| blo[i] <= alo[i] + tol && bhi[i] >= ahi[i] - tol) {
        "contains"
    } else if (0..3).all(|i| blo[i] >= alo[i] - tol && bhi[i] <= ahi[i] + tol) {
        "inside"
    } else {
        "differs"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_is_given() {
        use Checked::*;
        let (exact, near, off) = (
            Compared(Verdict::Exact),
            Compared(Verdict::WithinTolerance),
            Compared(Verdict::Differs),
        );
        // the history only when it was compared, is equal and nothing was lost
        assert_eq!(given(exact, false, false), Given::HistoryExact);
        assert_eq!(given(near, false, false), Given::HistoryWithinTolerance);
        assert_eq!(given(exact, false, true), Given::HistoryImportOnly);
        assert_eq!(given(near, false, true), Given::HistoryWithinTolerance);
        // equal with a feature lost: the exact body, and that is the reason
        assert_eq!(given(exact, true, false), Given::ExactBodyLost);
        assert_eq!(given(exact, true, true), Given::ExactBodyLost);
        assert_eq!(given(near, true, false), Given::ExactBodyLost);
        // a difference is the reason whether or not a feature was lost
        assert_eq!(given(off, false, false), Given::ExactBodyDiffers);
        assert_eq!(given(off, true, true), Given::ExactBodyDiffers);
        // nothing to compare with: the history, never the exact body
        assert_eq!(given(NoReference, false, false), Given::HistoryNoReference);
        assert_eq!(given(NoReference, true, false), Given::HistoryNoReference);
        // no solid in the file: the history whatever it builds, never the exact body (there is none)
        for lost in [false, true] {
            assert_eq!(given(NoSolid, lost, false), Given::HistoryNoSolid);
            assert_eq!(
                given(SolidWhereNone, lost, false),
                Given::HistorySolidWhereNone
            );
        }
        assert_eq!(
            (
                Given::HistoryNoSolid.as_str(),
                Given::HistoryNoSolid.reason()
            ),
            ("history unchecked", "no solid")
        );
        assert!(!Given::HistorySolidWhereNone.exact_body());
        // nothing measured: the conservative rule
        assert_eq!(given(Failed, false, false), Given::HistoryNotChecked);
        assert_eq!(given(Failed, true, false), Given::ExactBodyNotChecked);
        for g in [
            Given::ExactBodyDiffers,
            Given::ExactBodyLost,
            Given::ExactBodyNotChecked,
        ] {
            assert!(g.exact_body());
            assert_eq!(g.as_str(), "exact body");
        }
        for g in [
            Given::HistoryExact,
            Given::HistoryImportOnly,
            Given::HistoryWithinTolerance,
            Given::HistoryNoReference,
            Given::HistoryNotChecked,
        ] {
            assert!(!g.exact_body());
        }
        assert_eq!(Given::HistoryExact.as_str(), "history");
        assert_eq!(Given::HistoryImportOnly.as_str(), "import only");
        assert_eq!(Given::HistoryNoReference.as_str(), "history unchecked");
        assert_eq!(Given::ExactBodyLost.reason(), "a feature lost");
    }

    #[test]
    fn lost_features_that_left_the_solid_do_not_count() {
        let note = |name: &str, solid: Option<SolidEffect>| FeatureNote {
            name: name.into(),
            kind: "other",
            lost: Some("its kind is not carried over".into()),
            index: Some(7),
            solid,
        };
        let loss = |severity, subject: &str, code| Loss {
            severity,
            subject: subject.into(),
            message: String::new(),
            code,
        };
        let features = [
            FeatureNote {
                name: "Extrusion1".into(),
                kind: "extrude",
                lost: None,
                index: Some(1),
                solid: None,
            },
            note("Split1", Some(SolidEffect::FacesDivided)),
            note("ExtrusionSrf1", Some(SolidEffect::NoSolidChanged)),
            note("Srf1::Derived", Some(SolidEffect::NoStep)),
            note(
                "Extrusion7",
                Some(SolidEffect::Changed(
                    "a step that is or may be its own changed the shape of a solid of the part"
                        .into(),
                )),
            ),
            note(
                "Sculpt1",
                Some(SolidEffect::NotKnown(
                    "the file keeps no history of its solid".into(),
                )),
            ),
            note("Loft1", None),
        ];
        let own: Vec<Loss> = features[1..]
            .iter()
            .map(|f| loss("dropped", &f.name, "feature-kind"))
            .collect();
        // all are lost; only those that changed the solid, or may have, count
        assert_eq!(
            lost_features(&features, &own),
            [
                "Split1",
                "ExtrusionSrf1",
                "Srf1::Derived",
                "Extrusion7",
                "Sculpt1",
                "Loft1"
            ]
        );
        assert_eq!(
            lost_that_count(&features, &own),
            ["Extrusion7", "Sculpt1", "Loft1"]
        );
        assert!(lost_that_count(&features[..4], &own[..3]).is_empty());
        // the rule itself: a proven feature alone leaves the history, with the others it does not
        let exact = Checked::Compared(Verdict::Exact);
        assert_eq!(
            given(
                exact,
                !lost_that_count(&features[..4], &own[..3]).is_empty(),
                false
            ),
            Given::HistoryExact
        );
        assert_eq!(
            given(
                Checked::Failed,
                !lost_that_count(&features[..4], &own[..3]).is_empty(),
                false
            ),
            Given::HistoryNotChecked
        );
        assert_eq!(
            given(exact, !lost_that_count(&features, &own).is_empty(), false),
            Given::ExactBodyLost
        );
        // a feature of the same name that is not proven counts, and so the name
        let twice = [
            features[1].clone(),
            note("Split1", Some(SolidEffect::Changed(String::new()))),
        ];
        assert_eq!(lost_that_count(&twice, &own[..1]), ["Split1"]);
        // what SolidCraft refused or what lost a source counts whatever the name's note says
        let more = [
            loss("dropped", "Split1", "feature-refused"),
            loss("dropped", "Mirror1", "mirror-source"),
        ];
        assert_eq!(
            lost_that_count(&features[..2], own[..1].iter().chain(&more)),
            ["Split1", "Mirror1"]
        );
        assert_eq!(SolidEffect::FacesDivided.as_str(), "unchanged");
        assert_eq!(SolidEffect::Changed(String::new()).as_str(), "changed");
        assert_eq!(SolidEffect::NotKnown(String::new()).finding(), "not known");
    }

    #[test]
    fn features_that_count_as_lost() {
        let note = |name: &str, lost: Option<&str>| FeatureNote {
            name: name.into(),
            kind: "extrude",
            lost: lost.map(str::to_string),
            index: None,
            solid: None,
        };
        let loss = |severity, subject: &str, code| Loss {
            severity,
            subject: subject.into(),
            message: String::new(),
            code,
        };
        let features = [
            note("Extrusion1", None),
            note("Loft1", Some("not converted")),
        ];
        let losses = [
            loss("dropped", "Loft1", "feature-unsupported"), // named once
            loss("dropped", "Fillet2", "feature-refused"),
            loss("dropped", "Mirror1", "mirror-source"),
            loss("degraded", "Extrusion1", "feature-extent"), // degraded: not lost
            loss("dropped", "Sketch3", "constraint-refused"), // not a feature
        ];
        assert_eq!(
            lost_features(&features, &losses),
            ["Loft1", "Fillet2", "Mirror1"]
        );
        // without a note on what the feature did to the solid every one of them counts
        assert_eq!(
            lost_that_count(&features, &losses),
            ["Loft1", "Fillet2", "Mirror1"]
        );
        assert!(lost_features(&features[..1], &losses[3..]).is_empty());
    }

    fn vertex(fields: &[u8], xyz: [f64; 3]) -> Vec<u8> {
        let mut v = MARK.to_vec();
        v.extend_from_slice(fields);
        v.push(0x13);
        for c in xyz {
            v.extend_from_slice(&c.to_le_bytes());
        }
        v
    }

    #[test]
    fn box_of_vertices() {
        let mut data = b"junk".to_vec();
        data.extend(vertex(&[], [0.0, 1.0, -2.0]));
        data.extend(vertex(
            &[0x0c, 1, 0, 0, 0, 0x04, 2, 0, 0, 0],
            [3.0, 0.5, 0.0],
        ));
        data.extend(vertex(&[0x55, 0x66], [-1.0, 0.0, 0.25]));
        assert_eq!(vertices(&data).len(), 3);
        assert_eq!(
            bounding_box(&data),
            Some([[-10.0, 0.0, -20.0], [30.0, 10.0, 2.5]])
        );
        assert_eq!(bounding_box(b"nothing here"), None);
    }

    #[test]
    fn comparing() {
        let a = [[0.0, 0.0, 0.0], [10.0, 10.0, 10.0]];
        assert_eq!(
            compare(
                Some(&a),
                Some(&[[0.0, 0.0, 0.0002], [10.0, 10.0, 10.0]]),
                1e-3
            ),
            "match"
        );
        assert_eq!(
            compare(
                Some(&a),
                Some(&[[-1.0, 0.0, 0.0], [10.0, 10.0, 10.0]]),
                1e-3
            ),
            "contains"
        );
        assert_eq!(
            compare(Some(&a), Some(&[[1.0, 0.0, 0.0], [10.0, 10.0, 10.0]]), 1e-3),
            "inside"
        );
        assert_eq!(
            compare(Some(&a), Some(&[[1.0, 0.0, 0.0], [11.0, 10.0, 10.0]]), 1e-3),
            "differs"
        );
        assert_eq!(compare(Some(&a), None, 1e-3), "unknown");
        assert_eq!(bbox_only(Some(&a), Some(&a)), "bbox only: match");
    }

    fn reply(volume: f64, com_x: f64) -> Value {
        json!({ "bodies": [
            { "volume_mm3": volume, "area_mm2": 600.0, "faces": 6, "center_of_mass": [com_x, 5.0, 5.0],
              "bbox": { "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 10.0] } },
            { "volume_mm3": volume, "area_mm2": 600.0, "faces": 6, "center_of_mass": [com_x + 20.0, 5.0, 5.0],
              "bbox": { "min": [20.0, 0.0, 0.0], "max": [30.0, 10.0, 10.0] } }
        ] })
    }

    fn cube(volume: f64, area: f64, shift: f64, com_x: f64) -> Measure {
        Measure::from_reply(&json!({ "bodies": [
            { "volume_mm3": volume, "area_mm2": area, "faces": 6, "center_of_mass": [com_x, 5.0, 5.0],
              "bbox": { "min": [shift, 0.0, 0.0], "max": [10.0, 10.0, 10.0] } }
        ] }))
        .unwrap()
    }

    /// t mm everywhere: the bound t·A of the whole body applies
    fn everywhere(t: f64) -> Tolerance {
        Tolerance {
            mm: t,
            approximated_mm3: f64::INFINITY,
            ..Tolerance::default()
        }
    }

    #[test]
    fn area_of_a_net() {
        // a flat net 10 × 20 of degree 1 in u and 2 in v (the middle row on the line)
        let net = SplineSurface {
            degree: [1, 2],
            knots: [vec![0.0, 1.0], vec![0.0, 0.5, 1.0]],
            multiplicities: [vec![2, 2], vec![3, 1, 3]],
            count: [2, 4],
            points: vec![
                [0.0, 0.0, 0.0],
                [0.0, 5.0, 0.0],
                [0.0, 15.0, 0.0],
                [0.0, 20.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 5.0, 0.0],
                [10.0, 15.0, 0.0],
                [10.0, 20.0, 0.0],
            ],
            weights: None,
            closed: [false, false],
            forward: true,
            tolerance: 0.01,
            search: [0; 2],
        };
        assert!((net_area(&net) - 200.0).abs() < 1e-9, "{}", net_area(&net));
    }

    #[test]
    fn widened_limits() {
        let want = cube(1000.0, 600.0, 0.0, 5.0);
        assert_eq!(
            Limits::widened(&want, &Tolerance::default()),
            Limits::exact(&want)
        );
        let l = Limits::widened(&want, &everywhere(0.01));
        // t·A = 6 mm³; t·A/V = 0.006 of the area; t·A·D/V with D = 10·√3; box ± t
        assert!((l.volume - 6.0).abs() < 1e-12);
        assert!((l.area - 3.6).abs() < 1e-12);
        assert!((l.com - 0.006 * 300f64.sqrt()).abs() < 1e-12);
        assert!((l.bbox - 0.01).abs() < 1e-12);
        // a tiny tolerance never makes the limits tighter than exact
        let tiny = Limits::widened(&want, &everywhere(1e-9));
        assert_eq!((tiny.volume, tiny.bbox, tiny.com), (0.01, ABS, ABS));
        // one approximated net of 50 mm² at 0.01 mm: 0.5 mm³ instead of t·A = 6
        let one = Tolerance {
            mm: 0.01,
            approximated_mm3: 0.5,
            ..Tolerance::default()
        };
        let l = Limits::widened(&want, &one);
        assert!((l.volume - 0.5).abs() < 1e-12);
        assert!((l.area - 0.3).abs() < 1e-12);
        // gaps count over the whole area, but never above t·A
        let gaps = Tolerance {
            mm: 0.01,
            approximated_mm3: 0.5,
            gap_mm: 0.002,
            ..Tolerance::default()
        };
        assert!((Limits::widened(&want, &gaps).volume - 1.7).abs() < 1e-12);
        let wide_gaps = Tolerance {
            gap_mm: 0.01,
            ..gaps
        };
        assert!((Limits::widened(&want, &wide_gaps).volume - 6.0).abs() < 1e-12);
    }

    #[test]
    fn verdicts() {
        let want = cube(1000.0, 600.0, 0.0, 5.0);
        // exact stays exact with or without a tolerance
        let close = cube(1000.001, 600.0, 0.0, 5.0002);
        assert_eq!(
            verdict(&want, Some(&close), &Tolerance::default()),
            (Verdict::Exact, vec![])
        );
        assert_eq!(
            verdict(&want, Some(&close), &everywhere(0.1)),
            (Verdict::Exact, vec![])
        );
        // off by more than 1e-5 but within the tolerance: named, never exact
        let near = cube(1004.0, 602.0, 0.005, 5.05);
        let (v, d) = verdict(&want, Some(&near), &everywhere(0.01));
        assert_eq!(v, Verdict::WithinTolerance);
        assert_eq!(
            d,
            [
                "volume +0.4000%",
                "area +0.3333%",
                "bounding box off by 0.0050 mm",
                "centre of mass off by 0.0500 mm"
            ]
        );
        // t = 0 behaves as before
        assert_eq!(
            verdict(&want, Some(&near), &Tolerance::default()),
            (Verdict::Differs, d)
        );
        // beyond the widened limits: only what is still off is named
        let far = cube(1010.0, 601.0, 0.0, 5.0);
        assert_eq!(
            verdict(&want, Some(&far), &everywhere(0.01)),
            (Verdict::Differs, vec!["volume +1.0000%".to_string()])
        );
        // the body count is never widened
        let two = Measure::from_reply(&reply(500.0, 5.0)).unwrap();
        assert_eq!(
            verdict(&want, Some(&two), &everywhere(0.5)).0,
            Verdict::Differs
        );
        assert_eq!(
            verdict(&want, None, &everywhere(0.5)),
            (Verdict::Differs, vec!["no body was built".to_string()])
        );
        assert_eq!(Verdict::WithinTolerance.as_str(), "within tolerance");
    }

    /// The stored solid's measure with the warning SolidCraft gives on its import feature.
    fn with_warning(volume: f64, area: f64, warning: &str) -> Measure {
        Measure::from_reply(&json!({ "bodies": [
            { "volume_mm3": volume, "area_mm2": area, "faces": 6, "center_of_mass": [5.0, 5.0, 5.0],
              "bbox": { "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 10.0] } }
        ], "timeline": [{ "id": 3, "name": "part", "warning": warning }] }))
        .unwrap()
    }

    #[test]
    fn the_gap_solidcraft_reports_widens_the_limits() {
        let said = "solid #139: 1 seam edges added to faces that wind around their surface; solid #139: 4 edges lie off their faces' surfaces by more than 0.00001 mm: their tolerances are the gaps they have (up to 1.417e-3 mm)";
        let want = with_warning(1000.0, 600.0, said);
        assert_eq!(reported_gap(&want), 1.417e-3);
        // the largest of several solids, and a list cut short
        let two = with_warning(1000.0, 600.0, "solid #2: 3 edges lie off their faces' surfaces by more than 0.00001 mm: their tolerances are the gaps they have (up to 2e-4 mm); solid #9: 8 edges lie off their faces' surfaces by more than 0.00001 mm: their tolerances are the gaps they have (up to 5.829e-3 mm) (+1 more)");
        assert_eq!(reported_gap(&two), 5.829e-3);
        assert_eq!(reported_gap(&cube(1000.0, 600.0, 0.0, 5.0)), 0.0);
        assert_eq!(
            reported_gap(&with_warning(1000.0, 600.0, "2 faces turned over")),
            0.0
        );
        // the area only, by g·A/V of it = 0.51 mm²; the rest stays exact
        let l = Limits::exact(&want).with_edge_gap(&want, 1.417e-3);
        assert!((l.area - 1.417e-3 * 0.36 * 1000.0).abs() < 1e-9, "{l:?}");
        assert_eq!(
            (l.volume, l.bbox, l.com),
            (Limits::exact(&want).volume, ABS, ABS)
        );
        assert_eq!(
            Limits::exact(&want).with_edge_gap(&want, 0.0),
            Limits::exact(&want)
        );
        assert_eq!(tolerance_mm(&want, &Tolerance::default()), 1.417e-3);
        assert_eq!(tolerance_mm(&want, &everywhere(0.01)), 0.01);
        // area 3.3e-5 off: within tolerance, never exact, and said to come from the gap
        let area_off = cube(1000.0, 600.02, 0.0, 5.0);
        let (v, d) = verdict(&want, Some(&area_off), &Tolerance::default());
        assert_eq!(
            (v, d),
            (Verdict::WithinTolerance, vec!["area +0.0033%".to_string()])
        );
        let note = gap_note(&want, Some(&area_off), &Tolerance::default()).unwrap();
        assert_eq!(note, "the area is compared within the gap of up to 0.001417 mm between the stored body's edges and their faces (its intersection curves are approximations)");
        // a volume off is not widened by the gap: it differs
        let volume_off = cube(1000.5, 600.02, 0.0, 5.0);
        assert_eq!(
            verdict(&want, Some(&volume_off), &Tolerance::default()).0,
            Verdict::Differs
        );
        // nor is the gap added to the reader's tolerance: a volume within that and an area
        // within the gap alone is no match
        let both = cube(1000.5, 600.5, 0.0, 5.0);
        let reader = Tolerance {
            mm: 0.01,
            approximated_mm3: 0.6,
            ..Tolerance::default()
        };
        assert_eq!(
            verdict(&want, Some(&cube(1000.5, 600.0, 0.0, 5.0)), &reader).0,
            Verdict::WithinTolerance
        );
        assert_eq!(
            verdict(&want, Some(&both), &reader),
            (Verdict::Differs, vec!["area +0.0833%".to_string()])
        );
        // without the warning it differs, and there is nothing to say
        let plain = cube(1000.0, 600.0, 0.0, 5.0);
        assert_eq!(
            verdict(&plain, Some(&area_off), &Tolerance::default()).0,
            Verdict::Differs
        );
        assert_eq!(
            gap_note(&plain, Some(&area_off), &Tolerance::default()),
            None
        );
        // exact stays exact, and beyond the gap's limit it differs
        assert_eq!(
            verdict(&want, Some(&plain), &Tolerance::default()).0,
            Verdict::Exact
        );
        assert_eq!(gap_note(&want, Some(&plain), &Tolerance::default()), None);
        let far = cube(1000.0, 601.0, 0.0, 5.0);
        assert_eq!(
            verdict(&want, Some(&far), &Tolerance::default()),
            (Verdict::Differs, vec!["area +0.1667%".to_string()])
        );
        // the gap needed when the reader's own tolerance is not enough
        let small = Tolerance {
            mm: 1e-5,
            gap_mm: 1e-5,
            ..Tolerance::default()
        };
        assert!(gap_note(&want, Some(&area_off), &small).is_some());
    }

    /// A STEP written with the edges' distance as its uncertainty is read without the warning
    /// (SolidCraft names only the edges further off): the comparison takes the gap written.
    #[test]
    fn the_uncertainty_written_widens_the_limits_as_the_reported_gap_does() {
        let plain = cube(1000.0, 600.0, 0.0, 5.0);
        let area_off = cube(1000.0, 600.02, 0.0, 5.0);
        let written = Tolerance {
            edge_off_mm: 1.5e-3,
            ..Tolerance::default()
        };
        assert_eq!(edge_gap(&plain, &written), 1.5e-3);
        assert_eq!(tolerance_mm(&plain, &written), 1.5e-3);
        assert_eq!(
            verdict(&plain, Some(&area_off), &written),
            (Verdict::WithinTolerance, vec!["area +0.0033%".to_string()])
        );
        assert!(gap_note(&plain, Some(&area_off), &written)
            .unwrap()
            .contains("up to 0.0015 mm"));
        // the area only: a volume off still differs, and exact stays exact
        assert_eq!(
            verdict(&plain, Some(&cube(1000.5, 600.02, 0.0, 5.0)), &written).0,
            Verdict::Differs
        );
        assert_eq!(verdict(&plain, Some(&plain), &written).0, Verdict::Exact);
        // the larger of the two when SolidCraft still names edges further off
        let said = "solid #1: 2 edges lie off their faces' surfaces by more than 0.0015 mm: their tolerances are the gaps they have (up to 2.1e-3 mm)";
        assert_eq!(
            edge_gap(&with_warning(1000.0, 600.0, said), &written),
            2.1e-3
        );
        assert_eq!(
            edge_gap(
                &with_warning(1000.0, 600.0, said),
                &Tolerance {
                    edge_off_mm: 4e-3,
                    ..written
                }
            ),
            4e-3
        );
    }

    /// The two cubes of [`reply`] as SolidCraft gives them after a join that touches nothing:
    /// one body of two shells.
    fn in_one_body(volume: f64, area: f64) -> Measure {
        Measure::from_reply(&json!({ "bodies": [
            { "volume_mm3": 2.0 * volume, "area_mm2": area, "faces": 12, "center_of_mass": [15.0, 5.0, 5.0],
              "kernel": { "faces": 12, "shells": 2 },
              "bbox": { "min": [0.0, 0.0, 0.0], "max": [30.0, 10.0, 10.0] } }
        ] }))
        .unwrap()
    }

    #[test]
    fn bodies_in_pieces() {
        let mut want = Measure::from_reply(&reply(1000.0, 5.0)).unwrap();
        want.shells = Some(2);
        // fewer bodies, all else equal: exact, with the note
        let one = in_one_body(1000.0, 1200.0);
        assert_eq!(one.shells, Some(2));
        let (v, d) = verdict(&want, Some(&one), &Tolerance::default());
        assert_eq!((v, d), (Verdict::Exact, vec![]));
        assert_eq!(
            note(&want, Some(&one), v).as_deref(),
            Some("bodies 1, stored solid has 2: one body in several pieces")
        );
        // within tolerance: the body count is not among what needed the wider limits
        let near = in_one_body(1002.0, 1200.0);
        let (v, d) = verdict(&want, Some(&near), &everywhere(0.01));
        assert_eq!(
            (v, d),
            (
                Verdict::WithinTolerance,
                vec!["volume +0.2000%".to_string()]
            )
        );
        assert!(note(&want, Some(&near), v).is_some());
        // fewer bodies but the area differs: the body count is named too
        let off = in_one_body(1000.0, 1300.0);
        let (v, d) = verdict(&want, Some(&off), &Tolerance::default());
        assert_eq!(v, Verdict::Differs);
        assert_eq!(d, ["bodies 1, stored solid has 2", "area +8.3333%"]);
        assert_eq!(note(&want, Some(&off), v), None);
        // one shell only: not the stored bodies in pieces (a void would be one shell more)
        let mut single = one.clone();
        single.shells = Some(1);
        assert_eq!(
            verdict(&want, Some(&single), &Tolerance::default()).1,
            ["bodies 1, stored solid has 2"]
        );
        // more bodies than stored, and the stored solid's pieces are not known: a difference
        let (v, d) = verdict(&one, Some(&want), &Tolerance::default());
        assert_eq!(
            (v, d),
            (
                Verdict::Differs,
                vec!["bodies 2, stored solid has 1".to_string()]
            )
        );
        assert_eq!(note(&one, Some(&want), v), None);
        // equal counts: no note
        assert_eq!(note(&want, Some(&want), Verdict::Exact), None);
    }

    #[test]
    fn a_file_with_no_solid_body() {
        assert!(no_solid(&[crate::brep::NO_SOLID.to_string()]));
        // another reason, or another beside it: no reference
        assert!(!no_solid(&["solid body is not in the stream".to_string()]));
        assert!(!no_solid(&[
            crate::brep::NO_SOLID.to_string(),
            "malformed body".to_string()
        ]));
        assert!(!no_solid(&[]));
        // nothing built, or only bodies that are not closed: no solid
        assert!(!builds_solid(None));
        let sheet = Measure::from_reply(&json!({ "bodies": [{ "volume_mm3": 0.0, "area_mm2": 50.0, "faces": 1, "closed": false }] })).unwrap();
        assert_eq!((sheet.bodies, sheet.closed), (1, 0));
        assert!(!builds_solid(Some(&sheet)));
        // a solid: it differs, and the report says what was built
        let one = cube(1000.0, 600.0, 0.0, 5.0);
        assert!(builds_solid(Some(&one)));
        assert_eq!(
            solid_where_none(&one),
            "the history builds 1 solid body (1000.0000 mm³) where the file holds no solid body"
        );
    }

    #[test]
    fn a_stored_body_in_several_pieces() {
        // the stored solid: one body of one shell whose two pieces touch only along an edge;
        // the rebuild: a body of one shell for each piece
        let mut stored = in_one_body(1000.0, 1200.0);
        stored.shells = Some(1);
        let built = Measure::from_reply(&reply(1000.0, 5.0)).unwrap();
        let built = Measure {
            shells: Some(2),
            ..built
        };
        assert_eq!(stored.pieces, None);
        // without the reader's count of pieces it stays a difference
        assert_eq!(
            verdict(&stored, Some(&built), &Tolerance::default()).0,
            Verdict::Differs
        );
        let two = stored.clone().with_pieces(2);
        let (v, d) = verdict(&two, Some(&built), &Tolerance::default());
        assert_eq!((v, d), (Verdict::Exact, vec![]));
        assert_eq!(
            note(&two, Some(&built), v).as_deref(),
            Some("bodies 2, stored solid has 1: one stored body in several pieces")
        );
        // within tolerance: the body count is not among what needed the wider limits
        let near = Measure {
            volume: 2004.0,
            ..built.clone()
        };
        let (v, d) = verdict(&two, Some(&near), &everywhere(0.01));
        assert_eq!(
            (v, d),
            (
                Verdict::WithinTolerance,
                vec!["volume +0.2000%".to_string()]
            )
        );
        // one piece only: not proven
        assert_eq!(
            verdict(
                &stored.clone().with_pieces(1),
                Some(&built),
                &Tolerance::default()
            )
            .0,
            Verdict::Differs
        );
        // more bodies than pieces
        let three = Measure {
            bodies: 3,
            shells: Some(3),
            ..built.clone()
        };
        assert_eq!(
            verdict(&two, Some(&three), &Tolerance::default()).1,
            ["bodies 3, stored solid has 1"]
        );
        // the shells do not add up (a void more, or fewer)
        let odd = Measure {
            shells: Some(3),
            ..built.clone()
        };
        assert_eq!(
            verdict(&two, Some(&odd), &Tolerance::default()).0,
            Verdict::Differs
        );
        // anything else off: the body count is named too
        let off = Measure {
            area: 1300.0,
            ..built.clone()
        };
        let (v, d) = verdict(&two, Some(&off), &Tolerance::default());
        assert_eq!(
            (v, d),
            (
                Verdict::Differs,
                vec![
                    "bodies 2, stored solid has 1".to_string(),
                    "area +8.3333%".to_string()
                ]
            )
        );
        assert_eq!(note(&two, Some(&off), v), None);
    }

    #[test]
    fn measuring_and_differences() {
        let want = Measure::from_reply(&reply(1000.0, 5.0)).unwrap();
        assert_eq!(want.bodies, 2);
        assert_eq!(want.volume, 2000.0);
        assert_eq!(want.faces, 12);
        assert_eq!(want.bbox(), [[0.0, 0.0, 0.0], [30.0, 10.0, 10.0]]);
        assert_eq!(want.com, Some([15.0, 5.0, 5.0]));
        assert!(differences(&want, Some(&want)).is_empty());
        let close = Measure::from_reply(&reply(1000.001, 5.0002)).unwrap();
        assert!(differences(&want, Some(&close)).is_empty());
        let off = Measure::from_reply(&reply(1010.0, 5.5)).unwrap();
        assert_eq!(
            differences(&want, Some(&off)),
            ["volume +1.0000%", "centre of mass off by 0.5000 mm"]
        );
        assert_eq!(differences(&want, None), ["no body was built"]);
        assert_eq!(Measure::from_reply(&json!({ "bodies": [] })), None);
        assert!(unusable(&want, 2, 12).is_empty());
        assert_eq!(want.kernel_faces, None);
        // a hole stored as two half cylinders: 8 faces written, SolidCraft counts 7 and its
        // kernel 8; one face less in the kernel is a face left out
        let halves = |kernel: u64| {
            Measure::from_reply(&json!({ "bodies": [{ "volume_mm3": 900.0, "faces": 7,
                "closed": true, "kernel": { "faces": kernel } }] }))
            .unwrap()
        };
        assert_eq!(halves(8).kernel_faces, Some(8));
        assert!(unusable(&halves(8), 1, 8).is_empty());
        assert_eq!(
            unusable(&halves(7), 1, 8),
            ["SolidCraft leaves faces of the stored solid out"]
        );
        // the import's remark stands on the feature, not on the body
        let turned = Measure::from_reply(&json!({ "bodies": [{ "volume_mm3": 31.6, "faces": 6,
            "closed": true, "kernel": { "faces": 6 } }], "timeline": [{ "type": "BaseFeature",
            "warning": "solid #143: 1 faces turned over: their loops disagree with their same_sense" }] }))
        .unwrap();
        assert_eq!(
            unusable(&turned, 1, 6),
            ["SolidCraft turns faces of the stored solid over"]
        );
        let open = Measure::from_reply(
            &json!({ "bodies": [{ "volume_mm3": 0.0, "faces": 27, "closed": false,
            "notes": ["2 faces turned over"] }], "total": { "open_bodies_skipped": 1 } }),
        )
        .unwrap();
        assert_eq!(open.open, 2);
        assert_eq!(
            unusable(&open, 1, 29),
            [
                "SolidCraft reads the stored solid as an open body",
                "SolidCraft leaves faces of the stored solid out",
                "SolidCraft turns faces of the stored solid over"
            ]
        );
    }
}
