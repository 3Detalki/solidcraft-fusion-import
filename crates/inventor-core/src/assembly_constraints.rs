//! The constraints of an assembly written into its design (docs/inventor/MAPPING.md "Assemblies:
//! constraints"): mate and flush of two planar faces, mate of two axes (a concentric
//! constraint), insert of two circles, the angle between two faces or edges, the tangent of a
//! planar and a cylindrical face; and its joints (rigid, rotational, slider, cylindrical, planar,
//! ball) from their two frames. Only constraints that hold on the placed copies of
//! their sides and are not suppressed are asked for; SolidCraft makes each one on the design
//! as written, where the rigid group holds every occurrence (so nothing moves), and the
//! joints it makes without a conflict are copied into the document as it saved them. Every
//! constraint that is not carried over is a loss item, gathered by reason.
//!
//! Nothing here runs SolidCraft: [`prepare`] gives the commands, `assembly_check` asks them
//! with the check's opening, [`adopt`] takes the answer.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Map, Value};

use crate::assembly_design::{rigid, Plan, Target, Written};
use crate::brep;
use crate::constraints::{self, Constraint, Entity, Geometry, Kind, Of, Pick, OPPOSED};
use crate::finder::{self, Folder};
use crate::geom::{dot, sub, V3};
use crate::model::Loss;
use crate::occurrences::Placement;

/// What the opened assembly's file holds of constraints, and the points found for some of
/// their sides in the parts' stored solids.
#[derive(Debug, Clone)]
pub struct PlanConstraints {
    /// The constraints, or why they cannot be read.
    pub read: Result<Vec<Constraint>, String>,
    /// Constraint nodes that do not read.
    pub unread: usize,
    /// (constraint, side) → how SolidCraft finds the side's entity, a point in the part's
    /// coordinates, found in its stored solid ([`constraints::pick_in_solid`]), or why not.
    pub picks: HashMap<(usize, usize), Result<Pick, String>>,
}

/// The constraints of the assembly file `data` (its design segment, `AmDcSegment`).
pub fn read(data: &[u8]) -> PlanConstraints {
    let got = (|| -> Result<constraints::Read, String> {
        let year = crate::assembly::read(data).map_err(|e| e.to_string())?.year;
        let file = crate::container::PartFile::open_segments(data, None, &["AmDcSegment"])
            .map_err(|e| e.to_string())?;
        let dc = file
            .segment("AmDcSegment")
            .map_err(|e| format!("AmDcSegment does not read ({e})"))?
            .ok_or("no design segment (AmDcSegment)")?;
        Ok(constraints::read(&dc, year))
    })();
    match got {
        Ok(r) => PlanConstraints {
            unread: r.unread.len(),
            read: Ok(r.constraints),
            picks: HashMap::new(),
        },
        Err(why) => PlanConstraints {
            read: Err(why),
            unread: 0,
            picks: HashMap::new(),
        },
    }
}

/// At most this many constraints are made in one assembly: SolidCraft's time to make them
/// grows with the square of their number (1000 in 53 s, WORKING-NOTES).
pub const MOST_MADE: usize = 400;
/// After this many commands SolidCraft refuses, the rest is not asked (each refusal costs an
/// opening of the whole design).
pub const MOST_REFUSED: usize = 4;
/// Nor once the openings spent on refusals and the next one are estimated to take more than
/// this, ms (an assembly that takes SolidCraft 13 s to open timed out with 4 refusals).
pub const MOST_REFUSED_MS: f64 = 30_000.0;

pub const NOT_IMPORTED: &str = "assembly-constraint-not-imported";
pub const NOT_SATISFIED: &str = "assembly-constraint-not-satisfied";
pub const SUPPRESSED: &str = "assembly-constraint-suppressed";
pub const REFUSED: &str = "assembly-constraint-refused";
/// An angle written without the sense the file measures it in (SolidCraft's angle has none).
pub const ANGLE_SENSE: &str = "assembly-constraint-angle-sense";
/// A joint written without limits the file holds for it.
pub const JOINT_LIMITS: &str = "assembly-joint-limits";
/// A joint whose stored angle or slide is not where the file places its parts: written where
/// they stand.
pub const JOINT_VALUE: &str = "assembly-joint-value";

/// Why one constraint is not carried over.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub code: &'static str,
    /// The reason, the same words for every constraint left out for it.
    pub reason: String,
    /// What is told of this one alone (SolidCraft's measure of a conflict).
    pub detail: Option<String>,
}

fn left(code: &'static str, reason: impl Into<String>) -> Left {
    Left {
        code,
        reason: reason.into(),
        detail: None,
    }
}

/// One command for SolidCraft: `assembly.constraint.create` for `constraint`.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub constraint: usize,
    /// Which component of the constraint's assembly file it is asked in: 0 its first (the
    /// opened assembly's, a sub-assembly's shared one), above that the copies a placement
    /// with a changed occurrence inside has.
    pub copy: usize,
    pub command: Value,
}

/// What is asked of SolidCraft and what is left out before asking.
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub asks: Vec<Ask>,
    /// The SolidCraft rule each asked constraint becomes.
    pub rules: BTreeMap<usize, &'static str>,
    pub left: Vec<(usize, Left)>,
    /// What an asked joint is written without (its limits, its stored value): said when it
    /// is written.
    pub notes: Vec<(usize, Left)>,
    /// What is not asked in a copy of a sub-assembly's component (constraint, copy, why).
    pub copies_left: Vec<(usize, usize, Left)>,
}

impl Prepared {
    pub fn commands(&self) -> Vec<Value> {
        self.asks.iter().map(|a| a.command.clone()).collect()
    }
}

/// Where a side's path leads in the plan and the design.
struct Leaf {
    part: usize,
    /// The part's coordinates in the design's.
    placement: Placement,
    /// The design's occurrence ids from its root down to the part's occurrence.
    path: Vec<u64>,
}

/// A component of an assembly file in the design, reached by its first placement: the path
/// from the design's root on which every occurrence is the first of its component (the only
/// path SolidCraft makes a joint inside the component through; WORKING-NOTES "joints and
/// constraints inside a placed sub-assembly").
#[derive(Debug, Clone)]
pub struct Root {
    /// The entry of [`Plan::assemblies`].
    pub asm: usize,
    /// The entry of [`Written::variant_ids`].
    variant: usize,
    /// The design's occurrence ids from its root down to the occurrence that places it.
    path: Vec<u64>,
    /// The assembly file's coordinates in the design's by that placement.
    placement: Placement,
}

impl Root {
    /// The assembly file `asm` in its own coordinates, without a design.
    fn file(asm: usize) -> Root {
        Root {
            asm,
            variant: usize::MAX,
            path: Vec::new(),
            placement: Placement::IDENTITY,
        }
    }
}

/// Per component of an assembly file in the design ([`Written::variant_ids`]) its first
/// placement, none for one that is not placed. The top's is the first.
pub fn roots(plan: &Plan, written: &Written) -> Vec<Option<Root>> {
    let n = written.variant_ids.len();
    // the first occurrence (the lowest id: ids are given in the document's order) that
    // places each component
    let mut first: Vec<Option<u64>> = vec![None; n];
    for (id, v) in &written.variant_at {
        if let Some(slot) = first.get_mut(*v) {
            if slot.is_none_or(|f| *id < f) {
                *slot = Some(*id);
            }
        }
    }
    // where each occurrence stands: (the component it is in, its place in the file's list)
    let mut home: HashMap<u64, (usize, usize)> = HashMap::new();
    for (v, (_, ids)) in written.variant_ids.iter().enumerate() {
        for (k, id) in ids.iter().enumerate() {
            if let Some(id) = id {
                home.insert(*id, (v, k));
            }
        }
    }
    let mut out: Vec<Option<Root>> = vec![None; n];
    if let (Some(top), Some((asm, _))) = (written.top_occurrence, written.variant_ids.first()) {
        out[0] = Some(Root {
            asm: *asm,
            variant: 0,
            path: vec![top],
            placement: Placement::IDENTITY,
        });
    }
    for v in 1..n {
        // up from the component to the top, then down again
        let mut chain = Vec::new();
        let mut at = v;
        let reached = loop {
            if at == 0 {
                break out[0].is_some();
            }
            let Some((id, (u, k))) = first[at].and_then(|id| Some((id, *home.get(&id)?))) else {
                break false;
            };
            chain.push((id, u, k));
            if chain.len() > n {
                break false;
            }
            at = u;
        };
        if !reached {
            continue;
        }
        let mut root = out[0].clone().expect("reached the top");
        let mut whole = true;
        for (id, u, k) in chain.into_iter().rev() {
            let o = written
                .variant_ids
                .get(u)
                .and_then(|(a, _)| plan.assemblies.get(*a))
                .and_then(|a| a.occurrences.as_ref().ok())
                .and_then(|l| l.get(k));
            let Some(Ok(p)) = o.map(|o| o.placement.as_ref()) else {
                whole = false;
                break;
            };
            root.path.push(id);
            root.placement = root.placement.then(&rigid(p));
        }
        if whole {
            out[v] = Some(Root {
                asm: written.variant_ids[v].0,
                variant: v,
                ..root
            });
        }
    }
    out
}

/// Follows a side's occurrence ids from the assembly file of `from` down to a part; with
/// `written`, also the design's ids (an occurrence not placed there is a reason).
fn follow(
    plan: &Plan,
    written: Option<&Written>,
    from: &Root,
    path: &[u32],
) -> Result<Leaf, String> {
    let mut leaf = Leaf {
        part: usize::MAX,
        placement: from.placement,
        path: from.path.clone(),
    };
    if path.is_empty() {
        return Err("geometry of the assembly itself".into());
    }
    let mut at = from.asm;
    // the component of the assembly file the path is in (a placement with changed occurrences
    // inside has a copy of its own: `Written::variant_ids`)
    let mut variant = from.variant;
    for (level, id) in path.iter().enumerate() {
        let list = plan
            .assemblies
            .get(at)
            .and_then(|a| a.occurrences.as_ref().ok())
            .ok_or("a sub-assembly on the way is not read")?;
        let k = list
            .iter()
            .position(|o| o.id == *id)
            .ok_or("an occurrence on the way is not in the file's list")?;
        let o = &list[k];
        if let Some(w) = written {
            let ids = match w.variant_ids.get(variant) {
                Some(v) => &v.1,
                None => w
                    .occurrence_ids
                    .get(at)
                    .ok_or("an occurrence on the way is not placed in the design")?,
            };
            let id = ids
                .get(k)
                .copied()
                .flatten()
                .ok_or("an occurrence on the way is not placed in the design")?;
            leaf.path.push(id);
            if let Target::Assembly(_) = o.target {
                variant = w.variant_at.get(&id).copied().unwrap_or(usize::MAX);
            }
        }
        let p = o
            .placement
            .as_ref()
            .map_err(|_| "an occurrence on the way has no placement")?;
        leaf.placement = leaf.placement.then(&rigid(p));
        let last = level + 1 == path.len();
        match o.target {
            Target::Part(i) if last => leaf.part = i,
            Target::Assembly(s) if !last => at = s,
            Target::Part(_) => return Err("the path goes on below a part".into()),
            Target::Assembly(_) => return Err("geometry of a sub-assembly".into()),
            Target::Left(_) => return Err("an occurrence on the way is not placed".into()),
        }
    }
    Ok(leaf)
}

/// One constraint of the plan: the opened assembly's first, then those of the sub-assembly
/// files in the order the files were read. Its place in this list is its number everywhere
/// here (it does not depend on the design written).
struct Item<'a> {
    c: &'a Constraint,
    /// The list it is from and its place there (its picks are found by these).
    pc: &'a PlanConstraints,
    local: usize,
    /// The entry of [`Plan::assemblies`] whose file holds it: 0 the opened assembly.
    asm: usize,
    /// The sub-assembly's name in front of the joint's (`SUB`); empty for the opened assembly.
    label: String,
    /// The constraint's own name.
    base: String,
}

impl Item<'_> {
    /// The joint's name in the component `copy` of its file: `Mate:3`, `SUB/Mate:3`, `SUB,
    /// copy 2/Mate:3`.
    fn name(&self, copy: usize) -> String {
        match (self.asm, copy) {
            (0, _) => self.base.clone(),
            (_, 0) => format!("{}/{}", self.label, self.base),
            (_, k) => format!("{}, copy {}/{}", self.label, k + 1, self.base),
        }
    }
}

fn items(plan: &Plan) -> Vec<Item<'_>> {
    let mut out = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let top = plan.constraints.iter().map(|pc| (0usize, pc));
    for (asm, pc) in top.chain(plan.nested.iter().map(|(a, pc)| (*a, pc))) {
        let Ok(list) = &pc.read else { continue };
        let mut label = String::new();
        if asm != 0 {
            let name = plan
                .assemblies
                .get(asm)
                .map(|a| a.name.clone())
                .unwrap_or_default();
            label = name.clone();
            let mut n = 1;
            while labels.contains(&label) {
                n += 1;
                label = format!("{name} ({n})");
            }
            labels.push(label.clone());
        }
        for (local, c) in list.iter().enumerate() {
            let base = c
                .name
                .clone()
                .unwrap_or_else(|| format!("{} {}", c.kind.text(), local + 1));
            out.push(Item {
                c,
                pc,
                local,
                asm,
                label: label.clone(),
                base,
            });
        }
    }
    out
}

/// Whether a side may need a point from its part's stored solid: a planar face, the axis or
/// the surface of a round face, a circle edge or its axis, the direction of a face or an edge.
fn wants_solid(c: &Constraint, side: usize) -> bool {
    let s = &c.sides[side];
    matches!(
        c.kind,
        Kind::Mate | Kind::Insert | Kind::Flush | Kind::Angle | Kind::Tangent
    ) && !c.suppressed()
        && side < 2
        && matches!(
            (&s.entity, &s.geometry),
            (
                Entity::Face {
                    of: Of::AxisOfFace,
                    ..
                },
                Geometry::Line { .. }
            ) | (
                Entity::Edge { .. },
                Geometry::Circle { .. } | Geometry::Line { .. } | Geometry::Direction(_)
            ) | (
                Entity::Face { of: Of::Face, .. },
                Geometry::Plane { .. } | Geometry::Cylinder { .. }
            ) | (
                Entity::Face {
                    of: Of::DirectionOfFace,
                    ..
                },
                Geometry::Direction(_)
            )
        )
}

/// Finds in the parts' stored solids the points of the sides that need one
/// ([`PlanConstraints::picks`]); each part file is read once more, only for this. `paths`:
/// the part files as [`crate::assembly_design::read`] found them.
pub fn find_picks(plan: &mut Plan, paths: &[finder::Path], folder: &dyn Folder) {
    // per part the sides to find: (the list: none the opened assembly's, else the entry of
    // `Plan::nested`; the constraint; the side)
    let mut by_part: BTreeMap<usize, Vec<(Option<usize>, usize, usize)>> = BTreeMap::new();
    let lists = plan.constraints.iter().map(|pc| (None, 0usize, pc)).chain(
        plan.nested
            .iter()
            .enumerate()
            .map(|(n, (a, pc))| (Some(n), *a, pc)),
    );
    for (which, asm, pc) in lists {
        let Ok(list) = &pc.read else { continue };
        for (ci, c) in list.iter().enumerate() {
            for s in 0..c.sides.len() {
                if !wants_solid(c, s) {
                    continue;
                }
                if let Ok(leaf) = follow(plan, None, &Root::file(asm), &c.sides[s].path) {
                    if plan.parts[leaf.part].body.is_ok() {
                        by_part.entry(leaf.part).or_default().push((which, ci, s));
                    }
                }
            }
        }
    }
    let mut picks: Vec<(Option<usize>, (usize, usize), Result<Pick, String>)> = Vec::new();
    for (part, sides) in by_part {
        let named = paths
            .get(part)
            .ok_or_else(|| "the part's file is not known".to_string())
            .and_then(|p| named_solid(folder, p));
        for (which, ci, s) in sides {
            let list = match which {
                None => plan
                    .constraints
                    .as_ref()
                    .and_then(|pc| pc.read.as_ref().ok()),
                Some(n) => plan.nested[n].1.read.as_ref().ok(),
            };
            let Some(side) = list.and_then(|l| l.get(ci)).map(|c| &c.sides[s]) else {
                continue;
            };
            let pick = match &named {
                Ok(n) => constraints::pick_in_solid(n, side),
                Err(why) => Err(why.clone()),
            };
            picks.push((which, (ci, s), pick));
        }
    }
    for (which, key, pick) in picks {
        let pc = match which {
            None => plan.constraints.as_mut(),
            Some(n) => plan.nested.get_mut(n).map(|x| &mut x.1),
        };
        if let Some(pc) = pc {
            pc.picks.insert(key, pick);
        }
    }
}

/// The named faces and edges of the stored solid of the part file at `path`.
pub fn named_solid(folder: &dyn Folder, path: &finder::Path) -> Result<brep::Named, String> {
    let data = folder.read(path).ok_or("the part cannot be read")?;
    let file = crate::container::PartFile::open_segments(&data, None, &[crate::SOLID_SEGMENT])
        .map_err(|e| e.to_string())?;
    drop(data);
    let nodes = file
        .segment(crate::SOLID_SEGMENT)
        .map_err(|e| e.to_string())?
        .ok_or("no stored solid in the part")?;
    let node = nodes
        .iter()
        .find(|n| n.type_id == brep::SOLID_NODE)
        .ok_or("no solid node in the part")?;
    let parsed = brep::Parsed::of(&node.data).map_err(|b| b.to_string())?;
    Ok(brep::named(&parsed, &node.data))
}

/// The SolidCraft rule of a constraint of the kinds written now, from its kind and the kinds
/// of its copies, or why it has none yet.
fn rule(c: &Constraint) -> Result<&'static str, Left> {
    let g: Vec<&str> = c.sides.iter().map(|s| s.geometry.kind()).collect();
    match (c.kind, g.as_slice()) {
        (Kind::Mate, ["plane", "plane"]) => Ok("mate"),
        (Kind::Flush, ["plane", "plane"]) => Ok("flush"),
        (Kind::Mate, ["line", "line"]) => Ok("concentric"),
        (Kind::Insert, ["circle", "circle"]) => Ok("insert"),
        (Kind::Angle, [a, b, ..]) if [*a, *b].iter().all(|k| matches!(*k, "direction" | "plane" | "line" | "circle" | "cylinder")) => Ok("angle"),
        (Kind::Tangent, ["plane", "cylinder"] | ["cylinder", "plane"]) => Ok("tangent"),
        (Kind::Tangent, ["cylinder", "cylinder"]) => Err(left(NOT_IMPORTED, "tangent of two cylinders: SolidCraft has no constraint for it (its tangent takes a planar and a round face; feature request 24)")),
        (Kind::Tangent, kinds) => Err(left(NOT_IMPORTED, format!("tangent of {}: not written (SolidCraft's tangent takes a planar and a cylindrical face only)", kinds.join(" and ")))),
        (Kind::Mate | Kind::Flush | Kind::Insert, kinds) => Err(left(NOT_IMPORTED, format!("{} of {}: not written yet", c.kind.text(), kinds.join(" and ")))),
        (Kind::JointRigid, ["frame", "frame"]) => Ok("rigid"),
        (Kind::JointRotational, ["frame", "frame"]) => Ok("revolute"),
        (Kind::JointSlider, ["frame", "frame"]) => Ok("slider"),
        (Kind::JointCylindrical, ["frame", "frame"]) => Ok("cylindrical"),
        (Kind::JointPlanar, ["frame", "frame"]) => Ok("planar"),
        (Kind::JointBall, ["frame", "frame"]) => Ok("ball"),
        (kind, _) if kind.is_joint() => Err(left(NOT_IMPORTED, format!("{}: a side's frame does not read", kind.text()))),
        (Kind::ProjectedReference, _) => Err(left(
            NOT_IMPORTED,
            "projected reference: geometry of one part projected into a sketch of another (an adaptive part); the part keeps its shape, the link to the other part is not imported",
        )),
        (Kind::AddInAssociation, _) => Err(left(
            NOT_IMPORTED,
            format!(
                "add-in association ({}): kept by an add-in of Inventor between two pieces of geometry; it is no placement rule and is not imported",
                c.owner.as_deref().filter(|o| !o.is_empty()).unwrap_or("no owner named")
            ),
        )),
        (kind, _) => Err(left(NOT_IMPORTED, format!("{}: not imported yet", kind.text()))),
    }
}

fn num(v: f64) -> Value {
    json!(if v == 0.0 { 0.0 } else { v })
}

fn point(p: V3) -> Value {
    json!([num(p[0]), num(p[1]), num(p[2])])
}

/// The commands for the constraints of `plan` on the design `written`, and what is left out
/// before asking (`refused`: constraints SolidCraft refused to make before, not asked again;
/// `asking`: false when no more is asked, after too many refusals).
/// `inner`: why those of sub-assembly files are not asked, when they are not (the estimate
/// of the design's opening, refusals: [`inner_off`]).
pub fn prepare(
    plan: &Plan,
    written: &Written,
    refused: &[(usize, String)],
    asking: bool,
    inner: Option<&Left>,
) -> Prepared {
    let mut out = Prepared::default();
    let all = items(plan);
    if all.is_empty() {
        return out;
    }
    // the components each assembly file has in the design, by their first placements: the
    // opened assembly's one, a sub-assembly's shared one and its copies
    let roots = roots(plan, written);
    let of = |asm: usize| -> Vec<&Root> {
        match asm {
            0 => roots.first().into_iter().flatten().collect(),
            _ => roots
                .iter()
                .skip(1)
                .flatten()
                .filter(|r| r.asm == asm)
                .collect(),
        }
    };
    // the round sides of constraints SolidCraft refused for their round face: another
    // constraint on the same spot of the same part would be refused as well (a part placed
    // many times), and each refusal costs an opening of the whole design
    let mut doubted: Vec<(usize, [i64; 3], String)> = Vec::new(); // (part, spot, constraint)
    for (ci, why) in refused {
        if !why.contains("cylindrical face") {
            continue;
        }
        if let Some(Ok((_, _, spots))) = all
            .get(*ci)
            .map(|it| one(plan, it, written, of(it.asm).first().copied(), *ci, 0))
        {
            let name = all[*ci].c.name.clone().unwrap_or_default();
            doubted.extend(spots.into_iter().map(|(part, at)| (part, at, name.clone())));
        }
    }
    let mut made = 0usize;
    let over = || {
        left(NOT_IMPORTED, format!("more than {MOST_MADE} constraints to make in one assembly: SolidCraft's time to make them grows with the square of their number"))
    };
    for (ci, it) in all.iter().enumerate() {
        let c = it.c;
        let components = of(it.asm);
        match one(plan, it, written, components.first().copied(), ci, 0) {
            Err(l) => out.left.push((ci, l)),
            Ok(_) if refused.iter().any(|(r, _)| *r == ci) => {
                let why = refused
                    .iter()
                    .find(|(r, _)| *r == ci)
                    .map(|(_, w)| w.as_str())
                    .unwrap_or("");
                out.left.push((
                    ci,
                    left(REFUSED, format!("SolidCraft refuses to make it ({why})")),
                ));
            }
            Ok((_, _, spots))
                if doubted
                    .iter()
                    .any(|d| spots.iter().any(|s| s.0 == d.0 && s.1 == d.1)) =>
            {
                out.left.push((ci, left(REFUSED, "not asked: a round side of it is the edge or face of the same part that SolidCraft refused in another constraint (no cylindrical face there)")));
            }
            Ok(_) if it.asm != 0 && inner.is_some() => {
                out.left.push((ci, inner.expect("just seen").clone()))
            }
            Ok(_) if !asking && it.asm == 0 => out.left.push((ci, not_asked())),
            Ok(_) if made >= MOST_MADE => out.left.push((ci, over())),
            Ok((r, commands, _)) => {
                made += 1;
                if c.kind.is_joint() {
                    out.notes.extend(
                        joint_notes(plan, written, components[0], c)
                            .into_iter()
                            .map(|n| (ci, n)),
                    );
                }
                out.rules.insert(ci, r);
                out.asks.extend(commands.into_iter().map(|command| Ask {
                    constraint: ci,
                    copy: 0,
                    command,
                }));
                // once more in each copy of the sub-assembly's component
                for (copy, root) in components.iter().enumerate().skip(1) {
                    if made >= MOST_MADE {
                        out.copies_left.push((ci, copy, over()));
                        continue;
                    }
                    match one(plan, it, written, Some(root), ci, copy) {
                        Ok((_, commands, _)) => {
                            made += 1;
                            out.asks.extend(commands.into_iter().map(|command| Ask {
                                constraint: ci,
                                copy,
                                command,
                            }));
                        }
                        Err(l) => out.copies_left.push((ci, copy, l)),
                    }
                }
            }
        }
    }
    // the constraints with a round side first: SolidCraft refuses only those (a round face it
    // does not take as a cylinder), a refusal ends the run, and what it made before it is
    // made in vain
    out.asks.sort_by_key(|a| {
        !["a", "b"]
            .iter()
            .any(|s| a.command["params"][s].get("circle").is_some())
    });
    out
}

/// Why a constraint is not asked after refusals.
fn not_asked() -> Left {
    left(REFUSED, format!("not asked: SolidCraft refused other constraints of this assembly before it, and each refusal costs an opening of the whole design (at most {MOST_REFUSED}, within {:.0} s)", MOST_REFUSED_MS / 1000.0))
}

/// How many of the plan's constraints are the opened assembly's (the first of the list that
/// [`Ask::constraint`] counts in).
pub fn top_len(plan: &Plan) -> usize {
    plan.constraints
        .as_ref()
        .and_then(|pc| pc.read.as_ref().ok())
        .map_or(0, Vec::len)
}

/// Why the constraints of sub-assembly files are not asked in the design `written`, if they
/// are not: its opening is estimated above [`crate::budget::NESTED_CONSTRAINTS_OPEN_MS`]
/// (`open_ms`), or SolidCraft refused constraints before (`refusals`: whether the rule of
/// [`MOST_REFUSED`] and [`MOST_REFUSED_MS`], counted over all refusals, still lets them be
/// asked). A refusal among them never costs the opened assembly its own.
pub fn inner_off(written: &Written, open_ms: f64, refusals: bool) -> Option<Left> {
    let most = crate::budget::NESTED_CONSTRAINTS_OPEN_MS;
    if open_ms > most {
        return Some(left(
            NOT_IMPORTED,
            format!(
                "not written: opening this design ({:.1} MB of solids) is estimated to take SolidCraft {:.0} s, and the constraints of sub-assemblies are made only up to {:.0} s (making them makes an opening up to 2.6 times as long, and the design is opened once more to prove them)",
                written.step_bytes() as f64 / 1e6,
                open_ms / 1000.0,
                most / 1000.0
            ),
        ));
    }
    (!refusals).then(not_asked)
}

/// A round side's spot: the part and the picked point in its coordinates, to 1e-3 mm.
type Spot = (usize, [i64; 3]);

/// The commands of one constraint (one; two for an insert with an offset, whose sense
/// against SolidCraft's end face is not known: the one that holds is kept).
/// Also the round sides' spots. `root`: the component of the constraint's assembly file it
/// is asked in (none: the file has no component placed in the design), its number `copy`.
fn one(
    plan: &Plan,
    it: &Item,
    written: &Written,
    root: Option<&Root>,
    ci: usize,
    copy: usize,
) -> Result<(&'static str, Vec<Value>, Vec<Spot>), Left> {
    let (c, pc) = (it.c, it.pc);
    let r = rule(c)?;
    if c.suppressed() {
        return Err(left(SUPPRESSED, "suppressed in the file: not written"));
    }
    let explicit = r == "angle" && c.sides.len() == 3 && c.flags & constraints::EXPLICIT != 0;
    if c.sides.len() != 2 && !explicit {
        return Err(left(NOT_IMPORTED, "not two sides"));
    }
    for s in &c.sides[..2] {
        let why = match &s.entity {
            Entity::Face { .. } | Entity::Edge { .. } => continue,
            // a joint's frame stands in its part's coordinates whatever it is taken from
            _ if c.kind.is_joint() && !s.path.is_empty() => continue,
            Entity::Work { own: true, .. } => {
                "a side is work or origin geometry of the assembly itself: not written yet"
            }
            Entity::Work { .. } => "a side is work or origin geometry of a part: not written yet",
            Entity::IMate { .. } => "a side is defined by an iMate: not written yet",
            Entity::Unknown(_) => "a side's entity is not decoded",
        };
        return Err(left(NOT_IMPORTED, why));
    }
    let root = match (root, it.asm) {
        (Some(root), _) => root,
        (None, 0) => return Err(left(
            NOT_IMPORTED,
            "a side's occurrence is not placed in the design (the design has no top occurrence)",
        )),
        (None, _) => {
            return Err(left(
                NOT_IMPORTED,
                "its sub-assembly is not placed in the design",
            ))
        }
    };
    let mut leaves = Vec::new();
    for s in &c.sides[..2] {
        match follow(plan, Some(written), root, &s.path) {
            Ok(l) => leaves.push(l),
            Err(why) => {
                return Err(left(
                    NOT_IMPORTED,
                    format!("a side's occurrence is not placed in the design ({why})"),
                ))
            }
        }
    }
    // the proof: the constraint holds on the copies, placed where the design places them
    let mut placed: Vec<Geometry> = c
        .sides
        .iter()
        .zip(&leaves)
        .map(|(s, l)| s.geometry.placed(&l.placement))
        .collect();
    if explicit {
        // the reference vector, only for the proof: the assembly's own geometry stands where
        // its component does (the design's top for the opened assembly)
        let third = &c.sides[2];
        let at = match third.path.is_empty() {
            true => root.placement,
            false => {
                follow(plan, Some(written), root, &third.path)
                    .map_err(|why| {
                        left(
                            NOT_IMPORTED,
                            format!(
                            "the reference vector's occurrence is not placed in the design ({why})"
                        ),
                        )
                    })?
                    .placement
            }
        };
        placed.push(third.geometry.placed(&at));
    }
    match constraints::residual(c, &placed) {
        Ok(res) if res.holds() => {}
        Ok(_) => return Err(left(NOT_SATISFIED, "does not hold where the file places its parts (unsolved or conflicting in the file): not written")),
        Err(why) => return Err(left(NOT_IMPORTED, why)),
    }
    if c.kind.is_joint() {
        let mut command = joint_command(c, ci, r, &placed, &leaves);
        if copy > 0 {
            command["params"]["name"] = json!(format!("c{ci}.0@{copy}"));
        }
        return Ok((r, vec![command], Vec::new()));
    }
    let value = c
        .parameter(0)
        .filter(|p| p.unit == constraints::Unit::Length)
        .map_or(0.0, |p| p.value);
    if r == "concentric" && value.abs() > constraints::LENGTH {
        return Err(left(
            NOT_IMPORTED,
            "mate of axes at a distance: not written yet",
        ));
    }
    let mut sides = Vec::new();
    let mut spots = Vec::new();
    for (k, (s, leaf)) in c.sides.iter().zip(&leaves).enumerate() {
        let pick = match (&s.geometry, pc.picks.get(&(it.local, k))) {
            // a point inside the face, so that SolidCraft takes that face and not one beside it;
            // the copy's origin where none is found (it may lie on an edge or off the face)
            (Geometry::Plane { origin, .. }, found) => found
                .and_then(|p| p.as_ref().ok())
                .copied()
                .unwrap_or(Pick::Face(*origin)),
            (_, Some(Ok(p))) => *p,
            (_, Some(Err(why))) => {
                return Err(left(
                    NOT_IMPORTED,
                    format!("a side is not found in its part's stored solid ({why})"),
                ))
            }
            (_, None) => {
                return Err(left(
                    NOT_IMPORTED,
                    "a side is not looked for in its part's stored solid",
                ))
            }
        };
        let wanted = match (r, &pick) {
            ("mate" | "flush", Pick::Face(_))
            | ("concentric" | "insert", Pick::Circle(_))
            | ("angle", _) => true,
            ("tangent", Pick::Face(_)) => matches!(s.geometry, Geometry::Plane { .. }),
            ("tangent", Pick::Circle(_)) => matches!(s.geometry, Geometry::Cylinder { .. }),
            _ => false,
        };
        if !wanted {
            return Err(left(NOT_IMPORTED, "a side is found in its part's stored solid as another kind of entity than the constraint needs"));
        }
        let occurrence = *leaf.path.last().expect("a leaf has a path");
        let mut side = json!({ "occurrence": occurrence, "path": leaf.path });
        let world = leaf.placement.apply(pick.at());
        match pick {
            Pick::Face(_) => side["face"] = point(world),
            Pick::Circle(at) => {
                spots.push((leaf.part, at.map(|x| (x * 1e3).round() as i64)));
                side["circle"] = point(world);
            }
            Pick::Edge(_, z) => {
                side["edge"] = point(world);
                side["z"] = point(sub(leaf.placement.apply(z), leaf.placement.translation));
            }
        }
        sides.push(side);
    }
    let make = |offset: Option<f64>, more: Value, variant: usize| {
        let name = if copy > 0 {
            format!("c{ci}.{variant}@{copy}")
        } else {
            format!("c{ci}.{variant}")
        };
        let mut params =
            json!({ "type": r, "a": sides[0], "b": sides[1], "name": name, "quiet": true });
        if let Some(v) = offset {
            params["offset"] = num(v);
        }
        for (key, v) in more.as_object().into_iter().flatten() {
            params[key] = v.clone();
        }
        json!({ "command": "assembly.constraint.create", "params": params })
    };
    let none = || json!({});
    Ok(match r {
        "mate" | "flush" => (r, vec![make(Some(value), none(), 0)], spots),
        "insert" if value.abs() > constraints::LENGTH => (
            r,
            vec![make(Some(value), none(), 0), make(Some(-value), none(), 1)],
            spots,
        ),
        "insert" => (r, vec![make(Some(0.0), none(), 0)], spots),
        "angle" => {
            // SolidCraft's angle has no sense: it is the angle between its two frames' z (a
            // face's outward normal, a round end's way out, an edge's z as given), one of them
            // reversed unless `flip`; the file's angle is one of the two, so both are asked
            // and the one that holds is kept
            let deg = c
                .parameter(0)
                .filter(|p| p.unit == constraints::Unit::Angle)
                .map_or(0.0, |p| p.stored.to_degrees());
            let folded = deg.abs().rem_euclid(360.0);
            let folded = if folded > 180.0 {
                360.0 - folded
            } else {
                folded
            };
            (
                r,
                vec![
                    make(None, json!({ "angle": num(folded), "flip": false }), 0),
                    make(None, json!({ "angle": num(folded), "flip": true }), 1),
                ],
                spots,
            )
        }
        "tangent" => {
            // the gap from the planar face to the round one: SolidCraft's offset is measured
            // along the face's outward normal, which is the copy's normal or its opposite
            let (plane, cylinder) = match (&placed[0], &placed[1]) {
                (p @ Geometry::Plane { .. }, q) | (q, p @ Geometry::Plane { .. }) => (p, q),
                _ => return Err(left(NOT_IMPORTED, "tangent: no planar side")),
            };
            let (
                Geometry::Plane { origin, normal },
                Geometry::Cylinder {
                    point: at, radius, ..
                },
            ) = (plane, cylinder)
            else {
                return Err(left(NOT_IMPORTED, "tangent: no cylindrical side"));
            };
            let along = dot(sub(*at, *origin), *normal);
            let mut gaps = vec![along - radius, -along - radius];
            // the file's own value first, where it is one of them (and as the file has it)
            if (gaps[1] - value).abs() <= constraints::LENGTH
                && (gaps[0] - value).abs() > constraints::LENGTH
            {
                gaps.swap(0, 1);
            }
            if (gaps[0] - value).abs() <= constraints::LENGTH {
                gaps[0] = value;
            }
            (
                r,
                gaps.iter()
                    .enumerate()
                    .map(|(k, g)| make(Some(*g), none(), k))
                    .collect(),
                spots,
            )
        }
        _ => (r, vec![make(None, none(), 0)], spots),
    })
}

/// Whether the SolidCraft rule is a joint's (`joint.create`), not a constraint's.
fn is_joint_rule(r: &str) -> bool {
    matches!(
        r,
        "rigid" | "revolute" | "slider" | "cylindrical" | "planar" | "ball"
    )
}

/// The limits of one freedom of a joint as SolidCraft takes them (`[min, max]`, degrees or
/// mm), where the file's are both in use and the joint stands between them (`now`); else why
/// they are not carried, with what is told of this joint alone. An angle's limits are moved
/// by whole turns to where it stands. One end in use (docs/inventor/MAPPING.md "One end in use"):
/// SolidCraft has no limit with one end, so it is named with the end and the way it bounds
/// (on the side of the other stored end).
fn joint_limits(
    c: &Constraint,
    angular: bool,
    now: f64,
) -> Option<Result<[f64; 2], (String, Option<String>)>> {
    let l = c.joint_limits(angular)?;
    let (what, unit) = if angular {
        ("angle", "°")
    } else {
        ("slide", " mm")
    };
    if l.in_use != [true, true] {
        let (used, other, names) = if l.in_use[0] {
            (l.start, l.end, ("start", "end"))
        } else {
            (l.end, l.start, ("end", "start"))
        };
        let bound = match used.partial_cmp(&other) {
            Some(std::cmp::Ordering::Less) => "minimum",
            Some(std::cmp::Ordering::Greater) => "maximum",
            _ => "limit",
        };
        let detail = format!("{bound} {used:.4}{unit} in use (the file's {}); its {} {other:.4}{unit} is not in use; the joint stands at {now:.4}{unit}", names.0, names.1);
        return Some(Err((format!("written without the limit of its {what}: only one end is in use in the file, and a SolidCraft limit needs both a minimum and a maximum"), Some(detail))));
    }
    let (mut low, mut high) = (l.start.min(l.end), l.start.max(l.end));
    let slack = if angular { 1e-4 } else { constraints::LENGTH };
    if angular {
        let turns = ((now - low + slack) / 360.0).floor() * 360.0;
        low += turns;
        high += turns;
    }
    if now < low - slack || now > high + slack {
        return Some(Err((format!("written without the limits of its {what}: it stands outside the limits of its {what} where the file places its parts"), None)));
    }
    Some(Ok([low.min(now), high.max(now)]))
}

/// A joint's sides and frames as the proof placed them (`None` when it is not placed).
fn joint_placed(
    plan: &Plan,
    written: &Written,
    root: &Root,
    c: &Constraint,
) -> Option<Vec<Geometry>> {
    c.sides
        .iter()
        .map(|s| {
            Some(
                s.geometry
                    .placed(&follow(plan, Some(written), root, &s.path).ok()?.placement),
            )
        })
        .collect()
}

/// What a joint that is asked for is written without: limits that are not carried, a stored
/// angle or slide that is not where the parts stand.
fn joint_notes(plan: &Plan, written: &Written, root: &Root, c: &Constraint) -> Vec<Left> {
    let Some(m) = joint_placed(plan, written, root, c)
        .as_deref()
        .and_then(constraints::JointMeasure::of)
    else {
        return Vec::new();
    };
    let turn = m.turn.to_degrees();
    let (angle, slide) = match c.kind {
        Kind::JointRotational => (Some(turn), None),
        Kind::JointCylindrical => (Some(turn), Some(m.at[2])),
        Kind::JointSlider => (None, Some(m.at[0])),
        _ => (None, None),
    };
    let mut notes = Vec::new();
    for (angular, now) in [(true, angle), (false, slide)] {
        let (what, unit) = if angular {
            ("angle", "°")
        } else {
            ("slide", " mm")
        };
        match now {
            Some(now) => {
                if let Some(Err((why, detail))) = joint_limits(c, angular, now) {
                    notes.push(Left {
                        detail,
                        ..left(JOINT_LIMITS, why)
                    });
                }
                let stored = c
                    .role(if angular {
                        constraints::ROLE_ANGLE
                    } else {
                        constraints::ROLE_SLIDE
                    })
                    .map(|p| p.value);
                let apart = |a: f64, b: f64| {
                    if angular {
                        ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                    } else {
                        (a - b).abs()
                    }
                };
                if let Some(stored) = stored.filter(|s| apart(*s, now) > 1e-4) {
                    notes.push(Left {
                        detail: Some(format!("{what} {stored:.4}{unit} in the file, {now:.4}{unit} where the parts stand")),
                        ..left(JOINT_VALUE, format!("the {what} stored with it is not where the file places its parts: written where they stand"))
                    });
                }
            }
            // a freedom this kind does not have in SolidCraft's joint
            None if c.joint_limits(angular).is_some() => notes.push(left(
                JOINT_LIMITS,
                format!(
                    "written without the limits of its {what}: a {} has none in SolidCraft",
                    c.kind.text()
                ),
            )),
            None => {}
        }
    }
    notes
}

/// `joint.create` for the joint `c` (docs/inventor/MAPPING.md "Assemblies: writing joints"): its two
/// frames given as points with their z and x, SolidCraft's side `a` the file's side 2 and `b`
/// its side 1, so that SolidCraft measures the gap, the angle and the slide as the file does.
/// A slider slides along the frames' x in the file and along z in SolidCraft: its frames are
/// given with z along the file's x and x along the file's z.
fn joint_command(
    c: &Constraint,
    ci: usize,
    r: &'static str,
    placed: &[Geometry],
    leaves: &[Leaf],
) -> Value {
    let frame = |k: usize| match &placed[k] {
        Geometry::Frame(f) => *f,
        _ => Placement::IDENTITY,
    };
    let axis = |f: &Placement, j: usize| [f.rotation[0][j], f.rotation[1][j], f.rotation[2][j]];
    let back = |v: V3| [-v[0], -v[1], -v[2]];
    let flipped = c.joint_flipped();
    let slider = c.kind == Kind::JointSlider;
    let side = |k: usize| {
        let f = frame(k);
        let (z, x) = match (slider, k) {
            (false, _) => (axis(&f, 2), axis(&f, 0)),
            (true, 1) => (axis(&f, 0), axis(&f, 2)),
            (true, _) => (
                axis(&f, 0),
                if flipped {
                    back(axis(&f, 2))
                } else {
                    axis(&f, 2)
                },
            ),
        };
        let leaf = &leaves[k];
        json!({ "occurrence": leaf.path.last().copied().unwrap_or(0), "path": leaf.path, "point": point(f.translation), "z": point(z), "x": point(x) })
    };
    let gap = c.joint_gap();
    let mut params = json!({ "type": r, "a": side(1), "b": side(0), "name": format!("c{ci}.0"), "quiet": true, "flip": slider || !flipped });
    match c.kind {
        Kind::JointRigid => {
            params["offset"] = num(gap);
            params["angle"] = num(0.0);
        }
        Kind::JointRotational | Kind::JointPlanar => params["offset"] = num(gap),
        Kind::JointSlider => params["offset_x"] = num(gap),
        _ => {}
    }
    if let Some(m) = constraints::JointMeasure::of(placed) {
        let turn = m.turn.to_degrees();
        let limit = |angular: bool, now: f64| match joint_limits(c, angular, now) {
            Some(Ok([low, high])) => json!([num(low), num(high)]),
            _ => Value::Null,
        };
        let limits = match c.kind {
            Kind::JointRotational => vec![limit(true, turn)],
            Kind::JointSlider => vec![limit(false, m.at[0])],
            Kind::JointCylindrical => vec![limit(true, turn), limit(false, m.at[2])],
            _ => Vec::new(),
        };
        if limits.iter().any(|l| !l.is_null()) {
            params["limits"] = Value::Array(limits);
        }
    }
    json!({ "command": "joint.create", "params": params })
}

/// What became of the constraints, for the report.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// The joints for the document, as SolidCraft saved them.
    pub joints: Vec<Value>,
    /// For each of `joints`: its constraint and rule.
    pub made: Vec<(usize, &'static str)>,
    /// The constraints written, by rule.
    pub written: BTreeMap<&'static str, usize>,
    pub left: Vec<(usize, Left)>,
    /// The constraints there were commands for (asked, or to ask when SolidCraft can be).
    pub to_make: usize,
    /// What the joints asked for are written without ([`Prepared::notes`]).
    pub notes: Vec<(usize, Left)>,
    /// For each of `joints`: the component of its file it is in ([`Ask::copy`]); a joint
    /// without an entry is in the first.
    pub copy_of: Vec<usize>,
    /// The joints asked for and written in copies of sub-assemblies' components (they do not
    /// count in `written` and `to_make`: their constraints do, by the first component).
    pub copies_asked: usize,
    pub copies_written: usize,
    /// What is not written in a copy (constraint, copy, why).
    pub copies_left: Vec<(usize, usize, Left)>,
    /// The constraints counted in `to_make`.
    pub asked: Vec<usize>,
}

/// Takes SolidCraft's answer to the commands of `prepared` (`answer`: `replies` per command,
/// `conflicts` of `joint.list` after them, `joints` as `file.save` wrote them; none when
/// SolidCraft was not asked, `why_not`): the joints of the constraints that SolidCraft made
/// without a conflict, renamed as the file names them, the rest left out.
pub fn adopt(plan: &Plan, prepared: &Prepared, answer: Option<&Value>, why_not: &str) -> Outcome {
    let mut out = Outcome {
        left: prepared.left.clone(),
        to_make: prepared.rules.len(),
        asked: prepared.rules.keys().copied().collect(),
        notes: prepared.notes.clone(),
        copies_left: prepared.copies_left.clone(),
        ..Outcome::default()
    };
    let all = items(plan);
    let Some(answer) = answer else {
        for ci in prepared.rules.keys() {
            out.left
                .push((*ci, left(NOT_IMPORTED, format!("not written: {why_not}"))));
        }
        out.left.sort_by_key(|l| l.0);
        return out;
    };
    let replies = answer["replies"].as_array().cloned().unwrap_or_default();
    let conflicts: HashMap<u64, String> = answer["conflicts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some((
                c["joint"].as_u64()?,
                c["why"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect();
    let saved: HashMap<u64, &Value> = answer["joints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|j| Some((j["id"].as_u64()?, j)))
        .collect();
    for (&ci, &r) in &prepared.rules {
        let copies: std::collections::BTreeSet<usize> = prepared
            .asks
            .iter()
            .filter(|a| a.constraint == ci)
            .map(|a| a.copy)
            .collect();
        for copy in copies {
            let mut kept = None;
            let mut why = String::new();
            for (k, _) in prepared
                .asks
                .iter()
                .enumerate()
                .filter(|(_, a)| a.constraint == ci && a.copy == copy)
            {
                let Some(id) = replies.get(k).and_then(|r| r["joint"].as_u64()) else {
                    why = "SolidCraft gave no joint for it".into();
                    continue;
                };
                if let Some(w) = conflicts.get(&id) {
                    why = w.clone();
                    continue;
                }
                match saved.get(&id) {
                    Some(j) => {
                        kept = Some((*j).clone());
                        break;
                    }
                    None => why = "SolidCraft did not save its joint".into(),
                }
            }
            if copy > 0 {
                out.copies_asked += 1;
            }
            match kept {
                Some(mut j) => {
                    j["name"] = json!(all.get(ci).map(|it| it.name(copy)).unwrap_or_default());
                    out.joints.push(j);
                    out.made.push((ci, r));
                    out.copy_of.push(copy);
                    match copy {
                        0 => *out.written.entry(r).or_insert(0) += 1,
                        _ => out.copies_written += 1,
                    }
                }
                None => {
                    // SolidCraft's two wordings of "it does not hold where the parts stand": held by a
                    // rigid group, and both parts grounded
                    let off = why.starts_with("off by") || why.ends_with("so it can move neither");
                    let l = match (off, is_joint_rule(r)) {
                        (true, false) => Left { detail: Some(format!("{r}: {why}")), ..left(REFUSED, "SolidCraft finds that it does not hold on the faces it picks where the parts stand") },
                        (true, true) => Left { detail: Some(format!("{r}: {why}")), ..left(REFUSED, "SolidCraft finds that the joint does not hold where the parts stand") },
                        (false, _) => left(REFUSED, why),
                    };
                    match copy {
                        0 => out.left.push((ci, l)),
                        _ => out.copies_left.push((ci, copy, l)),
                    }
                }
            }
        }
    }
    out.left.sort_by_key(|l| l.0);
    out
}

/// Why the plugin writes no constraint (mate, flush, insert, angle, tangent).
pub const PLUGIN_NO_CONSTRAINTS: &str = "not written by the plugin: SolidCraft lets an importer open and measure a design but not make a constraint in it, and only SolidCraft finds the faces a constraint is made on (the command line route writes them)";

/// The plugin's outcome (`assembly_check::Constraints::ByHand`): the joints of `prepared`
/// written as SolidCraft saves them ([`crate::assembly_joints::saved`]) where the stand-in
/// design proved them (`held`: by constraint, whether it holds; `Err`: why nothing was proved,
/// and none is written); every constraint that is not a joint and would be asked for is left
/// out with [`PLUGIN_NO_CONSTRAINTS`].
pub fn by_hand(
    plan: &Plan,
    prepared: &Prepared,
    json: &Value,
    held: Result<&HashMap<(usize, usize), bool>, &str>,
) -> Outcome {
    let all = items(plan);
    let is_joint = |ci: usize| all.get(ci).is_some_and(|it| it.c.kind.is_joint());
    let asked: Vec<usize> = prepared
        .rules
        .keys()
        .copied()
        .filter(|ci| is_joint(*ci))
        .collect();
    let mut out = Outcome {
        to_make: asked.len(),
        asked,
        notes: prepared.notes.clone(),
        ..Outcome::default()
    };
    for (ci, l) in &prepared.left {
        let c = all[*ci].c;
        let plugin =
            !c.kind.is_joint() && rule(c).is_ok() && !matches!(l.code, SUPPRESSED | NOT_SATISFIED);
        out.left.push((
            *ci,
            if plugin {
                left(NOT_IMPORTED, PLUGIN_NO_CONSTRAINTS)
            } else {
                l.clone()
            },
        ));
    }
    out.copies_left = prepared
        .copies_left
        .iter()
        .filter(|(ci, _, _)| is_joint(*ci))
        .cloned()
        .collect();
    for (&ci, &r) in &prepared.rules {
        if !is_joint(ci) {
            out.left
                .push((ci, left(NOT_IMPORTED, PLUGIN_NO_CONSTRAINTS)));
            continue;
        }
        // a joint is one command in each component of its file
        for ask in prepared.asks.iter().filter(|a| a.constraint == ci) {
            let copy = ask.copy;
            let proved = match held {
                Err(why) => Err(left(NOT_IMPORTED, format!("not written: {why}"))),
                Ok(h) => match h.get(&(ci, copy)) {
                    Some(true) => crate::assembly_joints::saved(&ask.command, json).map_err(|why| left(REFUSED, why)),
                    Some(false) => Err(left(REFUSED, "SolidCraft moves a part when it solves the joint where the design places the parts (on a stand-in design with the joints and nothing held): the joint, or another on the same part, does not hold there")),
                    None => Err(left(NOT_IMPORTED, "not written: not proved (not on the stand-in design)")),
                },
            };
            if copy > 0 {
                out.copies_asked += 1;
            }
            match proved {
                Ok(mut j) => {
                    j["name"] = json!(all[ci].name(copy));
                    out.joints.push(j);
                    out.made.push((ci, r));
                    out.copy_of.push(copy);
                    match copy {
                        0 => *out.written.entry(r).or_insert(0) += 1,
                        _ => out.copies_written += 1,
                    }
                }
                Err(l) if copy == 0 => out.left.push((ci, l)),
                Err(l) => out.copies_left.push((ci, copy, l)),
            }
        }
    }
    out.left.sort_by_key(|l| l.0);
    out
}

/// The id the first joint gets in the document `json`: above every id it has.
fn first_joint_id(json: &Value) -> u64 {
    let mut most = 0u64;
    for list in ["features", "components", "occurrences"] {
        for x in json[list].as_array().into_iter().flatten() {
            most = most.max(x["id"].as_u64().unwrap_or(0));
        }
    }
    for g in json["assembly"]["rigid_groups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        most = most.max(g["id"].as_u64().unwrap_or(0));
    }
    most + 1
}

/// `json` with `joints` as its `assembly.joints`, numbered from [`first_joint_id`] as
/// [`finish`] numbers them.
pub fn put_joints(json: &mut Value, joints: Vec<Value>) {
    let first = first_joint_id(json);
    let joints: Vec<Value> = joints
        .into_iter()
        .enumerate()
        .map(|(k, mut j)| {
            j["id"] = json!(first + k as u64);
            j
        })
        .collect();
    if !json["assembly"].is_object() {
        json["assembly"] = json!({});
    }
    json["assembly"]["joints"] = Value::Array(joints);
}

/// The design `written` with the joints of `outcome`, as [`finish`] will write it: the
/// document that is opened to prove them ([`prove_at_open`]).
pub fn with_joints(written: &Written, outcome: &Outcome) -> Value {
    let mut json = written.json.clone();
    put_joints(&mut json, outcome.joints.clone());
    json
}

/// Keeps of `outcome`'s joints those SolidCraft finds no conflict for when it opens the design
/// with them ([`with_joints`]; `conflicts`: `joint.list`'s, or why there is no answer). Made
/// without a conflict is not proof enough: the joint as saved is solved again at open, and a
/// side it then resolves otherwise (the saved pick alone, where a body's faces have no names,
/// half way between two rims) conflicts there. Without an answer nothing is proved and none
/// is kept. Each one dropped is `assembly-constraint-refused`.
pub fn prove_at_open(json: &Value, outcome: &mut Outcome, conflicts: Result<Vec<Value>, String>) {
    if outcome.joints.is_empty() {
        return;
    }
    let first = first_joint_id(json);
    let bad: BTreeMap<usize, String> = match &conflicts {
        Ok(list) => list
            .iter()
            .filter_map(|c| {
                let k = c["joint"].as_u64()?.checked_sub(first)? as usize;
                (k < outcome.joints.len()).then(|| (k, c["why"].as_str().unwrap_or("").to_string()))
            })
            .collect(),
        Err(_) => (0..outcome.joints.len())
            .map(|k| (k, String::new()))
            .collect(),
    };
    if bad.is_empty() {
        return;
    }
    let joints = std::mem::take(&mut outcome.joints);
    let made = std::mem::take(&mut outcome.made);
    let copy_of = std::mem::take(&mut outcome.copy_of);
    for (k, (j, (ci, r))) in joints.into_iter().zip(made).enumerate() {
        let copy = copy_of.get(k).copied().unwrap_or(0);
        let Some(why) = bad.get(&k) else {
            outcome.joints.push(j);
            outcome.made.push((ci, r));
            outcome.copy_of.push(copy);
            continue;
        };
        if copy > 0 {
            outcome.copies_written -= 1;
        } else if let Some(n) = outcome.written.get_mut(r) {
            *n -= 1;
            if *n == 0 {
                outcome.written.remove(r);
            }
        }
        let l = match &conflicts {
            Err(e) => left(REFUSED, format!("not proved to hold where the design is opened: SolidCraft gave no answer when it opened the design with them ({})", e.lines().next().unwrap_or(""))),
            Ok(_) if is_joint_rule(r) => Left {
                detail: Some(format!("{r}: {why}")),
                ..left(REFUSED, "SolidCraft made the joint where the parts stand, but finds that it does not hold when the design with it is opened")
            },
            Ok(_) => Left {
                detail: Some(format!("{r}: {why}")),
                ..left(REFUSED, "SolidCraft made it where the parts stand, but finds that it does not hold when the design with it is opened (it takes another face or rim for a side)")
            },
        };
        match copy {
            0 => outcome.left.push((ci, l)),
            _ => outcome.copies_left.push((ci, copy, l)),
        }
    }
    outcome.left.sort_by_key(|l| l.0);
}

/// A refused command's reason as SolidCraft words it, without the command's name.
pub fn refusal(why: &str) -> String {
    let why = why.trim();
    let why = why.split_once("): ").map_or(why, |(_, rest)| rest);
    why.trim_start_matches("invalid parameters for `assembly.constraint.create`: ")
        .trim_start_matches("invalid parameters for `joint.create`: ")
        .to_string()
}

pub const NESTED: &str = "assembly-constraints-nested";

/// "3 constraints", "1 joint", "2 constraints and 1 joint".
fn counted([constraints, joints]: [usize; 2]) -> String {
    let one = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    match (constraints, joints) {
        (c, 0) => one(c, "constraint"),
        (0, j) => one(j, "joint"),
        (c, j) => format!("{} and {}", one(c, "constraint"), one(j, "joint")),
    }
}

/// The item and the totals for the constraints and joints that the files of sub-assemblies
/// hold (docs/inventor/MAPPING.md "Constraints and joints in the files of sub-assemblies"): the totals
/// of all of them, the item for those that are not written, with why.
fn nested(
    plan: &Plan,
    top: &str,
    all: &[Item],
    outcome: &Outcome,
) -> Option<(Option<Loss>, Value)> {
    if plan.nested.is_empty() {
        return None;
    }
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut of = [0usize, 0];
    for it in all.iter().filter(|it| it.asm != 0) {
        *by_kind.entry(it.c.kind.text()).or_insert(0) += 1;
        of[it.c.kind.is_joint() as usize] += 1;
    }
    let inner = |ci: usize| all.get(ci).is_some_and(|it| it.asm != 0);
    let mut written: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (k, (ci, r)) in outcome.made.iter().enumerate() {
        if inner(*ci) && outcome.copy_of.get(k).copied().unwrap_or(0) == 0 {
            *written.entry(r).or_insert(0) += 1;
        }
    }
    let total_written: usize = written.values().sum();
    // those not written, by code and reason
    let mut left_out: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut reasons: Vec<(String, usize)> = Vec::new();
    let mut names = Vec::new();
    let mut not = [0usize, 0];
    for (ci, l) in outcome.left.iter().filter(|(ci, _)| inner(*ci)) {
        *left_out.entry(l.code).or_insert(0) += 1;
        not[all[*ci].c.kind.is_joint() as usize] += 1;
        names.push(all[*ci].name(0));
        match reasons.iter_mut().find(|r| r.0 == l.reason) {
            Some(r) => r.1 += 1,
            None => reasons.push((l.reason.clone(), 1)),
        }
    }
    let n = plan.nested.len();
    let to_make = outcome.asked.iter().filter(|ci| inner(**ci)).count();
    let mut total = json!({ "files": n, "constraints": of[0], "joints": of[1], "by_kind": by_kind, "to_make": to_make, "written": total_written, "written_by_rule": written, "left_out": left_out });
    total["reasons"] = json!(reasons
        .iter()
        .map(|(r, k)| (r.clone(), *k))
        .collect::<BTreeMap<String, usize>>());
    if outcome.copies_asked > 0 || !outcome.copies_left.is_empty() {
        total["copies"] = json!({ "asked": outcome.copies_asked, "written": outcome.copies_written, "not_written": outcome.copies_left.len() });
    }
    let left = not[0] + not[1];
    if left == 0 && outcome.copies_left.is_empty() {
        return Some((None, total));
    }
    reasons.sort_by(|a, b| b.1.cmp(&a.1));
    let mut why: Vec<String> = reasons
        .iter()
        .take(5)
        .map(|(r, k)| format!("{k}: {r}"))
        .collect();
    if reasons.len() > 5 {
        why.push(format!(
            "{} for {} more reasons (totals.constraints.in_sub_assemblies.reasons)",
            reasons[5..].iter().map(|r| r.1).sum::<usize>(),
            reasons.len() - 5
        ));
    }
    let more = if names.len() > 5 {
        format!(", and {} more", names.len() - 5)
    } else {
        String::new()
    };
    let copies = match outcome.copies_left.len() {
        0 => String::new(),
        k => {
            let (ci, copy, l) = &outcome.copies_left[0];
            format!(
                "; {k} of their joints are not written in a copy of a sub-assembly's component (a placement with an occurrence that an assembly's features changed), the first {}: {}",
                all.get(*ci).map(|it| it.name(*copy)).unwrap_or_default(),
                l.reason
            )
        }
    };
    let message = match left {
        0 => format!("the {} that the files of {n} sub-assembl{} hold are written, each once in its sub-assembly's component{copies}", counted(of), if n == 1 { "y" } else { "ies" }),
        _ => format!(
            "of the {} that the files of {n} sub-assembl{} hold between their own occurrences, {total_written} {} written (each once in its sub-assembly's component, for every placement of it) and {} not; their parts stand where the files place them, held in place by the rigid group; not written: {}; the first: {}{more}{copies}",
            counted(of),
            if n == 1 { "y" } else { "ies" },
            if total_written == 1 { "is" } else { "are" },
            counted(not),
            why.join("; "),
            names[..names.len().min(5)].join(", ")
        ),
    };
    let info = outcome.copies_left.is_empty()
        && left_out
            .keys()
            .all(|c| matches!(*c, NOT_SATISFIED | SUPPRESSED));
    Some((
        Some(Loss {
            severity: if info { "info" } else { "degraded" },
            code: NESTED,
            subject: top.to_string(),
            message,
        }),
        total,
    ))
}

/// The joints into the document (ids above every id it has), the totals and the loss items
/// of the constraints into `written`; `said`: how the constraints were asked, when not at
/// all (the item `assembly-constraints` says it).
pub fn finish(plan: &Plan, written: &mut Written, outcome: Outcome, said: Option<&str>) {
    let mut outcome = outcome;
    if !outcome.joints.is_empty() {
        put_joints(&mut written.json, std::mem::take(&mut outcome.joints));
    }
    let top = plan
        .assemblies
        .first()
        .map(|a| a.name.clone())
        .unwrap_or_default();
    let (unread, read_error) = match plan.constraints.as_ref().map(|p| (&p.read, p.unread)) {
        Some((Ok(_), unread)) => (unread, None),
        Some((Err(why), _)) => (0, Some(why.clone())),
        None => (0, None),
    };
    // the opened assembly's constraints and, after them, those of the sub-assemblies' files
    let all = items(plan);
    let list: Vec<&Constraint> = all.iter().map(|it| it.c).collect();
    let names: Vec<String> = all.iter().map(|it| it.name(0)).collect();
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for c in &list {
        *by_kind.entry(c.kind.text()).or_insert(0) += 1;
    }
    // the left-out constraints gathered by code and reason
    // (code, reason, the names and the counts of the opened assembly's, how many in all)
    let mut gathered: Vec<(&'static str, String, Vec<String>, [usize; 2], usize)> = Vec::new();
    let mut details: Vec<Value> = Vec::new();
    for (ci, l) in &outcome.left {
        let name = names.get(*ci).cloned().unwrap_or_default();
        if let Some(d) = &l.detail {
            details.push(json!({ "name": name, "code": l.code, "detail": d }));
        }
        let joint = list.get(*ci).is_some_and(|c| c.kind.is_joint()) as usize;
        if !gathered.iter().any(|g| g.0 == l.code && g.1 == l.reason) {
            gathered.push((l.code, l.reason.clone(), Vec::new(), [0, 0], 0));
        }
        let g = gathered
            .iter_mut()
            .find(|g| g.0 == l.code && g.1 == l.reason)
            .expect("just put");
        g.4 += 1;
        // those of sub-assemblies are named in one item of their own (`nested`)
        if all.get(*ci).is_none_or(|it| it.asm == 0) {
            g.2.push(name);
            g.3[joint] += 1;
        }
    }
    for (ci, copy, l) in &outcome.copies_left {
        if let Some(d) = &l.detail {
            details.push(json!({ "name": all.get(*ci).map(|it| it.name(*copy)).unwrap_or_default(), "code": l.code, "detail": d }));
        }
    }
    let joints_read = list.iter().filter(|c| c.kind.is_joint()).count();
    let mut left_out: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for (code, reason, names, of, every) in &gathered {
        *left_out.entry(code).or_insert(0) += every;
        reasons.insert(format!("{code}: {reason}"), *every);
        let n = names.len();
        if n == 0 {
            continue;
        }
        let shown: Vec<&str> = names.iter().take(5).map(String::as_str).collect();
        let more = if n > 5 {
            format!(", and {} more", n - 5)
        } else {
            String::new()
        };
        let what = counted(*of);
        let severity = match *code {
            NOT_SATISFIED | SUPPRESSED => "info",
            _ => "degraded",
        };
        written.losses.push(Loss {
            severity,
            code,
            subject: top.clone(),
            message: format!("{reason}; {what}: {}{more}", shown.join(", ")),
        });
    }
    // what the joints written are written without
    let mut noted: Vec<(&'static str, String, Vec<String>)> = Vec::new();
    let first = |k: usize| outcome.copy_of.get(k).copied().unwrap_or(0) == 0;
    for (ci, l) in outcome
        .notes
        .iter()
        .filter(|(ci, _)| outcome.made.iter().any(|m| m.0 == *ci))
    {
        let name = names.get(*ci).cloned().unwrap_or_default();
        if let Some(d) = &l.detail {
            details.push(json!({ "name": name, "code": l.code, "detail": d }));
        }
        match noted.iter_mut().find(|g| g.0 == l.code && g.1 == l.reason) {
            Some(g) => g.2.push(name),
            None => noted.push((l.code, l.reason.clone(), vec![name])),
        }
    }
    let mut joint_notes: BTreeMap<String, usize> = BTreeMap::new();
    for (code, reason, names) in &noted {
        joint_notes.insert(format!("{code}: {reason}"), names.len());
        let n = names.len();
        let more = if n > 5 {
            format!(", and {} more", n - 5)
        } else {
            String::new()
        };
        let what = if n == 1 {
            "1 joint".to_string()
        } else {
            format!("{n} joints")
        };
        let severity = if *code == JOINT_LIMITS {
            "degraded"
        } else {
            "info"
        };
        written.losses.push(Loss {
            severity,
            code,
            subject: top.clone(),
            message: format!("{reason}; {what}: {}{more}", names[..n.min(5)].join(", ")),
        });
    }
    // angles written without the sense the file measures them in
    let senseless: Vec<&str> = outcome
        .made
        .iter()
        .enumerate()
        .filter(|(k, (ci, r))| {
            first(*k) && *r == "angle" && list.get(*ci).is_some_and(|c| c.flags & OPPOSED == 0)
        })
        .filter_map(|(_, (ci, _))| names.get(*ci).map(String::as_str))
        .collect();
    if !senseless.is_empty() {
        let n = senseless.len();
        let more = if n > 5 {
            format!(", and {} more", n - 5)
        } else {
            String::new()
        };
        let what = if n == 1 {
            "1 constraint".to_string()
        } else {
            format!("{n} constraints")
        };
        written.losses.push(Loss {
            severity: "info",
            code: ANGLE_SENSE,
            subject: top.clone(),
            message: format!(
                "written as SolidCraft's angle, which has no sense: the file measures it in one sense (a directed angle, or one about a reference vector), SolidCraft takes the mirrored placement as well once a part is taken out of the rigid group; {what}: {}{more}",
                senseless[..n.min(5)].join(", ")
            ),
        });
    }
    let total_written: usize = outcome.written.values().sum();
    let mut totals = Map::new();
    if !senseless.is_empty() {
        totals.insert("angle_sense_not_kept".into(), json!(senseless.len()));
    }
    totals.insert("read".into(), json!(list.len()));
    totals.insert("unread".into(), json!(unread));
    totals.insert("by_kind".into(), json!(by_kind));
    totals.insert("to_make".into(), json!(outcome.to_make));
    totals.insert("written".into(), json!(total_written));
    totals.insert("written_by_rule".into(), json!(outcome.written));
    totals.insert("left_out".into(), json!(left_out));
    totals.insert("reasons".into(), json!(reasons));
    // what became of each kind: written, or the code and reason it was left out for
    let mut outcomes: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for (ci, c) in list.iter().enumerate() {
        let what = match (
            outcome.made.iter().find(|m| m.0 == ci),
            outcome.left.iter().find(|l| l.0 == ci),
        ) {
            (Some((_, r)), _) => format!("written: {r}"),
            (None, Some((_, l))) => format!("{}: {}", l.code, l.reason),
            (None, None) => "not asked".to_string(),
        };
        *outcomes
            .entry(c.kind.text())
            .or_default()
            .entry(what)
            .or_insert(0) += 1;
    }
    totals.insert("by_kind_outcome".into(), json!(outcomes));
    if !joint_notes.is_empty() {
        totals.insert("joint_notes".into(), json!(joint_notes));
    }
    if let Some(why) = &read_error {
        totals.insert("not_read".into(), json!(why));
    }
    if !details.is_empty() {
        details.truncate(50);
        totals.insert("details".into(), Value::Array(details));
    }
    if let Some((loss, total)) = nested(plan, &top, &all, &outcome) {
        written.losses.extend(loss);
        totals.insert("in_sub_assemblies".into(), total);
    }
    written.totals["constraints"] = Value::Object(totals);
    // the item that is always there, with the counts
    let rules: Vec<String> = outcome
        .written
        .iter()
        .map(|(r, n)| format!("{n} {r}"))
        .collect();
    let what = if joints_read == 0 {
        "constraints"
    } else {
        "constraints and joints"
    };
    let message = match (&read_error, said) {
        _ if plan.constraints.is_none() => format!(
            "the assembly's constraints and joints are not imported{}: the occurrences stand where the file has them, held in place by one rigid group",
            said.map_or(String::new(), |w| format!(" ({w})"))
        ),
        (Some(why), _) => format!("the assembly's constraints cannot be read ({why}): none is written; the occurrences stand where the file has them, held in place by one rigid group"),
        (None, _) if list.is_empty() && unread == 0 => "the assembly holds no constraints; the occurrences stand where the file has them, held in place by one rigid group".to_string(),
        (None, Some(why)) if total_written == 0 => format!("{} constraints read, none written ({why}); the occurrences stand where the file has them, held in place by one rigid group", list.len()),
        _ => format!(
            "{} read{}, {total_written} written as SolidCraft {what} ({}), {} left out (items assembly-constraint-*{}); the occurrences stand where the file has them, held in place by one rigid group, so the {what} are there to see and edit but move nothing until a part is taken out of the group",
            counted([list.len() - joints_read, joints_read]),
            if unread > 0 { format!(" ({unread} more do not read)") } else { String::new() },
            if rules.is_empty() { "none".to_string() } else { rules.join(", ") },
            outcome.left.len(),
            if plan.nested.is_empty() { "" } else { ", those of sub-assemblies in assembly-constraints-nested" }
        ),
    };
    let severity = if plan.constraints.is_some()
        && read_error.is_none()
        && unread == 0
        && total_written == list.len()
    {
        "info"
    } else {
        "degraded"
    };
    if let Some(item) = written
        .losses
        .iter_mut()
        .find(|l| l.code == "assembly-constraints")
    {
        item.message = message;
        item.severity = severity;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two mates made without a conflict, in a document whose highest id is 9.
    fn made() -> (Value, Outcome) {
        let json = json!({ "features": [{ "id": 3 }], "components": [{ "id": 4 }], "occurrences": [{ "id": 8 }], "assembly": { "rigid_groups": [{ "id": 9 }] } });
        let outcome = Outcome {
            joints: vec![
                json!({ "id": 5, "name": "Mate:1" }),
                json!({ "id": 6, "name": "Mate:2" }),
            ],
            made: vec![(0, "mate"), (3, "mate")],
            written: BTreeMap::from([("mate", 2)]),
            left: vec![(1, left(NOT_IMPORTED, "angle: not imported yet"))],
            to_make: 2,
            notes: Vec::new(),
            ..Outcome::default()
        };
        (json, outcome)
    }

    #[test]
    fn the_design_opened_to_prove_the_joints_is_the_one_written() {
        let (json, outcome) = made();
        let written = Written {
            json,
            ..Written::empty()
        };
        let design = with_joints(&written, &outcome);
        let ids: Vec<u64> = design["assembly"]["joints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| j["id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids, [10, 11]);
    }

    #[test]
    fn a_joint_that_conflicts_when_the_design_is_opened_is_not_written() {
        let (json, mut outcome) = made();
        let why = "off by 9.5250 mm and 180.000° from the placement the other joints give";
        prove_at_open(
            &json,
            &mut outcome,
            Ok(vec![json!({ "joint": 11, "name": "Mate:2", "why": why })]),
        );
        assert_eq!(outcome.joints, [json!({ "id": 5, "name": "Mate:1" })]);
        assert_eq!(outcome.made, [(0, "mate")]);
        assert_eq!(outcome.written, BTreeMap::from([("mate", 1)]));
        let (ci, l) = &outcome.left[1];
        assert_eq!((*ci, l.code), (3, REFUSED));
        assert!(
            l.reason.contains("when the design with it is opened"),
            "{}",
            l.reason
        );
        assert_eq!(l.detail.as_deref(), Some(format!("mate: {why}").as_str()));
        // none conflicts: all stay
        let (json, mut outcome) = made();
        prove_at_open(&json, &mut outcome, Ok(Vec::new()));
        assert_eq!((outcome.joints.len(), outcome.left.len()), (2, 1));
    }

    /// A joint with these parameters (role, value) and bits.
    fn joint(kind: Kind, bits: u32, parameters: &[(u16, f64)]) -> Constraint {
        let parameters = parameters
            .iter()
            .map(|&(role, value)| constraints::Parameter {
                role,
                name: "d1".into(),
                unit: if role & 0xFF == 4 {
                    constraints::Unit::Angle
                } else {
                    constraints::Unit::Length
                },
                value,
                stored: value,
            })
            .collect();
        Constraint {
            node: 1,
            node_type: String::new(),
            index: 1,
            kind,
            name: None,
            renamed: false,
            number: 1,
            flags: 0,
            state: (0, bits),
            parameters,
            sides: Vec::new(),
            owner: None,
        }
    }

    /// A frame at `origin` with x along +x or +y and z up or down.
    fn frame(origin: V3, x_along_y: bool, up: bool) -> Geometry {
        let z = if up { 1.0 } else { -1.0 };
        let rotation = match x_along_y {
            false => [[1.0, 0.0, 0.0], [0.0, z, 0.0], [0.0, 0.0, z]],
            true => [[0.0, -z, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, z]],
        };
        Geometry::Frame(Placement {
            rotation,
            translation: origin,
        })
    }

    fn leaves() -> Vec<Leaf> {
        vec![
            Leaf {
                part: 0,
                placement: Placement::IDENTITY,
                path: vec![6, 8],
            },
            Leaf {
                part: 0,
                placement: Placement::IDENTITY,
                path: vec![6, 7],
            },
        ]
    }

    #[test]
    fn a_joint_is_asked_with_the_files_side_2_first_and_flipped_the_other_way_round() {
        use constraints::{JOINT_ANGLE_LIMITS, JOINT_FLIPPED, ROLE_ANGLE_LIMITS, ROLE_GAP};
        // flipped in the file: SolidCraft's plain joint (z against z); the limits in order
        let c = joint(
            Kind::JointRotational,
            JOINT_FLIPPED | JOINT_ANGLE_LIMITS[0] | JOINT_ANGLE_LIMITS[1],
            &[
                (ROLE_GAP, 2.0),
                (ROLE_ANGLE_LIMITS[0], 120.0),
                (ROLE_ANGLE_LIMITS[1], -30.0),
            ],
        );
        let placed = [
            frame([5.0, 6.0, 9.0], true, false),
            frame([5.0, 6.0, 7.0], false, true),
        ];
        let asked = joint_command(&c, 4, "revolute", &placed, &leaves());
        assert_eq!(asked["command"], "joint.create");
        let p = &asked["params"];
        assert_eq!(
            (
                p["type"].as_str(),
                p["name"].as_str(),
                p["flip"].as_bool(),
                p["offset"].as_f64()
            ),
            (Some("revolute"), Some("c4.0"), Some(false), Some(2.0))
        );
        assert_eq!(
            p["a"],
            json!({ "occurrence": 7, "path": [6, 7], "point": [5.0, 6.0, 7.0], "z": [0.0, 0.0, 1.0], "x": [1.0, 0.0, 0.0] })
        );
        assert_eq!(
            p["b"],
            json!({ "occurrence": 8, "path": [6, 8], "point": [5.0, 6.0, 9.0], "z": [0.0, 0.0, -1.0], "x": [0.0, 1.0, 0.0] })
        );
        assert_eq!(p["limits"], json!([[-30.0, 120.0]]));
        // aligned in the file: SolidCraft's flipped joint; a rigid joint is asked at angle 0
        let c = joint(Kind::JointRigid, 0, &[(ROLE_GAP, 2.0)]);
        let p = &joint_command(
            &c,
            0,
            "rigid",
            &[
                frame([5.0, 6.0, 9.0], false, true),
                frame([5.0, 6.0, 7.0], false, true),
            ],
            &leaves(),
        )["params"];
        assert_eq!(
            (
                p["flip"].as_bool(),
                p["offset"].as_f64(),
                p["angle"].as_f64(),
                p.get("limits")
            ),
            (Some(true), Some(2.0), Some(0.0), None)
        );
    }

    #[test]
    fn a_slider_is_asked_along_the_frames_x() {
        use constraints::{JOINT_FLIPPED, JOINT_SLIDE_LIMITS, ROLE_GAP, ROLE_SLIDE_LIMITS};
        let bits = JOINT_SLIDE_LIMITS[0] | JOINT_SLIDE_LIMITS[1];
        let c = joint(
            Kind::JointSlider,
            bits,
            &[
                (ROLE_GAP, 3.0),
                (ROLE_SLIDE_LIMITS[0], 0.0),
                (ROLE_SLIDE_LIMITS[1], 50.0),
            ],
        );
        // side 1 stands 12 along x and 3 along z from side 2
        let p = &joint_command(
            &c,
            0,
            "slider",
            &[
                frame([12.0, 0.0, 3.0], false, true),
                frame([0.0, 0.0, 0.0], false, true),
            ],
            &leaves(),
        )["params"];
        assert_eq!(
            (p["flip"].as_bool(), p["offset_x"].as_f64(), p.get("offset")),
            (Some(true), Some(3.0), None)
        );
        for side in ["a", "b"] {
            assert_eq!(
                (&p[side]["z"], &p[side]["x"]),
                (&json!([1.0, 0.0, 0.0]), &json!([0.0, 0.0, 1.0])),
                "{side}"
            );
        }
        assert_eq!(p["limits"], json!([[0.0, 50.0]]));
        // flipped in the file: side 1's z is against side 2's, and SolidCraft is given it turned back
        let c = joint(Kind::JointSlider, JOINT_FLIPPED, &[(ROLE_GAP, 3.0)]);
        let p = &joint_command(
            &c,
            0,
            "slider",
            &[
                frame([12.0, 0.0, 3.0], false, false),
                frame([0.0, 0.0, 0.0], false, true),
            ],
            &leaves(),
        )["params"];
        assert_eq!(
            (&p["b"]["z"], &p["b"]["x"], p["flip"].as_bool()),
            (&json!([1.0, 0.0, 0.0]), &json!([0.0, 0.0, 1.0]), Some(true))
        );
    }

    #[test]
    fn what_the_files_of_sub_assemblies_hold_counts_apart_and_only_what_is_not_written_is_named() {
        use crate::assembly_design::AsmDef;
        let asm = |name: &str| AsmDef {
            name: name.into(),
            file: format!("{name}.iam"),
            occurrences: Ok(Vec::new()),
        };
        let of = |list: Vec<Constraint>| PlanConstraints {
            read: Ok(list),
            unread: 0,
            picks: HashMap::new(),
        };
        let named = |kind: Kind, name: &str| Constraint {
            name: Some(name.into()),
            ..joint(kind, 0, &[])
        };
        let mut plan = Plan {
            assemblies: vec![asm("top"), asm("arm"), asm("arm")],
            constraints: Some(of(vec![named(Kind::Mate, "Mate:1")])),
            ..Plan::default()
        };
        assert!(nested(&plan, "top", &items(&plan), &Outcome::default()).is_none());
        // two files of one name: the second's joints are named apart
        plan.nested = vec![
            (
                1,
                of(vec![
                    named(Kind::JointRigid, "Rigid:1"),
                    named(Kind::Mate, "Mate:1"),
                ]),
            ),
            (2, of(vec![named(Kind::Insert, "Insert:1")])),
        ];
        let all = items(&plan);
        let names: Vec<String> = all.iter().map(|it| it.name(0)).collect();
        assert_eq!(
            names,
            ["Mate:1", "arm/Rigid:1", "arm/Mate:1", "arm (2)/Insert:1"]
        );
        assert_eq!(all[1].name(1), "arm, copy 2/Rigid:1");
        // the rigid joint written (and once in a copy), the mate and the insert not
        let outcome = Outcome {
            made: vec![(0, "mate"), (1, "rigid"), (1, "rigid")],
            copy_of: vec![0, 0, 1],
            copies_asked: 1,
            copies_written: 1,
            left: vec![(2, left(NOT_SATISFIED, "does not hold")), (3, left(REFUSED, "SolidCraft finds that it does not hold on the faces it picks where the parts stand"))],
            asked: vec![0, 1, 3],
            ..Outcome::default()
        };
        let (loss, total) = nested(&plan, "top", &all, &outcome).unwrap();
        let loss = loss.unwrap();
        assert_eq!(
            (loss.code, loss.severity, loss.subject.as_str()),
            (NESTED, "degraded", "top")
        );
        assert!(loss.message.starts_with("of the 2 constraints and 1 joint that the files of 2 sub-assemblies hold between their own occurrences, 1 is written"), "{}", loss.message);
        assert!(
            loss.message.contains("and 2 constraints not;")
                && loss
                    .message
                    .ends_with("the first: arm/Mate:1, arm (2)/Insert:1"),
            "{}",
            loss.message
        );
        assert_eq!(total["written_by_rule"], json!({ "rigid": 1 }));
        assert_eq!(
            (
                total["files"].as_u64(),
                total["constraints"].as_u64(),
                total["joints"].as_u64(),
                total["written"].as_u64(),
                total["to_make"].as_u64()
            ),
            (Some(2), Some(2), Some(1), Some(1), Some(2))
        );
        assert_eq!(total["left_out"], json!({ NOT_SATISFIED: 1, REFUSED: 1 }));
        assert_eq!(
            total["copies"],
            json!({ "asked": 1, "written": 1, "not_written": 0 })
        );
        // every one written: no item, the totals stay
        let outcome = Outcome {
            made: vec![(1, "rigid"), (2, "mate"), (3, "insert")],
            ..Outcome::default()
        };
        let (loss, total) = nested(&plan, "top", &all, &outcome).unwrap();
        assert!(loss.is_none());
        assert_eq!(total["written"], 3);
    }

    #[test]
    fn the_constraints_of_sub_assemblies_are_asked_only_in_a_design_that_opens_fast_and_until_refusals(
    ) {
        let w = Written::empty();
        assert!(inner_off(&w, crate::budget::NESTED_CONSTRAINTS_OPEN_MS, true).is_none());
        let slow = inner_off(&w, 88_000.0, true).unwrap();
        assert_eq!(slow.code, NOT_IMPORTED);
        assert!(slow.reason.starts_with("not written: opening this design (0.0 MB of solids) is estimated to take SolidCraft 88 s, and the constraints of sub-assemblies are made only up to 50 s"), "{}", slow.reason);
        let refused = inner_off(&w, 1000.0, false).unwrap();
        assert_eq!(refused.code, REFUSED);
        assert!(
            refused
                .reason
                .starts_with("not asked: SolidCraft refused other constraints"),
            "{}",
            refused.reason
        );
        // the opened assembly's constraints come first in the count
        let of = |n: usize| PlanConstraints {
            read: Ok((0..n).map(|_| joint(Kind::Mate, 0, &[])).collect()),
            unread: 0,
            picks: HashMap::new(),
        };
        let plan = Plan {
            constraints: Some(of(3)),
            nested: vec![(1, of(2))],
            ..Plan::default()
        };
        assert_eq!((top_len(&plan), items(&plan).len()), (3, 5));
    }

    #[test]
    fn a_projected_reference_and_an_association_are_named_losses() {
        let of = |kind: Kind, owner: Option<&str>| Constraint {
            owner: owner.map(str::to_string),
            ..joint(kind, 0, &[])
        };
        let why = |c: &Constraint| rule(c).err().map(|l| (l.code, l.reason)).unwrap();
        let (code, reason) = why(&of(Kind::ProjectedReference, None));
        assert_eq!(code, NOT_IMPORTED);
        assert!(
            reason.starts_with(
                "projected reference: geometry of one part projected into a sketch of another"
            ),
            "{reason}"
        );
        let (code, reason) = why(&of(Kind::AddInAssociation, Some("com.example.Maker")));
        assert_eq!(code, NOT_IMPORTED);
        assert!(
            reason.starts_with("add-in association (com.example.Maker): kept by an add-in"),
            "{reason}"
        );
        assert!(why(&of(Kind::AddInAssociation, Some("")))
            .1
            .starts_with("add-in association (no owner named)"));
        assert_eq!(
            why(&of(Kind::Unknown(13), None)).1,
            "unknown 13: not imported yet"
        );
    }

    #[test]
    fn limits_are_carried_only_when_both_are_in_use_and_hold_the_joint() {
        use constraints::{
            JOINT_ANGLE_LIMITS, JOINT_SLIDE_LIMITS, ROLE_ANGLE_LIMITS, ROLE_SLIDE_LIMITS,
        };
        let both = JOINT_ANGLE_LIMITS[0] | JOINT_ANGLE_LIMITS[1];
        let angle = |bits: u32, start: f64, end: f64| {
            joint(
                Kind::JointRotational,
                bits,
                &[(ROLE_ANGLE_LIMITS[0], start), (ROLE_ANGLE_LIMITS[1], end)],
            )
        };
        assert_eq!(
            joint_limits(&angle(both, 90.0, -10.0), true, 40.0),
            Some(Ok([-10.0, 90.0]))
        );
        // an angle counts modulo a full turn: the limits are moved to where the joint stands
        assert_eq!(
            joint_limits(&angle(both, 178.5, 360.0), true, 0.0),
            Some(Ok([-181.5, 0.0]))
        );
        assert!(
            matches!(joint_limits(&angle(both, 50.0, 90.0), true, 40.0), Some(Err((why, None))) if why.contains("outside"))
        );
        // one end in use: named with the end and the way it bounds, never written
        let one = |bit: u32, start: f64, end: f64| match joint_limits(
            &angle(bit, start, end),
            true,
            60.0,
        ) {
            Some(Err((why, Some(detail)))) => {
                assert_eq!(why, "written without the limit of its angle: only one end is in use in the file, and a SolidCraft limit needs both a minimum and a maximum");
                detail
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(one(JOINT_ANGLE_LIMITS[0], 50.0, 90.0), "minimum 50.0000° in use (the file's start); its end 90.0000° is not in use; the joint stands at 60.0000°");
        assert_eq!(one(JOINT_ANGLE_LIMITS[1], 50.0, 90.0), "maximum 90.0000° in use (the file's end); its start 50.0000° is not in use; the joint stands at 60.0000°");
        assert!(one(JOINT_ANGLE_LIMITS[0], 90.0, 50.0)
            .starts_with("maximum 90.0000° in use (the file's start)"));
        // not in use, or of the other freedom: none
        assert_eq!(joint_limits(&angle(0, 50.0, 90.0), true, 60.0), None);
        assert_eq!(joint_limits(&angle(both, 50.0, 90.0), false, 60.0), None);
        let slide = joint(
            Kind::JointSlider,
            JOINT_SLIDE_LIMITS[0] | JOINT_SLIDE_LIMITS[1],
            &[(ROLE_SLIDE_LIMITS[0], 38.1), (ROLE_SLIDE_LIMITS[1], -38.1)],
        );
        assert_eq!(joint_limits(&slide, false, 0.0), Some(Ok([-38.1, 38.1])));
        assert!(matches!(joint_limits(&slide, false, 40.0), Some(Err(_))));
    }

    #[test]
    fn without_an_answer_nothing_is_proved_and_nothing_written() {
        let (json, mut outcome) = made();
        prove_at_open(&json, &mut outcome, Err("killed".into()));
        assert!(outcome.joints.is_empty() && outcome.written.is_empty());
        assert_eq!(outcome.left.len(), 3);
        assert!(outcome
            .left
            .iter()
            .filter(|(_, l)| l.code == REFUSED)
            .all(|(_, l)| l.reason.contains("not proved to hold") && l.reason.contains("killed")));
    }
}
