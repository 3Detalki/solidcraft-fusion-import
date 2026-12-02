//! The plugin's joints (docs/inventor/MAPPING.md "Assemblies: joints in the plugin"): SolidCraft's
//! `evaluate` lets an importer open and measure a design but not make a joint or list its
//! conflicts, so the joints of an assembly are written as SolidCraft saves them, from the
//! frames the file gives (the same `joint.create` the command line asks for, turned into the
//! saved joint: its origins in the components' coordinates, its values where the parts stand),
//! and proved by opening a stand-in design: each occurrence a joint has a side on is an
//! occurrence of its own holding three small boxes, placed where the design places it, nothing
//! held, the joints as they will be written. Once SolidCraft has solved the joints there
//! (`timeline.roll_to`), a box that is not where the occurrence stands shows a joint that does
//! not hold: every joint with a side on an occurrence that moved is left out.
//!
//! Constraints (mate, flush, insert, ...) need SolidCraft to find the faces they are made on
//! and are not written this way.
//!
//! Nothing here runs SolidCraft: the caller opens the stand-in design
//! (`assembly_check::Host::settle`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::geom::{cross, dot, sub, V3};

/// A rigid motion as the document holds it: the images of x, y, z (rows) and the translation.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Motion {
    rows: [V3; 3],
    at: V3,
}

impl Motion {
    const IDENTITY: Motion = Motion {
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        at: [0.0; 3],
    };

    fn of(transform: &Value) -> Option<Motion> {
        let row = |i: usize| -> Option<V3> {
            Some([
                transform[i][0].as_f64()?,
                transform[i][1].as_f64()?,
                transform[i][2].as_f64()?,
            ])
        };
        Some(Motion {
            rows: [row(0)?, row(1)?, row(2)?],
            at: row(3)?,
        })
    }

    fn direction(&self, v: V3) -> V3 {
        let r = &self.rows;
        [0, 1, 2].map(|j| v[0] * r[0][j] + v[1] * r[1][j] + v[2] * r[2][j])
    }

    fn point(&self, p: V3) -> V3 {
        let d = self.direction(p);
        [d[0] + self.at[0], d[1] + self.at[1], d[2] + self.at[2]]
    }

    /// `self` after `inner`: a point of the inner occurrence's component carried out.
    fn then(&self, inner: &Motion) -> Motion {
        Motion {
            rows: inner.rows.map(|r| self.direction(r)),
            at: self.point(inner.at),
        }
    }

    /// A world direction in the moved coordinates.
    fn direction_back(&self, v: V3) -> V3 {
        self.rows.map(|r| dot(v, r))
    }

    fn point_back(&self, p: V3) -> V3 {
        self.direction_back(sub(p, self.at))
    }

    fn transform(&self) -> Value {
        let r = &self.rows;
        json!([
            [r[0][0], r[0][1], r[0][2], 0.0],
            [r[1][0], r[1][1], r[1][2], 0.0],
            [r[2][0], r[2][1], r[2][2], 0.0],
            [self.at[0], self.at[1], self.at[2], 1.0]
        ])
    }
}

/// The occurrences of a design document: id → (component, transform), and the first
/// occurrence of each component in the document's order.
struct Tree {
    motion: HashMap<u64, Motion>,
    component: HashMap<u64, u64>,
    first: BTreeMap<u64, u64>,
}

impl Tree {
    fn of(json: &Value) -> Tree {
        let mut t = Tree {
            motion: HashMap::new(),
            component: HashMap::new(),
            first: BTreeMap::new(),
        };
        for o in json["occurrences"].as_array().into_iter().flatten() {
            let (Some(id), Some(c)) = (o["id"].as_u64(), o["component"].as_u64()) else {
                continue;
            };
            t.motion
                .insert(id, Motion::of(&o["transform"]).unwrap_or(Motion::IDENTITY));
            t.component.insert(id, c);
            t.first.entry(c).or_insert(id);
        }
        t
    }

    /// The motion of the occurrence at the end of `path` (design ids from the root).
    fn world(&self, path: &[u64]) -> Option<Motion> {
        let mut m = Motion::IDENTITY;
        for id in path {
            m = m.then(self.motion.get(id)?);
        }
        Some(m)
    }

    /// How SolidCraft names an occurrence in a saved side: the outermost occurrence of the
    /// path that is not the first of its component, with the rest of the path `inside`; the
    /// last one alone when every one is a first (WORKING-NOTES "Assemblies: joints").
    fn side(&self, path: &[u64]) -> (u64, Vec<u64>) {
        let leaf = path.last().copied().unwrap_or(0);
        for (k, id) in path.iter().enumerate() {
            let first = self.component.get(id).and_then(|c| self.first.get(c)) == Some(id);
            if !first && k + 1 < path.len() {
                return (*id, path[k + 1..].to_vec());
            }
        }
        (leaf, Vec::new())
    }
}

fn v3(v: &Value) -> Option<V3> {
    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
}

fn num(v: f64) -> Value {
    json!(if v == 0.0 || v.abs() < 1e-15 { 0.0 } else { v })
}

fn point(p: V3) -> Value {
    json!([num(p[0]), num(p[1]), num(p[2])])
}

/// One side of a `joint.create` command: its design path and its frame in world coordinates.
struct Origin {
    path: Vec<u64>,
    at: V3,
    z: V3,
    x: V3,
}

impl Origin {
    fn of(side: &Value) -> Result<Origin, String> {
        let path: Vec<u64> = side["path"]
            .as_array()
            .ok_or("a side without a path")?
            .iter()
            .filter_map(Value::as_u64)
            .collect();
        let (Some(at), Some(z), Some(x)) = (v3(&side["point"]), v3(&side["z"]), v3(&side["x"]))
        else {
            return Err("a side without its frame".into());
        };
        Ok(Origin { path, at, z, x })
    }
}

/// The joint SolidCraft saves for the `joint.create` `command` on the design `json` (without
/// `id` and `name`): each origin in its component's coordinates (`snap` of type point), its
/// occurrence named as SolidCraft names it, and the values that put each part where the design
/// places it: revolute the turn from a's x to b's about a's z, slider the slide along a's z,
/// cylindrical both, planar b's origin in a's plane and the turn, ball the three turns (z, y,
/// z) of b's frame in a's; limits in radians and mm.
pub fn saved(command: &Value, json: &Value) -> Result<Value, String> {
    saved_on(command, &Tree::of(json))
}

fn saved_on(command: &Value, tree: &Tree) -> Result<Value, String> {
    let p = &command["params"];
    let kind = p["type"].as_str().ok_or("no type")?;
    let flip = p["flip"].as_bool().unwrap_or(false);
    let (a, b) = (Origin::of(&p["a"])?, Origin::of(&p["b"])?);
    if a.path == b.path {
        // SolidCraft refuses such a joint when it is asked to make it
        return Err(SAME_OCCURRENCE.into());
    }
    let mut sides = Vec::new();
    for o in [&a, &b] {
        let m = tree
            .world(&o.path)
            .ok_or("a side's occurrence is not in the design")?;
        let (occurrence, inside) = tree.side(&o.path);
        let mut side = json!({ "occurrence": occurrence, "snap": { "type": "point", "point": point(m.point_back(o.at)), "z": point(m.direction_back(o.z)), "x": point(m.direction_back(o.x)) } });
        if !inside.is_empty() {
            side["inside"] = json!(inside);
        }
        sides.push(side);
    }
    // a's axes, and b's turned so that they are a's at the values 0: equal with flip, else
    // z against z and x on x
    let ya = cross(a.z, a.x);
    let (xb, zb) = (b.x, if flip { b.z } else { neg(b.z) });
    let yb = cross(zb, xb);
    let r = |i: V3, j: V3| dot(i, j);
    let rot = [
        [r(a.x, xb), r(a.x, yb), r(a.x, zb)],
        [r(ya, xb), r(ya, yb), r(ya, zb)],
        [r(a.z, xb), r(a.z, yb), r(a.z, zb)],
    ];
    let d = sub(b.at, a.at);
    let at = [dot(d, a.x), dot(d, ya), dot(d, a.z)];
    let turn = rot[1][0].atan2(rot[0][0]);
    let values: Vec<f64> = match kind {
        "rigid" => Vec::new(),
        "revolute" => vec![turn],
        "slider" => vec![at[2]],
        "cylindrical" => vec![turn, at[2]],
        "planar" => vec![at[0], at[1], turn],
        "ball" => {
            let beta = rot[2][2].clamp(-1.0, 1.0).acos();
            // z on z (or against it): only the sum (the difference) of the two z turns is
            // given; SolidCraft halves it (tested: 50° aligned gives 25° and 25°)
            if rot[0][2].hypot(rot[1][2]) < 1e-7 {
                let half = if rot[2][2] > 0.0 {
                    turn / 2.0
                } else {
                    (-rot[1][0]).atan2(-rot[0][0]) / 2.0
                };
                let gamma = if rot[2][2] > 0.0 { half } else { -half };
                vec![half, beta, gamma]
            } else {
                vec![
                    rot[1][2].atan2(rot[0][2]),
                    beta,
                    rot[2][1].atan2(-rot[2][0]),
                ]
            }
        }
        other => return Err(format!("{other}: not a joint written by hand")),
    };
    let angular: &[bool] = match kind {
        "revolute" => &[true],
        "slider" => &[false],
        "cylindrical" => &[true, false],
        "planar" => &[false, false, true],
        "ball" => &[true, true, true],
        _ => &[],
    };
    let given = p["limits"].as_array().cloned().unwrap_or_default();
    let limits: Vec<Value> = angular
        .iter()
        .enumerate()
        .map(|(k, &angle)| {
            match given
                .get(k)
                .and_then(|l| Some([l[0].as_f64()?, l[1].as_f64()?]))
            {
                Some([low, high]) if angle => {
                    json!([num(low.to_radians()), num(high.to_radians())])
                }
                Some([low, high]) => json!([num(low), num(high)]),
                None => Value::Null,
            }
        })
        .collect();
    let f = |key: &str| p[key].as_f64().unwrap_or(0.0);
    let mut joint = json!({
        "kind": kind, "a": sides[0], "b": sides[1],
        "values": values.into_iter().map(num).collect::<Vec<_>>(), "limits": limits,
        "offset": num(f("offset")), "offset_xy": [num(f("offset_x")), num(f("offset_y"))], "angle": num(f("angle").to_radians()),
    });
    if flip {
        joint["flip"] = json!(true);
    }
    Ok(joint)
}

/// Why a joint with both sides on one occurrence is not written (SolidCraft refuses to make it).
pub const SAME_OCCURRENCE: &str =
    "a joint needs two different occurrences: both of its sides are on one";

fn neg(v: V3) -> V3 {
    [-v[0], -v[1], -v[2]]
}

/// The side of each box from its occurrence's first joint origin, mm, and the box's edge.
const SPREAD: f64 = 50.0;
const BOX: f64 = 1.0;
/// How far a box may stand from where the design places it, mm: the joints hold on the
/// file's frames within 1e-4 mm and 1e-6 rad (`constraints::residual`), and SolidCraft moves a
/// part no further than its rule needs.
pub const MOVED_MM: f64 = 1e-3;

/// The stand-in design that proves `joints` (each with the `joint.create` it was made from):
/// one component and occurrence for each occurrence a side is on (by its design path), placed
/// where `json` places it, nothing grounded, no rigid group; three boxes in each. Also where
/// each box's centre must stay: body name → (the index in `joints` of the joints on it, the
/// centre).
pub struct Proof {
    pub design: Value,
    /// body name → (the occurrence's path, the centre where the design places it)
    pub boxes: BTreeMap<String, (Vec<u64>, V3)>,
    /// for each joint, the paths of its two sides
    pub sides: Vec<[Vec<u64>; 2]>,
}

/// The stand-in design for the joints made from `commands` on the design `json`
/// ([`Proof`]); `None` for a command whose sides do not read.
pub fn proof(commands: &[Value], json: &Value) -> Proof {
    let tree = Tree::of(json);
    let mut flat: BTreeMap<Vec<u64>, (u64, Motion, V3)> = BTreeMap::new();
    let mut sides = Vec::new();
    let mut joints = Vec::new();
    let mut next = 1u64;
    for command in commands {
        let p = &command["params"];
        let (Ok(a), Ok(b)) = (Origin::of(&p["a"]), Origin::of(&p["b"])) else {
            sides.push([Vec::new(), Vec::new()]);
            continue;
        };
        for o in [&a, &b] {
            if !flat.contains_key(&o.path) {
                let Some(m) = tree.world(&o.path) else {
                    continue;
                };
                flat.insert(o.path.clone(), (next, m, m.point_back(o.at)));
                next += 1;
            }
        }
        sides.push([a.path.clone(), b.path.clone()]);
        // the same joint on the stand-ins: each its own occurrence, placed in the design's root
        let mut on = command.clone();
        for s in ["a", "b"] {
            let path = Origin::of(&p[s]).map(|o| o.path).unwrap_or_default();
            if let Some((id, _, _)) = flat.get(&path) {
                on["params"][s]["path"] = json!([id]);
                on["params"][s]["occurrence"] = json!(id);
            }
        }
        joints.push(on);
    }
    let mut components = Vec::new();
    let mut occurrences = Vec::new();
    let mut features = Vec::new();
    let mut boxes = BTreeMap::new();
    let mut fid = next + flat.len() as u64 + 1;
    for (path, (id, m, origin)) in &flat {
        let component = id + next;
        components.push(json!({ "id": component, "name": format!("c{id}"), "parent": 0 }));
        occurrences.push(json!({ "id": id, "component": component, "parent": 0, "name": format!("o{id}"), "transform": m.transform(), "grounded": false }));
        for (k, shift) in [[0.0, 0.0, 0.0], [SPREAD, 0.0, 0.0], [0.0, SPREAD, 0.0]]
            .iter()
            .enumerate()
        {
            let centre = [
                origin[0] + shift[0],
                origin[1] + shift[1],
                origin[2] + shift[2],
            ];
            let corner = centre.map(|c| c - BOX / 2.0);
            let name = format!("o{id}_{k}");
            features.push(json!({ "type": "box", "id": fid, "name": name, "body_names": [name], "corner": point(corner), "length": "1", "width": "1", "height": "1", "operation": "new_body", "component": component }));
            fid += 1;
            boxes.insert(name, (path.clone(), m.point(centre)));
        }
    }
    let flat_tree = Tree {
        motion: flat.values().map(|(id, m, _)| (*id, *m)).collect(),
        component: flat.values().map(|(id, _, _)| (*id, id + next)).collect(),
        first: flat.values().map(|(id, _, _)| (id + next, *id)).collect(),
    };
    let saved: Vec<Value> = joints
        .iter()
        .filter_map(|c| saved_on(c, &flat_tree).ok())
        .map(|mut j| {
            j["id"] = json!(fid);
            j["name"] = json!(format!("j{fid}"));
            fid += 1;
            j
        })
        .collect();
    let design = json!({ "format": crate::document::FORMAT, "name": "joints", "units": "mm", "params": [], "features": features, "components": components, "occurrences": occurrences, "assembly": { "joints": saved } });
    Proof {
        design,
        boxes,
        sides,
    }
}

/// The joints of `proof` that SolidCraft leaves where the design places their parts, from
/// `inspect.measure`'s answer on the stand-in design after its joints are solved: `Ok` with,
/// for each joint, whether it holds; `Err` when the answer does not say for every box.
pub fn held(proof: &Proof, measured: &Value) -> Result<Vec<bool>, String> {
    let bodies: HashMap<&str, V3> = measured["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some((b["name"].as_str()?, v3(&b["center_of_mass"])?)))
        .collect();
    let mut moved: BTreeSet<&[u64]> = BTreeSet::new();
    for (name, (path, want)) in &proof.boxes {
        let got = bodies
            .get(name.as_str())
            .ok_or_else(|| format!("SolidCraft did not measure the stand-in body {name}"))?;
        let off = sub(*got, *want);
        if dot(off, off).sqrt() > MOVED_MM {
            moved.insert(path.as_slice());
        }
    }
    Ok(proof
        .sides
        .iter()
        .map(|[a, b]| {
            !a.is_empty()
                && !b.is_empty()
                && !moved.contains(a.as_slice())
                && !moved.contains(b.as_slice())
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Value {
        let t = |x: f64, y: f64, z: f64| {
            json!([
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [x, y, z, 1.0]
            ])
        };
        // top:1 > S:1, S:2 (component 3) > bar (component 4)
        json!({ "occurrences": [
            { "id": 6, "component": 2, "parent": 0, "transform": t(0.0, 0.0, 0.0) },
            { "id": 7, "component": 4, "parent": 2, "transform": t(0.0, 0.0, 0.0) },
            { "id": 8, "component": 3, "parent": 2, "transform": t(0.0, 1000.0, 0.0) },
            { "id": 9, "component": 3, "parent": 2, "transform": t(0.0, 2000.0, 0.0) },
            { "id": 12, "component": 4, "parent": 3, "transform": t(0.0, 0.0, 100.0) } ] })
    }

    #[test]
    fn a_side_is_named_as_solidcraft_saves_it() {
        let tree = Tree::of(&design());
        assert_eq!(tree.side(&[6, 7]), (7, vec![]));
        assert_eq!(tree.side(&[6, 8, 12]), (12, vec![]));
        assert_eq!(tree.side(&[6, 9, 12]), (9, vec![12]));
    }

    #[test]
    fn the_values_are_where_the_parts_stand() {
        // b's frame 30 degrees about a's z, 7 mm along it, z against z (no flip)
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let cmd = |kind: &str| {
            json!({ "params": { "type": kind,
                "a": { "path": [6, 7], "point": [0.0, 0.0, 0.0], "z": [0.0, 0.0, 1.0], "x": [1.0, 0.0, 0.0] },
                "b": { "path": [6, 9, 12], "point": [0.0, 0.0, 7.0], "z": [0.0, 0.0, -1.0], "x": [c, s, 0.0] },
                "limits": [[-10.0, 90.0], [0.0, 20.0]] } })
        };
        let j = saved(&cmd("cylindrical"), &design()).unwrap();
        let v: Vec<f64> = j["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert!(
            (v[0] - 30f64.to_radians()).abs() < 1e-12 && (v[1] - 7.0).abs() < 1e-12,
            "{v:?}"
        );
        assert_eq!(
            (j["b"]["occurrence"].as_u64(), j["b"]["inside"][0].as_u64()),
            (Some(9), Some(12))
        );
        // b's origin in its component: the occurrence stands at (0, 2000, 100)
        assert_eq!(j["b"]["snap"]["point"], json!([0.0, -2000.0, -93.0]));
        assert!((j["limits"][0][1].as_f64().unwrap() - 90f64.to_radians()).abs() < 1e-12);
        assert_eq!(j["limits"][1], json!([0.0, 20.0]));
        assert!(j.get("flip").is_none());
    }

    #[test]
    fn a_ball_turns_as_solidcraft_counts() {
        // SolidCraft saved (-70, 35, 90) degrees for b's frame turned 35 about x, then 20 about z
        let (a, b) = (20f64.to_radians(), 35f64.to_radians());
        let rz = |v: V3| {
            [
                a.cos() * v[0] - a.sin() * v[1],
                a.sin() * v[0] + a.cos() * v[1],
                v[2],
            ]
        };
        let rx = |v: V3| {
            [
                v[0],
                b.cos() * v[1] - b.sin() * v[2],
                b.sin() * v[1] + b.cos() * v[2],
            ]
        };
        let (x, z) = (rz(rx([1.0, 0.0, 0.0])), rz(rx([0.0, 0.0, 1.0])));
        let cmd = json!({ "params": { "type": "ball", "flip": true,
            "a": { "path": [6, 7], "point": [0.0, 0.0, 0.0], "z": [0.0, 0.0, 1.0], "x": [1.0, 0.0, 0.0] },
            "b": { "path": [6, 9, 12], "point": [0.0, 0.0, 0.0], "z": z, "x": x } } });
        let j = saved(&cmd, &design()).unwrap();
        let v: Vec<f64> = j["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap().to_degrees())
            .collect();
        // both sides on one occurrence: SolidCraft refuses it
        let mut same = cmd.clone();
        same["params"]["b"]["path"] = json!([6, 7]);
        assert_eq!(saved(&same, &design()).unwrap_err(), SAME_OCCURRENCE);
        for (got, want) in v.iter().zip([-70.0, 35.0, 90.0]) {
            assert!((got - want).abs() < 1e-9, "{v:?}");
        }
    }

    #[test]
    fn a_box_that_moved_leaves_its_joints_out() {
        let cmd = json!({ "params": { "type": "rigid", "flip": true,
            "a": { "path": [6, 7], "point": [0.0, 0.0, 0.0], "z": [0.0, 0.0, 1.0], "x": [1.0, 0.0, 0.0] },
            "b": { "path": [6, 8, 12], "point": [0.0, 1000.0, 100.0], "z": [0.0, 0.0, 1.0], "x": [1.0, 0.0, 0.0] } } });
        let p = proof(&[cmd], &design());
        assert_eq!(p.boxes.len(), 6);
        assert_eq!(p.design["assembly"]["joints"].as_array().unwrap().len(), 1);
        let mut bodies: Vec<Value> = p
            .boxes
            .iter()
            .map(|(n, (_, c))| json!({ "name": n, "center_of_mass": c }))
            .collect();
        assert_eq!(held(&p, &json!({ "bodies": bodies })).unwrap(), vec![true]);
        bodies[4]["center_of_mass"][2] =
            json!(bodies[4]["center_of_mass"][2].as_f64().unwrap() + 0.01);
        assert_eq!(held(&p, &json!({ "bodies": bodies })).unwrap(), vec![false]);
        bodies.pop();
        assert!(held(&p, &json!({ "bodies": bodies })).is_err());
    }
}
