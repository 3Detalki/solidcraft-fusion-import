//! The SolidCraft design file (`document.json`) of a design made of components, exact solids
//! and placed occurrences, as every system writes it.
//!
//! Two layers. The builders ([`document`], [`component`], [`import_feature`], [`occurrence`],
//! [`rigid_group`], [`transform`], [`orthonormal`], [`step_file`]) each write one piece the way
//! SolidCraft reads it; a system whose design holds more than solids (Inventor: histories,
//! changed solids, work geometry) puts them together itself. [`write`] is the whole design for
//! a system that has nothing but a tree of components, their solids as STEP text and their
//! occurrences.

use serde_json::{json, Map, Value};

/// The format of the design document written.
pub const FORMAT: &str = "solidcraft/77";

/// The `transform` of an occurrence placed where its component was drawn.
pub const IDENTITY: [[f64; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// The most placements SolidCraft 0.46.2 walks in a design (`MAX_PLACEMENTS` of its occurrence
/// tree: the design's root, the top occurrence and every occurrence where it stands, through
/// every placement of its sub-assembly). Past it the walk stops and the bodies further on are
/// not in the design, without a word (WORKING-NOTES "At most 100000 placements").
pub const MOST_PLACEMENTS: usize = 100_000;

/// The report's code of the occurrences left out for [`MOST_PLACEMENTS`].
pub const OVER_PLACEMENTS: &str = "occurrence-over-placements";

/// The largest design file SolidCraft opens by default (0.49.1: "the limit for design files is
/// 256 MB", Preferences > General > Largest file to open, or `--max-file-size`), bytes: a
/// design written beyond it is named ([`over_open_limit`]).
pub const OPEN_LIMIT_BYTES: usize = 256 << 20;

/// The report's code of a design written beyond [`OPEN_LIMIT_BYTES`].
pub const OVER_OPEN_LIMIT: &str = "design-over-open-limit";

/// What the item of a design of `bytes` says that SolidCraft does not open with its default
/// limit for design files (the STEP text of its solids is written into it, once each), or
/// none.
pub fn over_open_limit(bytes: usize) -> Option<String> {
    (bytes > OPEN_LIMIT_BYTES).then(|| {
        format!(
            "the design is {} MB, mostly the STEP text of its parts' solids; SolidCraft opens design files up to {} MB unless that limit is raised (Preferences > General > Largest file to open, or solidcraft-cli --max-file-size)",
            bytes >> 20,
            OPEN_LIMIT_BYTES >> 20
        )
    })
}

/// How far the rotation of an occurrence given to [`write`] may be from unit length and from
/// square before the occurrence is left out; nearer ones are made exact ([`orthonormal`]).
pub const RIGID: f64 = 1e-6;

/// SolidCraft's name for a first component made without one.
pub const UNNAMED_COMPONENT: &str = "Component1";

/// The name SolidCraft holds for a component made as `name`, or `None` when it holds its own
/// ([`UNNAMED_COMPONENT`]): `component.create` and `file.insert_step` drop leading and
/// trailing white space (Unicode's, a no-break space included) and keep everything else; a
/// name of white space only is none.
pub fn held_name(name: &str) -> Option<&str> {
    let held = name.trim();
    (!held.is_empty()).then_some(held)
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The design `name` in mm with its lists. The lists are moved in: `json!` would copy them,
/// the STEP texts of all solids with them.
pub fn document(
    name: &str,
    params: Vec<Value>,
    features: Vec<Value>,
    components: Vec<Value>,
    occurrences: Vec<Value>,
) -> Value {
    let mut json = json!({ "format": FORMAT, "name": name, "units": "mm" });
    json["params"] = Value::Array(params);
    json["features"] = Value::Array(features);
    json["components"] = Value::Array(components);
    json["occurrences"] = Value::Array(occurrences);
    json
}

/// A design that holds nothing but the body given as STEP text (`step`), named `name`: to
/// have SolidCraft measure a stored solid.
pub fn body_only(step: &str, name: &str) -> Value {
    json!({ "format": FORMAT, "name": name, "units": "mm", "params": [],
            "features": [{ "type": "import", "id": 1, "name": name, "file": format!("{name}.step"), "step": step }] })
}

/// A component `{id, name, parent}` (`parent` 0: the design's own) with its properties:
/// SolidCraft's own fields (`part_number`, `description`, `revision`, `material`) in
/// `metadata`, the free ones (under the key `properties`) in `properties`, each left out when
/// empty.
pub fn component(id: u64, name: &str, parent: u64, properties: &Map<String, Value>) -> Value {
    let mut component = object(json!({ "id": id, "name": name, "parent": parent }));
    let fields: Map<String, Value> = properties
        .iter()
        .filter(|(k, _)| *k != "properties")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if !fields.is_empty() {
        component.insert("metadata".into(), Value::Object(fields));
    }
    if let Some(free) = properties
        .get("properties")
        .filter(|p| p.as_object().is_some_and(|p| !p.is_empty()))
    {
        component.insert("properties".into(), free.clone());
    }
    Value::Object(component)
}

/// An exact solid: the import feature `name` of `component` that holds the STEP text `step`,
/// which SolidCraft shows as coming from the file `file` ([`step_file`]). The text is moved
/// in, not copied.
pub fn import_feature(
    id: impl Into<Value>,
    name: &str,
    file: &str,
    step: String,
    component: impl Into<Value>,
) -> Value {
    let mut feature = Map::new();
    feature.insert("type".into(), json!("import"));
    feature.insert("id".into(), id.into());
    feature.insert("name".into(), json!(name));
    feature.insert("file".into(), json!(file));
    feature.insert("step".into(), Value::String(step));
    feature.insert("component".into(), component.into());
    Value::Object(feature)
}

/// `name` as the stem of a file's name: what no file name may hold is `_`.
pub fn file_stem(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || ch.is_control()
            {
                '_'
            } else {
                ch
            }
        })
        .collect()
}

/// The file name of an import feature: `STEM.step`, or `STEM (2).step`, `STEM (3).step`, ...
/// while a name in `taken` is the same, whatever the case. The name is added to `taken`.
pub fn step_file(stem: &str, taken: &mut Vec<String>) -> String {
    let mut file = format!("{stem}.step");
    let mut n = 1;
    while taken.iter().any(|f| f.eq_ignore_ascii_case(&file)) {
        n += 1;
        file = format!("{stem} ({n}).step");
    }
    taken.push(file.clone());
    file
}

/// An occurrence of `component` placed by `transform` ([`transform`]) in the component
/// `parent` (0: the design, for the top occurrence).
pub fn occurrence(
    id: u64,
    component: impl Into<Value>,
    parent: impl Into<Value>,
    name: &str,
    transform: [[f64; 4]; 4],
    grounded: bool,
) -> Value {
    let mut occurrence = Map::new();
    occurrence.insert("id".into(), json!(id));
    occurrence.insert("component".into(), component.into());
    occurrence.insert("parent".into(), parent.into());
    occurrence.insert("name".into(), json!(name));
    occurrence.insert("transform".into(), json!(transform));
    occurrence.insert("grounded".into(), json!(grounded));
    Value::Object(occurrence)
}

/// The design's `assembly` with one rigid group `name` in `component` that holds the
/// occurrences `members` where they stand.
pub fn rigid_group(id: u64, name: &str, component: impl Into<Value>, members: Vec<u64>) -> Value {
    let mut group = Map::new();
    group.insert("id".into(), json!(id));
    group.insert("name".into(), json!(name));
    group.insert("component".into(), component.into());
    group.insert("members".into(), json!(members));
    json!({ "rigid_groups": [Value::Object(group)] })
}

/// SolidCraft's `transform` of a placement (WORKING-NOTES "Assemblies"): four rows, the
/// images of x, y and z and the translation, in mm, i.e. the transpose of the row-major
/// matrix `rotation` (`transform[j][i] = rotation[i][j]`, `transform[3][i] =
/// translation[i]`). A point `p` of the placed component (a column vector) stands at
/// `rotation · p + translation`.
pub fn transform(rotation: &[[f64; 3]; 3], translation: &[f64; 3]) -> [[f64; 4]; 4] {
    let r = rotation;
    let t = translation;
    let z = |v: f64| if v == 0.0 { 0.0 } else { v };
    [
        [z(r[0][0]), z(r[1][0]), z(r[2][0]), 0.0],
        [z(r[0][1]), z(r[1][1]), z(r[2][1]), 0.0],
        [z(r[0][2]), z(r[1][2]), z(r[2][2]), 0.0],
        [z(t[0]), z(t[1]), z(t[2]), 1.0],
    ]
}

/// `rotation` made exactly orthonormal (Gram–Schmidt on its rows, the third the cross product
/// of the first two): SolidCraft refuses a design whose transform is off by more than about
/// 1e-7 ("not placed by a rigid motion"). Not for a mirror image: it would come out a
/// rotation.
pub fn orthonormal(rotation: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let n = |v: [f64; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let x = n(rotation[0]);
    let d = dot(rotation[1], x);
    let y = n([
        rotation[1][0] - d * x[0],
        rotation[1][1] - d * x[1],
        rotation[1][2] - d * x[2],
    ]);
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    [x, y, z]
}

/// Something [`write`] did not carry over.
#[derive(Debug, Clone, PartialEq)]
pub struct Loss {
    /// `info`, `degraded` or `dropped`.
    pub severity: &'static str,
    pub subject: String,
    pub message: String,
    pub code: &'static str,
    /// How many occurrences or components the item is about.
    pub count: usize,
}

/// An exact solid of a component: its STEP text, an import feature named `name`.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    pub name: String,
    pub step: String,
}

/// A component of a [`Tree`] with the solids it holds itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub name: String,
    pub solids: Vec<Solid>,
}

/// An occurrence of a [`Tree`]: the component `component` placed in the component `within`
/// (both entries of [`Tree::components`]). `transform` is the 4×4 matrix by rows, in mm: a
/// point `p` of the placed component (a column vector) stands in `within` at `transform · p`,
/// so the translation is the last column and the last row is 0 0 0 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub component: usize,
    pub within: usize,
    pub name: String,
    pub transform: [[f64; 4]; 4],
}

/// `looks` (component id, colour, the appearance's name) written into `document` as the
/// appearances of those components (`appearances.components`, keyed by the component's id:
/// SolidCraft saves a component's appearance so), one per component: the first given wins. An
/// appearance the document holds for such a component is replaced. The import option
/// `status_colors` of every system (docs/inventor/MAPPING.md "Colours by import result").
pub fn color_components(document: &mut Value, looks: &[(u64, [u8; 3], &str)]) {
    if looks.is_empty() {
        return;
    }
    if !document["appearances"].is_object() {
        document["appearances"] = json!({});
    }
    if !document["appearances"]["components"].is_object() {
        document["appearances"]["components"] = Value::Object(Map::new());
    }
    let components = document["appearances"]["components"]
        .as_object_mut()
        .expect("an object, made above");
    for (i, (id, color, name)) in looks.iter().enumerate() {
        if looks[..i].iter().any(|(before, _, _)| before == id) {
            continue;
        }
        components.insert(
            id.to_string(),
            json!({ "color": color, "name": name, "opacity": 1.0 }),
        );
    }
}

/// A design as plain data: the first component is the design itself (its name is the
/// design's), every other one is in the design where occurrences place it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tree {
    pub components: Vec<Component>,
    pub occurrences: Vec<Occurrence>,
}

/// What [`write`] gives.
#[derive(Debug, Clone)]
pub struct Written {
    /// The design document.
    pub json: Value,
    /// What was left out, each kind once.
    pub losses: Vec<Loss>,
    /// Per component its id; `None`: no occurrence places it, it is not in the design.
    pub component_ids: Vec<Option<u64>>,
    /// Per component and solid the id of its import feature and the feature's file name.
    pub solids: Vec<Vec<Option<(u64, String)>>>,
    /// The occurrence of the design's own component (`NAME:1`, grounded, not in the group).
    pub top_occurrence: Option<u64>,
    /// Per occurrence its id; `None`: left out.
    pub occurrence_ids: Vec<Option<u64>>,
    /// The id of the rigid group that holds every placed occurrence; `None` without one.
    pub rigid_group: Option<u64>,
}

/// The rotation by rows and the translation of an occurrence's matrix, or why it is not a
/// rigid motion.
fn rigid_motion(m: &[[f64; 4]; 4]) -> Result<([[f64; 3]; 3], [f64; 3]), &'static str> {
    if m.iter().flatten().any(|v| !v.is_finite()) {
        return Err("a number of its transform is not finite");
    }
    if m[3] != [0.0, 0.0, 0.0, 1.0] {
        return Err("the last row of its transform is not 0 0 0 1");
    }
    let r: [[f64; 3]; 3] = std::array::from_fn(|i| [m[i][0], m[i][1], m[i][2]]);
    let t = [m[0][3], m[1][3], m[2][3]];
    let mut off = 0.0f64;
    for i in 0..3 {
        for j in 0..3 {
            let d = r[i][0] * r[j][0] + r[i][1] * r[j][1] + r[i][2] * r[j][2];
            off = off.max((d - if i == j { 1.0 } else { 0.0 }).abs());
        }
    }
    if off > RIGID {
        return Err("its transform scales or shears");
    }
    let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
        - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
        + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
    if det < 0.0 {
        return Err("its transform mirrors");
    }
    Ok((orthonormal(&r), t))
}

/// The design of `tree`: each component that an occurrence places, with its solids as import
/// features; the design's own component placed once, grounded (`NAME:1`); every occurrence
/// where its transform has it, all of them held by one rigid group in the design's component
/// (owner: every part stays fixed). The ids are the features', then the components', the
/// occurrences' and the group's, each list in the tree's order. The STEP texts are moved into
/// the document.
///
/// Left out, each kind a loss item with the names: an occurrence that names no component, one
/// whose transform is not a rigid motion (SolidCraft refuses a transform that scales, shears or
/// mirrors), one that places a component inside itself, those of the design's own component
/// that no longer fit into [`MOST_PLACEMENTS`] (in the tree's order, each with everything
/// below it), and with them every component that nothing places any more.
pub fn write(tree: Tree) -> Written {
    let Tree {
        mut components,
        occurrences,
    } = tree;
    let (nc, no) = (components.len(), occurrences.len());
    let top = components
        .first()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    // why an occurrence is left out for what it is itself, and its motion when it is not
    let mut left: Vec<Option<(&'static str, String)>> = vec![None; no];
    let mut motions: Vec<Option<([[f64; 3]; 3], [f64; 3])>> = vec![None; no];
    for (k, o) in occurrences.iter().enumerate() {
        if o.component >= nc || o.within >= nc {
            left[k] = Some((
                "occurrence-no-component",
                "occurrences that name a component the design does not have are not placed".into(),
            ));
            continue;
        }
        match rigid_motion(&o.transform) {
            Ok(m) => motions[k] = Some(m),
            Err(why) => {
                left[k] = Some((
                    "occurrence-not-rigid",
                    format!("occurrences that are not placed by a rigid motion are not placed ({why}): SolidCraft refuses such a transform"),
                ))
            }
        }
    }
    // the occurrences of each component, walked down from the design's own: one that leads
    // back to a component the walk is inside of is left out; `size` is the placements below
    // a component
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); nc];
    for (k, o) in occurrences.iter().enumerate() {
        if left[k].is_none() {
            inside[o.within].push(k);
        }
    }
    let mut state = vec![0u8; nc];
    let mut size = vec![0usize; nc];
    let mut stack: Vec<(usize, usize)> = Vec::new();
    if nc > 0 {
        state[0] = 1;
        stack.push((0, 0));
    }
    while let Some(&(c, at)) = stack.last() {
        let Some(&k) = inside[c].get(at) else {
            state[c] = 2;
            size[c] = inside[c]
                .iter()
                .filter(|&&k| left[k].is_none())
                .fold(0usize, |n, &k| {
                    n.saturating_add(1)
                        .saturating_add(size[occurrences[k].component])
                });
            stack.pop();
            continue;
        };
        if let Some(top) = stack.last_mut() {
            top.1 += 1;
        }
        let below = occurrences[k].component;
        match state[below] {
            0 => {
                state[below] = 1;
                stack.push((below, 0));
            }
            1 => {
                left[k] = Some((
                    "occurrence-inside-itself",
                    "occurrences that place a component inside itself are not placed".into(),
                ))
            }
            _ => {}
        }
    }
    // SolidCraft's limit on placements: the design's root, the top occurrence and every
    // occurrence where it stands
    let wanted = size.first().copied().unwrap_or(0).saturating_add(2);
    if wanted > MOST_PLACEMENTS {
        let mut used = 2usize;
        for &k in &inside[0] {
            if left[k].is_some() {
                continue;
            }
            let brings = 1usize.saturating_add(size[occurrences[k].component]);
            if used.saturating_add(brings) <= MOST_PLACEMENTS {
                used += brings;
            } else {
                left[k] = Some((
                    OVER_PLACEMENTS,
                    format!("SolidCraft shows at most {MOST_PLACEMENTS} placements of a design (every occurrence where it stands, those inside placed components counted) and leaves the rest out without a word; this design has {wanted}, so the occurrences of {top} that no longer fit, in the design's order, are left out whole"),
                ));
            }
        }
    }
    // what is still placed: the components reached from the design's own, each inside the
    // component of the first occurrence that places it
    let mut parent: Vec<Option<usize>> = vec![None; nc];
    let mut reached = vec![false; nc];
    let mut queue = Vec::new();
    if nc > 0 {
        reached[0] = true;
        queue.push(0);
    }
    while let Some(c) = queue.pop() {
        for &k in &inside[c] {
            let below = occurrences[k].component;
            if left[k].is_none() && !reached[below] {
                reached[below] = true;
                queue.push(below);
            }
        }
    }
    for (k, o) in occurrences.iter().enumerate() {
        if left[k].is_none() && reached[o.within] && parent[o.component].is_none() {
            parent[o.component] = Some(o.within);
        }
    }
    // the ids: the features, the components, the occurrences, the group
    let mut next = 1u64;
    let mut take = || {
        next += 1;
        next - 1
    };
    let mut solids: Vec<Vec<Option<(u64, String)>>> = components
        .iter()
        .enumerate()
        .map(|(c, x)| {
            x.solids
                .iter()
                .map(|_| reached[c].then(|| (take(), String::new())))
                .collect()
        })
        .collect();
    let component_ids: Vec<Option<u64>> = reached.iter().map(|r| r.then(&mut take)).collect();
    let mut features = Vec::new();
    let mut listed = Vec::new();
    let mut files_taken = Vec::new();
    for (c, x) in components.iter_mut().enumerate() {
        let Some(id) = component_ids[c] else { continue };
        let above = parent[c].and_then(|p| component_ids[p]).unwrap_or(0);
        listed.push(component(id, &x.name, above, &Map::new()));
        for (s, solid) in x.solids.iter_mut().enumerate() {
            let Some((feature, file)) = solids[c][s].as_mut() else {
                continue;
            };
            *file = step_file(&file_stem(&solid.name), &mut files_taken);
            features.push(import_feature(
                *feature,
                &solid.name,
                file,
                std::mem::take(&mut solid.step),
                id,
            ));
        }
    }
    let mut occs = Vec::new();
    let mut members = Vec::new();
    let mut top_occurrence = None;
    if let Some(Some(root)) = component_ids.first() {
        let id = take();
        top_occurrence = Some(id);
        occs.push(occurrence(
            id,
            *root,
            0,
            &format!("{top}:1"),
            IDENTITY,
            true,
        ));
    }
    let mut occurrence_ids: Vec<Option<u64>> = vec![None; no];
    for (k, o) in occurrences.iter().enumerate() {
        let (None, Some((rotation, translation))) = (&left[k], &motions[k]) else {
            continue;
        };
        let (Some(component), Some(within)) = (component_ids[o.component], component_ids[o.within])
        else {
            continue;
        };
        let id = take();
        occs.push(occurrence(
            id,
            component,
            within,
            &o.name,
            transform(rotation, translation),
            false,
        ));
        members.push(id);
        occurrence_ids[k] = Some(id);
    }
    let mut json = document(&top, Vec::new(), features, listed, occs);
    let mut group = None;
    if !members.is_empty() {
        let id = take();
        group = Some(id);
        json["assembly"] = rigid_group(id, &top, component_ids.first().copied().flatten(), members);
    }
    // the loss items: the occurrences left out by reason, then what went with them
    let mut losses: Vec<Loss> = Vec::new();
    let named = |names: &[&str]| {
        let more = if names.len() > 5 {
            format!(", and {} more", names.len() - 5)
        } else {
            String::new()
        };
        format!("{}{more}", names[..names.len().min(5)].join(", "))
    };
    let mut reasons: Vec<(&'static str, &str, Vec<&str>)> = Vec::new();
    for (k, o) in occurrences.iter().enumerate() {
        let Some((code, message)) = &left[k] else {
            continue;
        };
        match reasons.iter_mut().find(|r| r.0 == *code && r.1 == message) {
            Some(r) => r.2.push(&o.name),
            None => reasons.push((code, message, vec![&o.name])),
        }
    }
    for (code, message, names) in &reasons {
        let what = if names.len() == 1 {
            "occurrence".to_string()
        } else {
            format!("{} occurrences", names.len())
        };
        losses.push(Loss {
            severity: "dropped",
            subject: top.clone(),
            message: format!("{message}; {what} left out: {}", named(names)),
            code,
            count: names.len(),
        });
    }
    let below: Vec<&str> = occurrences
        .iter()
        .enumerate()
        .filter(|(k, o)| left[*k].is_none() && o.within < nc && !reached[o.within])
        .map(|(_, o)| o.name.as_str())
        .collect();
    if !below.is_empty() {
        losses.push(Loss {
            severity: "dropped",
            subject: top.clone(),
            message: format!("{} occurrences inside components that are not placed are left out with them: {}", below.len(), named(&below)),
            code: "occurrence-not-reached",
            count: below.len(),
        });
    }
    for (holds, severity) in [(true, "dropped"), (false, "info")] {
        let unplaced: Vec<&str> = components
            .iter()
            .enumerate()
            .filter(|(c, x)| !reached[*c] && x.solids.is_empty() != holds)
            .map(|(_, x)| x.name.as_str())
            .collect();
        if !unplaced.is_empty() {
            losses.push(Loss {
                severity,
                subject: top.clone(),
                message: format!(
                    "{} components {} are not in the design, because no occurrence places them: {}",
                    unplaced.len(),
                    if holds { "with solids" } else { "without solids of their own" },
                    named(&unplaced)
                ),
                code: "component-not-placed",
                count: unplaced.len(),
            });
        }
    }
    Written {
        json,
        losses,
        component_ids,
        solids,
        top_occurrence,
        occurrence_ids,
        rigid_group: group,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(name: &str) -> Solid {
        Solid {
            name: name.into(),
            step: format!("ISO-10303-21; /* {name} */ END-ISO-10303-21;"),
        }
    }

    fn part(name: &str, solids: &[&str]) -> Component {
        Component {
            name: name.into(),
            solids: solids.iter().map(|s| solid(s)).collect(),
        }
    }

    fn at(component: usize, within: usize, name: &str, t: [f64; 3]) -> Occurrence {
        let mut transform = IDENTITY;
        for i in 0..3 {
            transform[i][3] = t[i];
        }
        Occurrence {
            component,
            within,
            name: name.into(),
            transform,
        }
    }

    /// A frame that places a pin twice, itself placed in the design a quarter turn about z.
    fn tree() -> Tree {
        let mut frame = at(1, 0, "frame:1", [10.0, 20.0, 30.0]);
        // x → y, y → −x
        frame.transform[0] = [0.0, -1.0, 0.0, 10.0];
        frame.transform[1] = [1.0, 0.0, 0.0, 20.0];
        Tree {
            components: vec![
                part("machine", &[]),
                part("frame", &["frame"]),
                part("pin", &["pin"]),
            ],
            occurrences: vec![
                frame,
                at(2, 1, "pin:1", [0.0, 0.0, 5.0]),
                at(2, 1, "pin:2", [0.0, 0.0, -5.0]),
            ],
        }
    }

    #[test]
    fn a_tree_is_written_with_its_components_occurrences_and_one_rigid_group() {
        let w = write(tree());
        assert!(w.losses.is_empty(), "{:?}", w.losses);
        let d = &w.json;
        assert_eq!(d["format"], FORMAT);
        assert_eq!(d["name"], "machine");
        assert_eq!(d["units"], "mm");
        assert_eq!(d["params"], json!([]));
        // ids: the two import features, the three components, the four occurrences, the group
        assert_eq!(
            d["features"],
            json!([
                { "type": "import", "id": 1, "name": "frame", "file": "frame.step",
                  "step": "ISO-10303-21; /* frame */ END-ISO-10303-21;", "component": 4 },
                { "type": "import", "id": 2, "name": "pin", "file": "pin.step",
                  "step": "ISO-10303-21; /* pin */ END-ISO-10303-21;", "component": 5 },
            ])
        );
        assert_eq!(
            d["components"],
            json!([
                { "id": 3, "name": "machine", "parent": 0 },
                { "id": 4, "name": "frame", "parent": 3 },
                { "id": 5, "name": "pin", "parent": 4 },
            ])
        );
        let occs = d["occurrences"].as_array().unwrap();
        assert_eq!(occs.len(), 4);
        assert_eq!(
            occs[0],
            json!({ "id": 6, "component": 3, "parent": 0, "name": "machine:1",
                    "transform": IDENTITY, "grounded": true })
        );
        // SolidCraft's rows are the images of x, y, z and the translation
        assert_eq!(
            occs[1],
            json!({ "id": 7, "component": 4, "parent": 3, "name": "frame:1",
                    "transform": [[0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0],
                                  [0.0, 0.0, 1.0, 0.0], [10.0, 20.0, 30.0, 1.0]],
                    "grounded": false })
        );
        assert_eq!(occs[2]["component"], 5);
        assert_eq!(occs[2]["parent"], 4);
        assert_eq!(occs[2]["transform"][3], json!([0.0, 0.0, 5.0, 1.0]));
        assert_eq!(occs[3]["name"], "pin:2");
        assert_eq!(
            d["assembly"],
            json!({ "rigid_groups": [{ "id": 10, "name": "machine", "component": 3, "members": [7, 8, 9] }] })
        );
        assert_eq!(w.component_ids, [Some(3), Some(4), Some(5)]);
        assert_eq!(w.top_occurrence, Some(6));
        assert_eq!(w.occurrence_ids, [Some(7), Some(8), Some(9)]);
        assert_eq!(w.rigid_group, Some(10));
        assert_eq!(w.solids[1], [Some((1, "frame.step".to_string()))]);
        // the keys in the order SolidCraft's own files have them
        let text = serde_json::to_string(&w.json).unwrap();
        assert!(text.starts_with(r#"{"format":"solidcraft/77","name":"machine","units":"mm","params":[],"features":[{"type":"import","id":1,"name":"frame","file":"frame.step","step":"#), "{text}");
    }

    #[test]
    fn a_design_of_one_component_has_no_group() {
        let w = write(Tree {
            components: vec![part("block", &["Body1", "body1", "a/b"])],
            occurrences: Vec::new(),
        });
        assert!(w.losses.is_empty());
        assert!(w.json.get("assembly").is_none());
        assert_eq!(w.json["occurrences"].as_array().unwrap().len(), 1);
        // the files' names differ whatever the case, and hold nothing a file name may not
        let files: Vec<&str> = w.json["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["file"].as_str().unwrap())
            .collect();
        assert_eq!(files, ["Body1.step", "body1 (2).step", "a_b.step"]);
        assert_eq!(w.json["features"][2]["name"], "a/b");
        assert_eq!(w.json["features"][2]["component"], 4);
    }

    #[test]
    fn what_cannot_be_placed_is_left_out_and_named() {
        let mut t = tree();
        // a mirror image, a pin inside itself, an occurrence of nothing, and a component
        // that only the mirror image places
        t.components.push(part("cover", &["cover"]));
        let mut mirror = at(3, 0, "cover:1", [0.0; 3]);
        mirror.transform[2][2] = -1.0;
        t.occurrences.push(mirror);
        t.occurrences.push(at(2, 2, "pin:3", [0.0; 3]));
        t.occurrences.push(at(9, 0, "ghost:1", [0.0; 3]));
        let mut scaled = at(2, 0, "pin:4", [0.0; 3]);
        scaled.transform[0][0] = 2.0;
        t.occurrences.push(scaled);
        let w = write(t);
        assert_eq!(w.occurrence_ids[..3], [Some(7), Some(8), Some(9)]);
        assert_eq!(w.occurrence_ids[3..], [None, None, None, None]);
        assert_eq!(w.component_ids[3], None);
        assert_eq!(w.solids[3], [None]);
        assert_eq!(w.json["components"].as_array().unwrap().len(), 3);
        assert_eq!(w.json["features"].as_array().unwrap().len(), 2);
        let codes: Vec<&str> = w.losses.iter().map(|l| l.code).collect();
        assert_eq!(
            codes,
            [
                "occurrence-not-rigid",
                "occurrence-inside-itself",
                "occurrence-no-component",
                "occurrence-not-rigid",
                "component-not-placed"
            ]
        );
        assert!(w.losses[0].message.contains("mirrors") && w.losses[0].message.ends_with("cover:1"));
        assert!(w.losses[3].message.contains("scales or shears"));
        assert_eq!(w.losses[4].severity, "dropped");
        assert!(w.losses[4].message.ends_with("cover"));
    }

    #[test]
    fn a_rotation_a_little_off_is_made_exact() {
        let mut t = tree();
        t.occurrences[1].transform[0][0] = 1.0 + 4e-7;
        t.occurrences[1].transform[0][1] = 3e-7;
        let w = write(t);
        assert!(w.losses.is_empty());
        let rows = w.json["occurrences"][2]["transform"].as_array().unwrap();
        let v = |i: usize, j: usize| rows[i][j].as_f64().unwrap();
        for i in 0..3 {
            for j in 0..3 {
                let d: f64 = (0..3).map(|k| v(i, k) * v(j, k)).sum();
                assert!((d - if i == j { 1.0 } else { 0.0 }).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn occurrences_past_solidcrafts_limit_are_left_out_whole() {
        // a rack of 400 pins, placed 300 times: 300 · 401 + 2 placements
        let mut t = Tree {
            components: vec![part("hall", &[]), part("rack", &[]), part("pin", &["pin"])],
            occurrences: Vec::new(),
        };
        for k in 0..400 {
            t.occurrences.push(at(2, 1, &format!("pin:{}", k + 1), [k as f64, 0.0, 0.0]));
        }
        for k in 0..300 {
            t.occurrences.push(at(1, 0, &format!("rack:{}", k + 1), [0.0, k as f64, 0.0]));
        }
        let w = write(t);
        // 249 racks fit: 2 + 249 · 401 = 99851
        let placed = w.occurrence_ids[400..].iter().filter(|o| o.is_some()).count();
        assert_eq!(placed, 249);
        assert_eq!(w.occurrence_ids[400 + 249], None);
        assert_eq!(w.losses.len(), 1);
        assert_eq!(w.losses[0].code, OVER_PLACEMENTS);
        assert!(w.losses[0].message.contains("51 occurrences left out: rack:250,"));
    }

    #[test]
    fn a_name_of_white_space_is_not_held() {
        assert_eq!(held_name(" a b\u{a0}"), Some("a b"));
        assert_eq!(held_name(" \u{a0}\t"), None);
        assert_eq!(held_name(""), None);
    }
}
