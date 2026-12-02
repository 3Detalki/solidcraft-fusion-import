//! `autodesk2sc ASSEMBLY.iam --constraints [--check]`: the constraints of an assembly as JSON
//! (docs/inventor/MAPPING.md "Assemblies: constraints"). A reader's output: nothing is written into
//! a design. With `--check` each side is looked up by its name in the stored solid of its
//! part and the constraint is measured on the sides as the occurrences place them.

use std::collections::HashMap;
use std::rc::Rc;

use inventor_core::assembly::Kind as FileKind;
use inventor_core::brep;
use inventor_core::constraints::{
    self, Constraint, Entity, FaceName, Geometry, Of, RefCurve, Side, Unit,
};
use inventor_core::finder::{Disk, Folder, Outcome, Report};
use inventor_core::occurrences::{self, Occurrence, Placed, Placement};
use serde_json::{json, Value};

use crate::{pretty, Args};

fn num(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn v3(v: [f64; 3]) -> Value {
    json!([num(v[0]), num(v[1]), num(v[2])])
}

fn geometry(g: &Geometry) -> Value {
    match g {
        Geometry::Plane { origin, normal } => {
            json!({ "kind": "plane", "origin_mm": v3(*origin), "normal": v3(*normal) })
        }
        Geometry::Line { point, direction } => {
            json!({ "kind": "line", "point_mm": v3(*point), "direction": v3(*direction) })
        }
        Geometry::Direction(d) => json!({ "kind": "direction", "direction": v3(*d) }),
        Geometry::Point(p) => json!({ "kind": "point", "point_mm": v3(*p) }),
        Geometry::Circle {
            centre,
            normal,
            radius,
        } => {
            json!({ "kind": "circle", "centre_mm": v3(*centre), "normal": v3(*normal), "radius_mm": radius })
        }
        Geometry::Cylinder {
            point,
            axis,
            radius,
        } => {
            json!({ "kind": "cylinder", "point_mm": v3(*point), "axis": v3(*axis), "radius_mm": radius })
        }
        Geometry::Frame(f) => {
            let column = |j: usize| v3([f.rotation[0][j], f.rotation[1][j], f.rotation[2][j]]);
            json!({ "kind": "frame", "origin_mm": v3(f.translation), "x": column(0), "y": column(1), "z": column(2) })
        }
        Geometry::Curves { id, curves } => {
            let curve = |c: &RefCurve| match c {
                RefCurve::Point(p) => json!({ "kind": "point", "point_mm": v3(*p) }),
                RefCurve::Segment { start, vector } => {
                    json!({ "kind": "segment", "start_mm": v3(*start), "vector_mm": v3(*vector) })
                }
                RefCurve::Circle {
                    centre,
                    normal,
                    radius,
                    from,
                    to,
                } => {
                    json!({ "kind": "circle", "centre_mm": v3(*centre), "normal": v3(*normal), "radius_mm": radius, "from_rad": from, "to_rad": to })
                }
                RefCurve::Other(what) => json!({ "kind": what, "decoded": false }),
            };
            json!({ "kind": "curves", "id": id.iter().map(|b| format!("{b:02x}")).collect::<String>(), "curves": curves.iter().map(curve).collect::<Vec<_>>() })
        }
        Geometry::Other(what) => json!({ "kind": what, "decoded": false }),
    }
}

fn face_name(name: &FaceName) -> Value {
    let pairs = |m: &[(i32, i32)]| m.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>();
    match name {
        FaceName::Generated {
            sweep,
            makers,
            entity,
            second,
            kind,
        } => {
            json!({ "name": if *sweep { "sweep generated" } else { "generated" }, "makers": pairs(makers), "sketch_entity": entity, "second": second, "kind": kind })
        }
        FaceName::Shell { makers, key, a, b } => {
            json!({ "name": "shell", "makers": pairs(makers), "key": key, "numbers": [a, b] })
        }
        FaceName::Flange { makers, numbers } => {
            json!({ "name": "flange", "makers": pairs(makers), "numbers": numbers })
        }
        FaceName::Imported { makers, numbers } => {
            json!({ "name": "imported", "makers": pairs(makers), "numbers": numbers })
        }
        FaceName::Hole { makers, a, b } => {
            json!({ "name": "hole", "makers": pairs(makers), "numbers": [a, b] })
        }
        FaceName::EdgeBlend { makers, key } => {
            json!({ "name": "edge blend", "makers": pairs(makers), "key": key })
        }
        FaceName::Blend { makers, a, keys } => {
            json!({ "name": "blend", "makers": pairs(makers), "a": a, "keys": keys })
        }
        FaceName::Other(type_id) => json!({ "name": "not decoded", "entry": type_id }),
    }
}

fn entity(e: &Entity) -> Value {
    let of = |of: &Of| match of {
        Of::Face => json!("surface"),
        Of::AxisOfFace => json!("axis"),
        Of::DirectionOfFace | Of::DirectionOfEdge => json!("direction"),
        Of::Edge => json!("curve"),
        Of::PointOnEdge(share) => json!({ "point_at": share }),
    };
    match e {
        Entity::Face { of: what, name } => {
            json!({ "kind": "face", "of": of(what), "face": face_name(name) })
        }
        Entity::Edge { of: what, name } => {
            let mut out = json!({ "kind": "edge", "of": of(what), "between": name.faces.iter().map(face_name).collect::<Vec<_>>() });
            if let Some((makers, sketch_entity, kind)) = &name.swept {
                out["swept"] = json!({ "makers": makers.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(), "sketch_entity": sketch_entity, "kind": kind });
            }
            out
        }
        Entity::Work { own, index, what } => {
            json!({ "kind": "work geometry", "what": what, "of_this_assembly": own, "index": index })
        }
        Entity::IMate { name } => json!({ "kind": "imate", "name": name }),
        Entity::Unknown(why) => json!({ "kind": "unknown", "why": why }),
    }
}

/// Where a side's path leads.
struct Leaf {
    placement: Placement,
    names: Vec<Value>,
    /// The document at the end: its path below the root and whether it is a part.
    document: Option<(Vec<String>, bool)>,
    /// Why there is no document that can be read.
    missing: Option<&'static str>,
}

struct Tree<'a> {
    disk: &'a Disk,
    report: &'a Report,
    lists: Vec<Option<Vec<Occurrence>>>,
    parts: HashMap<String, Result<Rc<brep::Named>, String>>,
}

impl Tree<'_> {
    /// Follows the occurrence ids from the opened assembly down, composing the placements.
    fn follow(&self, path: &[u32]) -> Result<Leaf, String> {
        let mut leaf = Leaf {
            placement: Placement::IDENTITY,
            names: Vec::new(),
            document: None,
            missing: None,
        };
        let mut at = Some(0usize);
        for (level, id) in path.iter().enumerate() {
            let a = at.ok_or_else(|| format!("the sub-assembly of level {level} is not read"))?;
            let list = self.lists[a]
                .as_ref()
                .ok_or_else(|| format!("the occurrences of level {level} do not read"))?;
            let o = list
                .iter()
                .find(|o| o.id == *id)
                .ok_or_else(|| format!("no occurrence with id {id}"))?;
            let placement = o
                .placement
                .as_ref()
                .map_err(|why| format!("occurrence {id}: {why}"))?;
            leaf.placement = leaf.placement.then(placement);
            leaf.names.push(json!({ "id": id, "name": o.name }));
            leaf.document = None;
            leaf.missing = Some("occurrence without a document");
            at = None;
            let Placed::Reference(r) = o.placed else {
                continue;
            };
            let listed = &self.report.assemblies[a];
            let found = match listed.outcomes.get(r) {
                Some(Outcome::Found { path, .. }) => Some(path.clone()),
                Some(Outcome::Ambiguous { chosen, .. }) => Some(chosen.clone()),
                _ => None,
            };
            let is_part = listed
                .document
                .as_ref()
                .ok()
                .and_then(|d| d.references.get(r))
                .is_some_and(|r| r.kind == FileKind::Part);
            leaf.missing = if is_part {
                Some("part not found")
            } else {
                Some("sub-assembly not found")
            };
            if let Some(path) = found {
                leaf.document = Some((path, is_part));
                leaf.missing = None;
            }
            at = listed.follows.get(r).copied().flatten();
        }
        Ok(leaf)
    }

    /// The named faces and edges of the part at `path`.
    fn part(&mut self, path: &[String]) -> Result<Rc<brep::Named>, String> {
        let key = path.join("/");
        if let Some(known) = self.parts.get(&key) {
            return known.clone();
        }
        let load = || -> Result<brep::Named, String> {
            let data = self.disk.read(path).ok_or("the part cannot be read")?;
            let file = inventor_core::container::PartFile::open_segments(
                &data,
                None,
                &[inventor_core::SOLID_SEGMENT],
            )
            .map_err(|e| e.to_string())?;
            let nodes = file
                .segment(inventor_core::SOLID_SEGMENT)
                .map_err(|e| e.to_string())?
                .ok_or("no stored solid in the part")?;
            let node = nodes
                .iter()
                .find(|n| n.type_id == brep::SOLID_NODE)
                .ok_or("no solid node in the part")?;
            let parsed = brep::Parsed::of(&node.data).map_err(|b| b.to_string())?;
            Ok(brep::named(&parsed, &node.data))
        };
        let got = load().map(Rc::new);
        self.parts.insert(key, got.clone());
        got
    }
}

/// One side with `--check`: where it stands, and its entity in the part's solid or the
/// class of reason why not.
struct Looked {
    leaf: Result<Leaf, String>,
    /// The side's geometry from the solid, in the part's coordinates.
    solid: Result<Geometry, (&'static str, String)>,
    candidates: usize,
}

fn look(tree: &mut Tree<'_>, side: &Side, check: bool) -> Looked {
    let leaf = tree.follow(&side.path);
    let mut candidates = 0;
    let solid = (|| -> Result<Geometry, (&'static str, String)> {
        if !check {
            return Err(("not asked", String::new()));
        }
        match &side.entity {
            Entity::Work { own: true, .. } => {
                return Err(("geometry of this assembly", String::new()))
            }
            Entity::Work { what, .. } => return Err(("work geometry", what.to_string())),
            Entity::IMate { .. } => return Err(("defined by an iMate", String::new())),
            Entity::Unknown(why) => return Err(("entity not decoded", why.clone())),
            Entity::Face { .. } | Entity::Edge { .. } => {}
        }
        let leaf = leaf
            .as_ref()
            .map_err(|why| ("path not followed", why.clone()))?;
        let (path, is_part) = match (&leaf.document, leaf.missing) {
            (Some(d), _) => d,
            (None, why) => return Err((why.unwrap_or("geometry of this assembly"), String::new())),
        };
        if !is_part {
            return Err(("geometry of a sub-assembly", String::new()));
        }
        let named = tree
            .part(path)
            .map_err(|why| ("stored solid not read", why))?;
        let found = constraints::resolve(&named, side)
            .map_err(|why| ("name not found in the solid", why))?;
        candidates = found.candidates;
        if !found.agrees {
            return Err(("named entity differs from the copy", String::new()));
        }
        Ok(found.geometry)
    })();
    Looked {
        leaf,
        solid,
        candidates,
    }
}

fn residual(c: &Constraint, placed: &[Geometry]) -> Value {
    match constraints::residual(c, placed) {
        Ok(r) => {
            json!({ "rule": r.rule, "length_mm": r.length, "angle_rad": r.angle, "holds": r.holds() })
        }
        Err(why) => json!({ "no_rule": why }),
    }
}

/// `--constraints`: the constraints of the assembly as JSON.
pub fn constraints(args: &Args) -> Result<u8, String> {
    let (root, at, disk, report) = crate::found(args)?;
    let top = &report.assemblies[0];
    let document = top
        .document
        .as_ref()
        .map_err(|why| format!("{}: cannot be read ({why})", args.part.display()))?;
    let data = disk.read(&top.path).ok_or("the file cannot be read")?;
    let file = inventor_core::container::PartFile::open_segments(&data, None, &["AmDcSegment"])
        .map_err(|e| e.to_string())?;
    let dc = file
        .segment("AmDcSegment")
        .map_err(|e| format!("AmDcSegment does not read ({e})"))?
        .ok_or("no design segment (AmDcSegment)")?;
    let read = constraints::read(&dc, document.year);
    drop(dc);
    let lists = report
        .assemblies
        .iter()
        .map(|a| {
            a.document.as_ref().ok()?;
            occurrences::read(&disk.read(&a.path)?)
                .ok()?
                .occurrences
                .ok()
        })
        .collect();
    let mut tree = Tree {
        disk: &disk,
        report: &report,
        lists,
        parts: HashMap::new(),
    };
    let mut by_kind = serde_json::Map::new();
    let count = |map: &mut serde_json::Map<String, Value>, key: &str| {
        let n = map.get(key).and_then(Value::as_u64).unwrap_or(0);
        map.insert(key.to_string(), json!(n + 1));
    };
    let mut checks = serde_json::Map::new();
    let mut out = Vec::new();
    for c in &read.constraints {
        count(&mut by_kind, &c.kind.text());
        let parameter = |p: &constraints::Parameter| {
            let unit = match p.unit {
                Unit::Length => "mm",
                Unit::Angle => "deg",
                Unit::Ratio => "ratio",
                Unit::Unknown => "unknown",
            };
            json!({ "name": p.name, "role": format!("{:#06x}", p.role), "unit": unit, "value": num(p.value) })
        };
        let mut entry = json!({
            "node": c.node,
            "node_type": c.node_type,
            "index": c.index,
            "kind": c.kind.text(),
            "name": c.name,
            "renamed": c.renamed,
            "number": c.number,
            "suppressed": c.suppressed(),
            "flags": format!("{:#x}", c.flags),
            "turned": [c.turned(0), c.turned(1)],
            "opposed_or_undirected": c.flags & constraints::OPPOSED != 0,
            "explicit_reference": c.flags & constraints::EXPLICIT != 0,
            "from_imates": c.flags & constraints::FROM_IMATES != 0,
            "state": [c.state.0, format!("{:#x}", c.state.1)],
            "value": c.parameter(0).map(parameter),
            "limits": { "lower": c.parameter(1).map(parameter), "upper": c.parameter(2).map(parameter) },
            "parameters": c.parameters.iter().map(parameter).collect::<Vec<_>>(),
        });
        if let Some(owner) = &c.owner {
            entry["owner"] = json!(owner);
        }
        if c.kind.is_joint() {
            let limits = |angular: bool| {
                c.joint_limits(angular).map(
                    |l| json!({ "start": num(l.start), "end": num(l.end), "in_use": l.in_use }),
                )
            };
            entry["joint"] = json!({
                "flipped": c.joint_flipped(),
                "status": c.state.0,
                "gap_mm": num(c.joint_gap()),
                "angle_deg": c.role(constraints::ROLE_ANGLE).map(|p| num(p.value)),
                "slide_mm": c.role(constraints::ROLE_SLIDE).map(|p| num(p.value)),
                "limits": { "angle_deg": limits(true), "slide_mm": limits(false) },
            });
        }
        let looked: Vec<Looked> = c
            .sides
            .iter()
            .map(|s| look(&mut tree, s, args.check))
            .collect();
        let mut sides = Vec::new();
        for (s, l) in c.sides.iter().zip(&looked) {
            let mut side = json!({
                "side": s.side_type,
                "path": s.path,
                "geometry": geometry(&s.geometry),
                "entity": entity(&s.entity),
            });
            match &l.leaf {
                Ok(leaf) => {
                    side["occurrences"] = json!(leaf.names);
                    side["document"] = json!(leaf.document.as_ref().map(|d| d.0.join("/")));
                    side["document_kind"] = json!(leaf.document.as_ref().map(|d| if d.1 {
                        "part"
                    } else {
                        "assembly"
                    }));
                }
                Err(why) => side["path_not_followed"] = json!(why),
            }
            if args.check {
                side["in_solid"] = match &l.solid {
                    Ok(g) => {
                        json!({ "found": true, "candidates": l.candidates, "picked_by_copy": l.candidates > 1, "geometry": geometry(g) })
                    }
                    Err((class, why)) => json!({ "found": false, "class": class, "why": why }),
                };
            }
            sides.push(side);
        }
        entry["sides"] = json!(sides);
        if args.check {
            // on the copies, and on the entities of the solids when every side has one
            let place = |from_solid: bool| -> Option<Vec<Geometry>> {
                c.sides
                    .iter()
                    .zip(&looked)
                    .map(|(s, l)| {
                        let leaf = l.leaf.as_ref().ok()?;
                        let g = if from_solid {
                            l.solid.as_ref().ok()?
                        } else {
                            &s.geometry
                        };
                        Some(g.placed(&leaf.placement))
                    })
                    .collect()
            };
            let mut check = json!({});
            check["copies"] = match place(false) {
                Some(placed) => {
                    let mut r = residual(c, &placed);
                    r["placed"] = json!(placed.iter().map(geometry).collect::<Vec<_>>());
                    if let Some(m) = constraints::JointMeasure::of(&placed) {
                        // side 1's frame seen from side 2's
                        r["frames"] = json!({ "at_mm": v3(m.at), "turn_deg": num(m.turn.to_degrees()), "z_deg": num(m.z.to_degrees()) });
                    }
                    r
                }
                None => {
                    json!({ "not_placed": looked.iter().find_map(|l| l.leaf.as_ref().err().cloned()) })
                }
            };
            let class = match place(true) {
                Some(placed) => {
                    check["solid"] = residual(c, &placed);
                    match check["solid"]["holds"].as_bool() {
                        Some(true) => "solid: holds".to_string(),
                        Some(false) => "solid: does not hold".to_string(),
                        None => "solid: no rule".to_string(),
                    }
                }
                None => {
                    let why = looked
                        .iter()
                        .find_map(|l| l.solid.as_ref().err().map(|e| e.0))
                        .unwrap_or("path not followed");
                    check["solid"] = json!({ "not_checked": why });
                    format!("not in a solid: {why}")
                }
            };
            check["class"] = json!(class);
            entry["check"] = check;
            let per_kind = checks.entry(c.kind.text()).or_insert_with(|| json!({}));
            if let Some(map) = per_kind.as_object_mut() {
                count(map, &class);
            }
        }
        out.push(entry);
    }
    let mut totals = json!({ "constraints": read.constraints.len(), "unread": read.unread.len(), "by_kind": by_kind });
    if args.check {
        totals["check"] = Value::Object(checks);
    }
    let result = json!({
        "assembly": at.join("/"),
        "root": root.to_string_lossy(),
        "release": document.year,
        "units": { "length": "mm", "angle": "deg (residuals in radians)", "coordinates": "of the document at the end of each side's path" },
        "constraints": out,
        "unread": read.unread.iter().map(|(node, type_id, why)| json!({ "node": node, "node_type": type_id, "why": why })).collect::<Vec<_>>(),
        "totals": totals,
    });
    use std::io::Write;
    std::io::stdout()
        .write_all(&pretty(&result))
        .map_err(|e| e.to_string())?;
    Ok(0)
}
