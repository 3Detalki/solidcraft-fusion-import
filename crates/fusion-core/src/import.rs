//! A Fusion file as a SolidCraft design of its exact solids (docs/fusion/MAPPING.md "Writing a
//! design"): each component with its bodies, each occurrence where the file places it.
//!
//! Three steps. [`plan`] puts the tree together from the designs' structures alone (a `.f3z`:
//! the root design and the member designs its occurrences place). [`read`] reads the file and
//! gives the plan with each body of a placed component as STEP text. The caller may then have
//! SolidCraft measure a body and leave it out by name ([`Read::leave_out`]): whether SolidCraft
//! reads a solid as it was written cannot be decided here. [`Read::write`] makes the design
//! document and the report. Whatever is not carried over is a [`Loss`] with its count.

use std::collections::{BTreeMap, HashMap, VecDeque};

use autodesk_core::budget;
use autodesk_core::design::{self, Tree};
use autodesk_core::measure::Tolerance;
use autodesk_core::step;
use serde_json::{json, Value};

use crate::structure::{self, Placed, Structure};
use crate::{check, Error};

/// The name of a component whose name is not read, and of a body in it.
const UNNAMED: &str = "Component";

/// Something that was not carried over, with how often.
#[derive(Debug, Clone, PartialEq)]
pub struct Loss {
    pub code: &'static str,
    /// `dropped`: something of the design is missing; `degraded`: it is there in another
    /// way; `info`: nothing of the design as the user sees it is known to be missing.
    pub severity: &'static str,
    pub count: usize,
    pub message: String,
}

/// The codes that say nothing of the design is known to be missing.
const INFO: &[&str] = &[
    "blob-unnamed",
    "component-unnamed",
    "component-without-body-not-placed",
    "body-no-solid",
    "design-not-placed",
    "occurrence-removed",
    "component-removed",
    "body-removed",
    "occurrence-removed-with-component",
];
/// The codes of what the timeline removed: not in the design, so no loss.
const REMOVED: &[&str] = &[
    "occurrence-removed",
    "component-removed",
    "body-removed",
    "occurrence-removed-with-component",
];
const DEGRADED: &[&str] = &[
    "occurrence-several-components",
    "root-occurrence-moved",
    design::OVER_OPEN_LIMIT,
];

fn severity(code: &str) -> &'static str {
    if INFO.contains(&code) {
        "info"
    } else if DEGRADED.contains(&code) {
        "degraded"
    } else {
        "dropped"
    }
}

/// The item of a design written as `bytes` that SolidCraft does not open with its default
/// limit for design files, or none: the design is whole, and no user opens it before raising
/// that limit.
pub fn over_open_limit(bytes: usize) -> Option<Loss> {
    design::over_open_limit(bytes).map(|message| Loss {
        code: design::OVER_OPEN_LIMIT,
        severity: severity(design::OVER_OPEN_LIMIT),
        count: 1,
        message,
    })
}

impl Loss {
    /// The item as the report's `loss` holds it.
    pub fn json(&self) -> Value {
        json!({
            "code": self.code, "severity": self.severity, "count": self.count, "message": self.message,
        })
    }
}

fn lose(losses: &mut Vec<Loss>, code: &'static str, count: usize, message: &str) {
    if count == 0 {
        return;
    }
    match losses.iter_mut().find(|l| l.code == code) {
        Some(loss) => loss.count += count,
        None => losses.push(Loss {
            code,
            severity: severity(code),
            count,
            message: message.to_string(),
        }),
    }
}

/// A component of the design to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    /// The design of the file it is from (its number in the list given to [`plan`]).
    pub design: usize,
    /// Its id in that design; `None`: it stands for the whole design, whose structure is not
    /// read, and holds every solid of it.
    pub id: Option<u64>,
    pub name: String,
}

/// The tree of a file: the components that occurrences place, the first the root design's
/// own, and the occurrences (by rows, mm) as [`design::Tree`] takes them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub components: Vec<Component>,
    pub occurrences: Vec<design::Occurrence>,
    pub losses: Vec<Loss>,
    /// The occurrences the placed designs hold, their root occurrences not counted, read or not.
    pub occurrences_in_file: usize,
    /// The designs of the file that hold a placed component.
    pub designs: usize,
}

fn is_identity(m: &[[f64; 4]; 4]) -> bool {
    m.iter()
        .flatten()
        .zip(design::IDENTITY.iter().flatten())
        .all(|(a, b)| (a - b).abs() <= 1e-12)
}

/// The bodies the blobs of `component` list.
fn listed_bodies(component: &structure::Component) -> usize {
    component.body_blobs().map(|b| b.bodies.len()).sum()
}

/// The tree of the file whose designs are `designs` (name in the file and structure, or why
/// it is not read), opened at the design `root`; `name` is the design's name when the root
/// component has none.
///
/// A design is usable when its structure is read, every blob object with it, and it has one
/// root occurrence. The root design that is not usable becomes one component for all its
/// solids, where their blobs have them (a loss: its occurrences are not placed); an
/// occurrence of another design that is not usable is left out. Left out as well, each
/// counted: an occurrence that is not read, whose component or parent is not found, that the
/// list of its parent does not name, or whose design is not found in the file; and every
/// component that no placed occurrence places. An occurrence the timeline removed
/// (docs/fusion/FORMAT.md "The timeline") is not in the design and no loss, and so are the
/// components, bodies and occurrences that only removed occurrences would place.
pub fn plan(designs: &[(String, Result<Structure, String>)], root: usize, name: &str) -> Plan {
    let mut p = Plan::default();
    let usable = |d: usize| match designs.get(d).map(|x| &x.1) {
        Some(Ok(s)) if s.blobs_read && s.root().is_some() => Some(s),
        _ => None,
    };
    let Some(top) = usable(root) else {
        let (code, why): (&'static str, String) = match designs.get(root).map(|x| &x.1) {
            Some(Err(why)) => ("structure-unread", why.clone()),
            Some(Ok(s)) if !s.blobs_read => (
                "bodies-not-chosen",
                "a blob object or its component is not read".into(),
            ),
            Some(Ok(_)) => (
                "root-occurrence",
                "the design has not exactly one root occurrence".into(),
            ),
            None => ("structure-unread", "the file has no such design".into()),
        };
        if let Some(Ok(s)) = designs.get(root).map(|x| &x.1) {
            let inside = s.occurrences.iter().filter(|o| o.parent.is_some()).count();
            p.occurrences_in_file = inside;
            lose(&mut p.losses, "occurrence-not-placed", inside, "the occurrences of a design whose components and bodies are not read are not placed");
        }
        lose(&mut p.losses, code, 1, &format!("the design's components and their bodies are not read ({why}): every solid of the design is in one component, each where its blob has it, and no occurrence is placed"));
        p.components.push(Component {
            design: root,
            id: None,
            name: name.to_string(),
        });
        p.designs = 1;
        return p;
    };
    // the components of each design that is reached, its root component first
    let mut index: HashMap<(usize, u64), usize> = HashMap::new();
    let mut queue: VecDeque<usize> = VecDeque::new();
    let mut seen = vec![false; designs.len()];
    let mut add = |d: usize, s: &Structure, p: &mut Plan, queue: &mut VecDeque<usize>,
                   index: &mut HashMap<(usize, u64), usize>| {
        if std::mem::replace(&mut seen[d], true) {
            return;
        }
        let first = s.root();
        let own = s.components.iter().filter(|c| Some(c.id) == first);
        for c in own.chain(s.components.iter().filter(|c| Some(c.id) != first)) {
            index.insert((d, c.id), p.components.len());
            let held = c.name.as_deref().and_then(design::held_name);
            p.components.push(Component {
                design: d,
                id: Some(c.id),
                name: held.unwrap_or(UNNAMED).to_string(),
            });
        }
        for l in &s.losses {
            lose(&mut p.losses, l.code, l.count, &l.message);
        }
        queue.push_back(d);
    };
    add(root, top, &mut p, &mut queue, &mut index);
    if top.components.iter().any(|c| Some(c.id) == top.root() && c.name.is_none()) {
        p.components[0].name = name.to_string();
    }
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    // what each removed occurrence would place, and where
    let mut gone: Vec<(usize, usize)> = Vec::new();
    while let Some(d) = queue.pop_front() {
        let Some(s) = usable(d) else { continue };
        for o in &s.occurrences {
            let Some(parent) = o.parent else {
                if !is_identity(&o.transform) {
                    lose(&mut p.losses, "root-occurrence-moved", 1, "the root occurrence of a design has a transform of its own, which is not applied");
                }
                continue;
            };
            p.occurrences_in_file += 1;
            if !o.listed {
                // counted by the structure (`occurrence-removed`, `occurrence-unlisted`)
                if let (true, Placed::Component(id)) = (o.removed, &o.placed) {
                    if let (Some(&c), Some(&within)) = (index.get(&(d, *id)), index.get(&(d, parent))) {
                        gone.push((c, within));
                    }
                }
                continue;
            }
            let Some(&within) = index.get(&(d, parent)) else {
                lose(&mut p.losses, "occurrence-parent-unknown", 1, "the component an occurrence is placed in is not found");
                continue;
            };
            let component = match &o.placed {
                Placed::Component(id) => index.get(&(d, *id)).copied(),
                Placed::Other { key, object, .. } => {
                    let other = s.others.iter().find(|x| x.key == *key);
                    // one that is not found in the file is counted by the structure
                    let Some(member) = other.and_then(|x| x.member.as_deref()) else {
                        continue;
                    };
                    let Some(m) = designs.iter().position(|(n, _)| n == member) else {
                        lose(&mut p.losses, "other-design-unresolved", 1, "an occurrence places another design that is not found in the file");
                        continue;
                    };
                    let Some(other) = usable(m) else {
                        lose(&mut p.losses, "other-design-unread", 1, "an occurrence places another design of the file whose components and bodies are not read: left out");
                        continue;
                    };
                    add(m, other, &mut p, &mut queue, &mut index);
                    index.get(&(m, *object)).copied()
                }
            };
            let Some(component) = component else {
                lose(&mut p.losses, "occurrence-no-component", 1, "the component an occurrence places is not found");
                continue;
            };
            let number = numbers.entry(component).or_insert(0);
            *number += 1;
            let own = o.name.as_deref().and_then(design::held_name);
            p.occurrences.push(design::Occurrence {
                component,
                within,
                name: match own {
                    Some(own) => own.to_string(),
                    None => format!("{}:{}", p.components[component].name, number),
                },
                transform: o.transform,
            });
        }
    }
    // only what an occurrence places from the design's own component is in the design
    let mut reached = vec![false; p.components.len()];
    reached[0] = true;
    let mut stack = vec![0];
    while let Some(c) = stack.pop() {
        for o in p.occurrences.iter().filter(|o| o.within == c) {
            if !std::mem::replace(&mut reached[o.component], true) {
                stack.push(o.component);
            }
        }
    }
    // what the removed occurrences would have placed went with them
    let mut with_removed = reached.clone();
    let mut stack: Vec<usize> = (0..reached.len()).filter(|&c| reached[c]).collect();
    while let Some(c) = stack.pop() {
        let placed = p.occurrences.iter().map(|o| (o.component, o.within));
        for (component, _) in placed.chain(gone.iter().copied()).filter(|&(_, within)| within == c) {
            if !std::mem::replace(&mut with_removed[component], true) {
                stack.push(component);
            }
        }
    }
    // [not placed, removed]: components with bodies, their bodies
    let (mut with, mut bodies, mut without) = ([0; 2], [0; 2], 0);
    for (c, x) in p.components.iter().enumerate().filter(|(c, _)| !reached[*c]) {
        let listed = usable(x.design)
            .and_then(|s| s.components.iter().find(|y| Some(y.id) == x.id))
            .map_or(0, listed_bodies);
        let removed = with_removed[c] as usize;
        match listed {
            0 => without += 1,
            n => (with[removed], bodies[removed]) = (with[removed] + 1, bodies[removed] + n),
        }
    }
    lose(&mut p.losses, "component-not-placed", with[0], "components that hold bodies and that no placed occurrence places are not in the design");
    lose(&mut p.losses, NOT_PLACED, bodies[0], NOT_PLACED_MESSAGE);
    lose(&mut p.losses, "component-removed", with[1], "components with bodies that only occurrences the timeline removed place are not in the design");
    lose(&mut p.losses, "body-removed", bodies[1], "the bodies of components the timeline removed are not in the design");
    lose(&mut p.losses, "component-without-body-not-placed", without, "components without a body that no placed occurrence places are not in the design");
    let inside = |removed: bool| {
        let lost = p.occurrences.iter().filter(|o| !reached[o.within]);
        lost.filter(|o| with_removed[o.within] == removed).count()
    };
    let (lost, went) = (inside(false), inside(true));
    lose(&mut p.losses, "occurrence-not-reached", lost, "occurrences inside components that are not placed are left out with them");
    lose(&mut p.losses, "occurrence-removed-with-component", went, "occurrences inside components the timeline removed are not in the design");
    let mut new = vec![usize::MAX; reached.len()];
    let mut next = 0;
    for (c, r) in reached.iter().enumerate() {
        if *r {
            new[c] = next;
            next += 1;
        }
    }
    let mut c = 0;
    p.components.retain(|_| {
        c += 1;
        reached[c - 1]
    });
    p.occurrences.retain(|o| reached[o.within]);
    for o in &mut p.occurrences {
        o.component = new[o.component];
        o.within = new[o.within];
    }
    let mut placed: Vec<usize> = p.components.iter().map(|c| c.design).collect();
    placed.sort_unstable();
    placed.dedup();
    p.designs = placed.len();
    let never = seen.iter().filter(|s| !**s).count();
    lose(&mut p.losses, "design-not-placed", never, "designs of the file that no placed occurrence places are not read");
    p
}

/// A body of a placed component, as its own STEP text.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Its component in [`Plan::components`].
    pub component: usize,
    /// The blob that holds it and its key there (`None`: the design does not say which
    /// bodies are its own) and its record number.
    pub blob: String,
    pub key: Option<u64>,
    pub record: usize,
    /// The name of its import feature and of the STEP's product.
    pub name: String,
    /// The solids and faces written.
    pub solids: usize,
    pub faces: usize,
    pub tolerance: Tolerance,
    /// The body as STEP, lengths in mm.
    pub step: String,
    /// What the caller had SolidCraft measure of the STEP alone, for the report.
    pub alone: Option<Value>,
    /// Why the body is not written, when the caller left it out ([`Read::leave_out`],
    /// [`Read::leave_unpaid`]).
    pub left_out: Option<String>,
    /// Whether it is left out because the plugin's limits do not pay for its check.
    pub over_budget: bool,
}

/// A file as read: the tree and the bodies of its placed components.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Read {
    /// The root design's name in the file (empty: the file is the design).
    pub root: String,
    pub plan: Plan,
    pub bodies: Vec<Body>,
    /// The solid bodies the reader did not carry over, by its reason.
    pub refused: BTreeMap<String, usize>,
    /// Why bodies and blobs were left out for the plugin's limits: the first few reasons
    /// (their number is the losses' [`OVER_BUDGET`] and [`BLOB_OVER_BUDGET`]).
    pub over_budget: Vec<String>,
    /// Per component (by its place in the plan), the solid bodies the reader or the limits
    /// left out of it before the check (`status_colors`).
    pub short: BTreeMap<usize, usize>,
}

/// The code of the bodies of components that are not placed, and what it says.
const NOT_PLACED: &str = "body-not-placed";
const NOT_PLACED_MESSAGE: &str = "the bodies of components that are not placed are left out with them";

/// The code of the bodies the caller left out ([`Read::leave_out`]).
pub const NOT_CONFIRMED: &str = "body-not-confirmed";

/// The code of the listed bodies of a blob, and of the bodies read, that the plugin's limits
/// do not pay for; and of a blob in that state whose bodies the design does not list.
pub const OVER_BUDGET: &str = "body-over-budget";
pub const BLOB_OVER_BUDGET: &str = "blob-over-budget";
const OVER_BUDGET_MESSAGE: &str = "bodies the limits SolidCraft sets the plugin (memory, work, time) do not pay for are left out; the command line (autodesk2sc) has no such limits";

/// The most reasons kept of the bodies left out for the limits ([`Read::over_budget`]).
const MOST_REASONS: usize = 5;

/// What a reading is held to in the plugin ([`read_within`]).
pub struct Within<'a> {
    pub budget: budget::Design,
    /// The plugin's memory now, bytes, where it can read it.
    pub memory: Option<fn() -> f64>,
    /// Told the blobs done and how many there are; `false` ends the reading (cancelled).
    pub progress: &'a mut dyn FnMut(usize, usize) -> bool,
}

impl Within<'_> {
    fn memory_now(&self) -> Option<f64> {
        self.memory.map(|m| m())
    }
}

/// Reads the Fusion file `data` (a `.f3d`, or a `.f3z` with its member designs); `name` is
/// the design's name when the file gives none (the file's name without its extension).
pub fn read(data: &[u8], name: &str) -> Result<Read, Error> {
    read_designs(crate::root_name(data), crate::designs(data)?, name, None)
}

/// As [`read`] within the plugin's limits: the file is given up (a `.f3d` is not copied, a
/// `.f3z` is freed once its designs are unpacked), a design's bytes are freed when its
/// bodies are read, the blobs are read the smallest first, and a blob or body the limits do
/// not pay for is left out and counted ([`OVER_BUDGET`], [`BLOB_OVER_BUDGET`]). A file
/// whose designs do not fit unpacked is refused.
pub fn read_within(data: Vec<u8>, name: &str, within: &mut Within) -> Result<Read, Error> {
    let file = data.len();
    let memory = within.memory_now();
    let budget = &mut within.budget;
    let (root, designs) = crate::designs_of(data, &mut |unpacked| {
        budget.unpack(unpacked, true, memory).map_err(|why| {
            format!("the file is too large for the plugin: its designs unpack to {:.0} MB beside the file of {:.0} MB ({why}). The command line (autodesk2sc) has no such limit", unpacked as f64 / 1e6, file as f64 / 1e6)
        })
    })?;
    if designs.len() > 1 || !designs[0].0.is_empty() {
        // the archive itself is gone
        within.budget.free(file);
    }
    read_designs(root, designs, name, Some(within))
}

/// The bodies of one blob to read for a component.
struct Task {
    component: usize,
    design: usize,
    /// The blob among the design's ([`crate::blob_members`]).
    blob: usize,
    keys: Option<Vec<u64>>,
    unpacked: usize,
}

fn read_designs(
    root: Option<String>,
    mut designs: Vec<(String, Vec<u8>)>,
    name: &str,
    mut within: Option<&mut Within>,
) -> Result<Read, Error> {
    // a design's streams are unpacked whole to read its structure, beside the file
    if let Some(w) = &mut within {
        let held: usize = designs.iter().map(|(_, d)| d.len()).sum();
        for (_, design) in &designs {
            let streams = structure::streams_unpacked(design);
            let memory = w.memory_now();
            w.budget.hold_briefly(streams, memory).map_err(|why| {
                Error::Unsupported(format!("the file is too large for the plugin: the streams that hold a design's components and occurrences unpack to {:.0} MB beside the {:.0} MB of the file's designs ({why}). The command line (autodesk2sc) has no such limit", streams as f64 / 1e6, held as f64 / 1e6))
            })?;
        }
    }
    let file = structure::of_members(root, &designs);
    let root = match (&file.root, designs.len()) {
        (_, 1) => 0,
        (Some(root), _) => designs
            .iter()
            .position(|(n, _)| n == root)
            .ok_or_else(|| Error::Unreadable(format!("the root design {root} is not in the file")))?,
        (None, _) => {
            return Err(Error::Unreadable(
                "the file holds several designs and does not name its root design".into(),
            ))
        }
    };
    let structures: Vec<(String, Result<Structure, String>)> = file
        .designs
        .into_iter()
        .map(|(n, s)| (n, s.map_err(|e| e.to_string())))
        .collect();
    let mut out = Read {
        root: structures[root].0.clone(),
        plan: plan(&structures, root, name),
        ..Read::default()
    };
    // design by design: the blobs of one are held at a time
    let mut of_design: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (c, x) in out.plan.components.iter().enumerate() {
        of_design.entry(x.design).or_default().push(c);
    }
    let free = |designs: &mut Vec<(String, Vec<u8>)>, d: usize, within: &mut Option<&mut Within>| {
        if let Some(w) = within {
            w.budget.free(std::mem::take(&mut designs[d].1).len());
        }
    };
    // a design nothing is placed from is not read
    for d in 0..designs.len() {
        if !of_design.contains_key(&d) {
            free(&mut designs, d, &mut within);
        }
    }
    // the blobs to read, in the file's order
    let mut members = BTreeMap::new();
    let mut tasks: Vec<Task> = Vec::new();
    for (&d, components) in &of_design {
        let blobs = crate::blob_members(&designs[d].1)?;
        for &c in components {
            match (out.plan.components[c].id, &structures[d].1) {
                (Some(id), Ok(s)) => {
                    let own = |b: &&crate::BlobMember| s.folder.is_empty() || b.folder == s.folder;
                    let lists = s.components.iter().find(|x| x.id == id);
                    for list in lists.into_iter().flat_map(|x| x.body_blobs()) {
                        if list.bodies.is_empty() {
                            continue;
                        }
                        let keys: Vec<u64> = list.bodies.iter().map(|&(key, _)| key).collect();
                        let found = blobs.iter().enumerate().filter(|(_, b)| own(b)).find(|(_, b)| b.name == list.name);
                        match found {
                            Some((blob, member)) => tasks.push(Task { component: c, design: d, blob, unpacked: member.unpacked, keys: Some(keys) }),
                            None => {
                                lose(&mut out.plan.losses, "blob-missing", keys.len(), "bodies listed in a blob that is not in the file are left out");
                                *out.short.entry(c).or_insert(0) += keys.len();
                            }
                        }
                    }
                }
                _ => {
                    // which bodies are the design's is not read (`crate::design_blobs`)
                    let history = blobs.iter().any(|b| b.history);
                    for (blob, member) in blobs.iter().enumerate().filter(|(_, b)| b.history == history) {
                        tasks.push(Task { component: c, design: d, blob, unpacked: member.unpacked, keys: None });
                    }
                }
            }
        }
        members.insert(d, blobs);
    }
    // within limits the smallest first, design by design, so that what they do not pay for
    // is the largest and a design's bytes are freed when its bodies are read
    let mut order: Vec<usize> = (0..tasks.len()).collect();
    if within.is_some() {
        let mut of: BTreeMap<usize, usize> = BTreeMap::new();
        for t in &tasks {
            *of.entry(t.design).or_insert(0) += t.unpacked;
        }
        order.sort_by_key(|&k| (of[&tasks[k].design], tasks[k].design, tasks[k].unpacked));
    }
    // each body read with the task it is of, to put them back into the file's order
    let mut of_task: Vec<usize> = Vec::new();
    for (done, &k) in order.iter().enumerate() {
        let task = &tasks[k];
        if let Some(w) = &mut within {
            if !(w.progress)(done, order.len()) {
                return Err(Error::Cancelled);
            }
            let memory = w.memory_now();
            if let Err(why) = w.budget.admit(task.unpacked, memory) {
                match &task.keys {
                    Some(keys) => lose(&mut out.plan.losses, OVER_BUDGET, keys.len(), OVER_BUDGET_MESSAGE),
                    None => lose(&mut out.plan.losses, BLOB_OVER_BUDGET, 1, "the bodies of a solid blob the plugin's limits do not pay for are left out"),
                }
                *out.short.entry(task.component).or_insert(0) += task.keys.as_ref().map_or(1, Vec::len);
                out.over(format!("a solid blob of {:.1} MB: {why}", task.unpacked as f64 / 1e6));
                continue;
            }
        }
        let blob = members[&task.design][task.blob].read(&designs[task.design].1)?;
        let name = out.plan.components[task.component].name.clone();
        out.take(task.component, &name, &blob, task.keys.as_deref(), within.as_deref_mut());
        of_task.resize(out.bodies.len(), k);
        let last = order[done + 1..].iter().all(|&j| tasks[j].design != task.design);
        if last {
            free(&mut designs, task.design, &mut within);
        }
    }
    if within.is_some() {
        let mut bodies: Vec<(usize, Body)> = of_task.into_iter().zip(std::mem::take(&mut out.bodies)).collect();
        bodies.sort_by_key(|&(task, _)| task);
        out.bodies = bodies.into_iter().map(|(_, body)| body).collect();
    }
    Ok(out)
}

impl Read {
    /// Keeps why a body or blob is left out for the limits (the first few).
    fn over(&mut self, why: String) {
        if self.over_budget.len() < MOST_REASONS {
            self.over_budget.push(why);
        }
    }

    /// The bodies of `blob` with `keys` (or all) as bodies of the component `c`; `within`:
    /// each held to what the plugin's limits pay for.
    fn take(&mut self, c: usize, name: &str, blob: &crate::Blob, keys: Option<&[u64]>, mut within: Option<&mut Within>) {
        let open = match crate::open_blob(blob, keys) {
            Ok(open) => open,
            Err(why) => {
                // a blob that holds no body at all is no loss when none was listed
                let count = keys.map_or(1, <[u64]>::len);
                lose(&mut self.plan.losses, "blob-unread", count, &format!("the bodies of a blob that is not read are left out ({why})"));
                *self.refused.entry(why.to_string()).or_insert(0) += count;
                *self.short.entry(c).or_insert(0) += count;
                return;
            }
        };
        lose(&mut self.plan.losses, "body-not-in-blob", open.missing.len(), "a body the design lists is not in its blob");
        if !open.missing.is_empty() {
            *self.refused.entry(crate::NOT_IN_BLOB.to_string()).or_insert(0) += open.missing.len();
            *self.short.entry(c).or_insert(0) += open.missing.len();
        }
        for &(key, record) in &open.asked {
            if let Some(w) = &mut within {
                let allowed = w.budget.body();
                budget::allow_at_most(allowed.units, allowed.memory);
                budget::hold_solid(blob.data.len());
            }
            let read = open.body(record).map(|solid| {
                let mut text = step::write(&solid, name);
                text.shrink_to_fit();
                (solid.solids.len(), solid.solids.iter().map(Vec::len).sum::<usize>(), Tolerance::of(&solid), text)
            });
            if let Some(w) = &mut within {
                // a reading the limits ended is worth nothing, whatever it gave
                let stopped = budget::stopped().then(budget::stopped_for_memory);
                let text = read.as_ref().map_or(0, |r| r.3.len());
                let paid = w.budget.read(blob.data.len(), budget::held(), text.max(budget::text_held()), budget::spent(), stopped);
                budget::allow(None);
                if let Err(why) = paid {
                    lose(&mut self.plan.losses, OVER_BUDGET, 1, OVER_BUDGET_MESSAGE);
                    self.over(format!("a body of {name}: {why}"));
                    *self.short.entry(c).or_insert(0) += 1;
                    continue;
                }
            }
            let losses = &mut self.plan.losses;
            let (solids, faces, tolerance, text) = match read {
                Ok(read) => read,
                Err(why) => {
                    let why = why.to_string();
                    if check::not_a_solid(&why) || why == autodesk_core::brep::NO_SOLID {
                        lose(losses, "body-no-solid", 1, "bodies that are no solid bodies (surfaces, wires, empty bodies) are left out");
                    } else {
                        lose(losses, "body-not-read", 1, "solid bodies the reader does not carry over are left out");
                        *self.refused.entry(why).or_insert(0) += 1;
                        *self.short.entry(c).or_insert(0) += 1;
                    }
                    continue;
                }
            };
            self.bodies.push(Body {
                component: c,
                blob: blob.name.clone(),
                key,
                record,
                name: name.to_string(),
                solids,
                faces,
                tolerance,
                step: text,
                alone: None,
                left_out: None,
                over_budget: false,
            });
        }
    }

    /// Leaves the body `body` out of the design, because SolidCraft does not read its STEP as
    /// it was written (`why`: its reasons).
    pub fn leave_out(&mut self, body: usize, why: &str) {
        if let Some(b) = self.bodies.get_mut(body) {
            if b.left_out.is_none() {
                b.left_out = Some(why.to_string());
                lose(&mut self.plan.losses, NOT_CONFIRMED, 1, "solid bodies SolidCraft does not read as they were written are left out");
            }
        }
    }

    /// Leaves the body `body` out of the design, because the plugin's limits do not pay for
    /// SolidCraft's look at it (`why`), and gives its STEP text up.
    pub fn leave_unpaid(&mut self, body: usize, why: &str) {
        if let Some(b) = self.bodies.get_mut(body) {
            if b.left_out.is_none() {
                b.left_out = Some(why.to_string());
                b.over_budget = true;
                b.step = String::new();
                lose(&mut self.plan.losses, OVER_BUDGET, 1, OVER_BUDGET_MESSAGE);
                self.over(why.to_string());
            }
        }
    }

    /// The design document and the report. The STEP texts move into the document.
    pub fn write(self) -> Imported {
        let Read { root, plan, bodies, refused, over_budget, mut short } = self;
        let mut kept = vec![0usize; plan.components.len()];
        let mut losses = plan.losses;
        let mut tree = Tree::default();
        for c in &plan.components {
            tree.components.push(design::Component {
                name: c.name.clone(),
                solids: Vec::new(),
            });
        }
        // where each body went: its component and its place among that component's solids
        let mut place: Vec<Option<usize>> = Vec::with_capacity(bodies.len());
        let mut facts = Vec::with_capacity(bodies.len());
        let mut unconfirmed: BTreeMap<String, usize> = BTreeMap::new();
        let mut left = Vec::new();
        let mut step_bytes = 0usize;
        for b in bodies {
            let about = json!({ "component": plan.components[b.component].name, "blob": b.blob, "key": b.key, "record": b.record });
            if let Some(why) = &b.left_out {
                let mut about = about;
                about["code"] = json!(match b.over_budget {
                    true => OVER_BUDGET,
                    false => {
                        *unconfirmed.entry(why.clone()).or_insert(0) += 1;
                        NOT_CONFIRMED
                    }
                });
                about["why"] = json!(why);
                left.push(about);
                place.push(None);
                facts.push(None);
                *short.entry(b.component).or_insert(0) += 1;
                continue;
            }
            kept[b.component] += 1;
            let solids = &mut tree.components[b.component].solids;
            place.push(Some(solids.len()));
            step_bytes += b.step.len();
            solids.push(design::Solid {
                name: b.name,
                step: b.step,
            });
            facts.push(Some((b.component, about, b.solids, b.faces, b.tolerance, b.alone)));
        }
        tree.occurrences = plan.occurrences;
        let top = tree.components.first().map(|c| c.name.clone()).unwrap_or_default();
        let occurrences = tree.occurrences.clone();
        let written = design::write(tree);
        for l in &written.losses {
            losses.push(Loss {
                code: l.code,
                severity: l.severity,
                count: l.count,
                message: l.message.clone(),
            });
        }
        // the bodies written, and those of a component the writer could not place
        let mut parts = Vec::new();
        let mut part_of: Vec<Option<usize>> = Vec::with_capacity(facts.len());
        let mut unplaced = 0;
        for (fact, at) in facts.into_iter().zip(&place) {
            let (Some((c, mut about, solids, faces, tolerance, alone)), Some(at)) = (fact, at) else {
                part_of.push(None);
                continue;
            };
            let Some(Some((feature, file))) = written.solids.get(c).and_then(|s| s.get(*at)) else {
                about["code"] = json!("component-not-placed");
                left.push(about);
                unplaced += 1;
                part_of.push(None);
                continue;
            };
            about["name"] = json!(plan.components[c].name);
            about["feature"] = json!(feature);
            about["step"] = json!(file);
            about["solids"] = json!(solids);
            about["faces"] = json!(faces);
            about["tolerance_mm"] = json!(tolerance.mm);
            about["approximated_mm3"] = json!(tolerance.approximated_mm3);
            about["gap_mm"] = json!(tolerance.gap_mm);
            if let Some(alone) = alone {
                about["alone"] = alone;
            }
            part_of.push(Some(parts.len()));
            parts.push((c, about));
        }
        lose(&mut losses, NOT_PLACED, unplaced, NOT_PLACED_MESSAGE);
        // every body where its chain of occurrences has it
        let mut by_component: Vec<Vec<usize>> = vec![Vec::new(); plan.components.len()];
        for (k, (c, _)) in parts.iter().enumerate() {
            by_component[*c].push(k);
        }
        let mut inside: Vec<Vec<usize>> = vec![Vec::new(); plan.components.len()];
        for (k, o) in occurrences.iter().enumerate() {
            if written.occurrence_ids[k].is_some() {
                inside[o.within].push(k);
            }
        }
        const UNIT: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut instances = Vec::new();
        // the solids of each body written, and of every placement: SolidCraft shows a body
        // of several separate pieces as a body for each piece
        let pieces: Vec<u64> = parts.iter().map(|(_, about)| about["solids"].as_u64().unwrap_or(1)).collect();
        let mut solids_placed = 0u64;
        let mut stack = vec![(0usize, format!("{top}:1"), UNIT, [0.0f64; 3])];
        if written.top_occurrence.is_none() {
            stack.clear();
        }
        while let Some((c, path, rotation, translation)) = stack.pop() {
            for &k in &by_component[c] {
                solids_placed += pieces[k];
                instances.push(json!({ "path": path, "part": k, "rotation": rotation, "translation_mm": translation }));
            }
            // pushed in reverse, so that they are walked in the file's order
            for &k in inside[c].iter().rev() {
                let o = &occurrences[k];
                let m = &o.transform;
                let r = design::orthonormal(&std::array::from_fn(|i| [m[i][0], m[i][1], m[i][2]]));
                let t = [m[0][3], m[1][3], m[2][3]];
                let rr: [[f64; 3]; 3] = std::array::from_fn(|i| {
                    std::array::from_fn(|j| (0..3).map(|x| rotation[i][x] * r[x][j]).sum())
                });
                let tt: [f64; 3] = std::array::from_fn(|i| {
                    (0..3).map(|x| rotation[i][x] * t[x]).sum::<f64>() + translation[i]
                });
                stack.push((o.component, format!("{path}/{}", o.name), rr, tt));
            }
        }
        let placed = written.occurrence_ids.iter().filter(|o| o.is_some()).count();
        let mut left_out: BTreeMap<&str, usize> = BTreeMap::new();
        for l in losses.iter().filter(|l| l.severity == "dropped") {
            *left_out.entry(l.code).or_insert(0) += l.count;
        }
        let count = |code: &str| losses.iter().filter(|l| l.code == code).map(|l| l.count).sum::<usize>();
        let removed: BTreeMap<&str, usize> = REMOVED
            .iter()
            .map(|&code| (code, count(code)))
            .filter(|&(_, n)| n > 0)
            .collect();
        let report = json!({
            "system": crate::SYSTEM.name(),
            "name": top,
            "root": root,
            "totals": {
                "designs": plan.designs,
                "components": written.component_ids.iter().filter(|c| c.is_some()).count(),
                "occurrences": plan.occurrences_in_file,
                "placed": placed,
                "bodies": parts.len(),
                "bodies_placed": instances.len(),
                "solids": pieces.iter().sum::<u64>(),
                "solids_placed": solids_placed,
                "not_solids": count("body-no-solid"),
                "left_out": left_out,
                "removed": removed,
                "bodies_refused": refused,
                "bodies_not_confirmed": unconfirmed,
                "step_bytes": step_bytes,
            },
            "parts": parts.into_iter().map(|(_, about)| about).collect::<Vec<Value>>(),
            "bodies_left_out": left,
            "instances": instances,
            "loss": losses.iter().map(Loss::json).collect::<Vec<Value>>(),
        });
        let mut report = report;
        if !over_budget.is_empty() {
            report["totals"]["over_budget"] = json!(over_budget);
        }
        let components = written
            .component_ids
            .iter()
            .enumerate()
            .filter_map(|(c, id)| id.map(|id| (id, kept[c], short.get(&c).copied().unwrap_or(0))))
            .filter(|&(_, kept, short)| kept + short > 0)
            .collect();
        Imported {
            json: written.json,
            report,
            components,
        }
    }
}

/// What [`Read::write`] gives.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The design document (`solidcraft/77`).
    pub json: Value,
    /// What was written and what was not: `totals` (designs, components, occurrences read
    /// and `placed`, `bodies` written and `bodies_placed`, their `solids` and `solids_placed`
    /// (a body of several separate pieces is a body for each in SolidCraft: `solids_placed`
    /// is the number of bodies the opened design shows), `not_solids`, `left_out` by code,
    /// `removed` by code (what the timeline removed: no loss),
    /// `bodies_refused` and `bodies_not_confirmed` by reason, `step_bytes`), `parts` (each
    /// body written: component, blob, key, feature, STEP file, solids, faces, tolerance),
    /// `bodies_left_out` (each body the caller left out or the writer could not place),
    /// `instances` (each body placement: the path of occurrence names, the body, rotation by
    /// rows and translation in mm composed down the tree) and `loss`.
    pub report: Value,
    /// Each component in the design that holds or lost solid bodies: its id, the bodies
    /// written into it and those left out of it (`status_colors`).
    pub components: Vec<(u64, usize, usize)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::{BlobList, Occurrence, OtherDesign};

    fn component(id: u64, name: &str, bodies: usize) -> structure::Component {
        structure::Component {
            id,
            name: Some(name.to_string()),
            blobs: vec![BlobList {
                name: format!("{name}.smb"),
                history: false,
                bodies: (0..bodies as u64).map(|k| (k, 100 + k)).collect(),
            }],
        }
    }

    fn occurrence(id: u64, placed: Placed, parent: Option<u64>, x: f64) -> Occurrence {
        let mut transform = design::IDENTITY;
        transform[0][3] = x;
        Occurrence {
            id,
            name: None,
            placed,
            parent,
            listed: true,
            removed: false,
            transform,
        }
    }

    fn of(components: Vec<structure::Component>, occurrences: Vec<Occurrence>) -> Structure {
        Structure {
            blobs_read: true,
            components,
            occurrences,
            ..Structure::default()
        }
    }

    /// A machine that places a frame, which places a pin twice.
    fn machine() -> Structure {
        of(
            vec![component(5, "frame", 1), component(3, "machine v2", 0), component(7, "pin", 1)],
            vec![
                occurrence(1, Placed::Component(3), None, 0.0),
                occurrence(2, Placed::Component(5), Some(3), 10.0),
                occurrence(4, Placed::Component(7), Some(5), 1.0),
                occurrence(6, Placed::Component(7), Some(5), 2.0),
            ],
        )
    }

    fn codes(losses: &[Loss]) -> Vec<(&'static str, usize)> {
        losses.iter().map(|l| (l.code, l.count)).collect()
    }

    #[test]
    fn occurrences_nest_through_components() {
        let p = plan(&[("a.f3d".into(), Ok(machine()))], 0, "file");
        assert!(p.losses.is_empty(), "{:?}", p.losses);
        let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["machine v2", "frame", "pin"]);
        let occs: Vec<(usize, usize, &str, f64)> = p
            .occurrences
            .iter()
            .map(|o| (o.component, o.within, o.name.as_str(), o.transform[0][3]))
            .collect();
        assert_eq!(
            occs,
            [(1, 0, "frame:1", 10.0), (2, 1, "pin:1", 1.0), (2, 1, "pin:2", 2.0)]
        );
        assert_eq!((p.occurrences_in_file, p.designs), (3, 1));
    }

    #[test]
    fn an_occurrence_of_another_design_places_its_member() {
        let mut top = of(
            vec![component(3, "engine v1", 0)],
            vec![
                occurrence(1, Placed::Component(3), None, 0.0),
                occurrence(2, Placed::Other { key: 9, object: 3, guid: String::new() }, Some(3), 25.4),
                occurrence(4, Placed::Other { key: 8, object: 3, guid: String::new() }, Some(3), 1.0),
                occurrence(6, Placed::Other { key: 7, object: 3, guid: String::new() }, Some(3), 1.0),
            ],
        );
        let other = |key, member: Option<&str>| OtherDesign {
            key,
            guid: String::new(),
            urn: String::new(),
            member: member.map(str::to_string),
        };
        top.others = vec![other(9, Some("m.f3d")), other(8, None), other(7, Some("bad.f3d"))];
        // as the structure counts the one that is not found
        top.losses.push(structure::Loss {
            code: "other-design-unresolved",
            count: 1,
            message: String::new(),
        });
        let designs = [
            ("top.f3d".to_string(), Ok(top)),
            ("m.f3d".to_string(), Ok(machine())),
            ("bad.f3d".to_string(), Err("no design segment".to_string())),
            ("old.f3d".to_string(), Ok(machine())),
        ];
        let p = plan(&designs, 0, "file");
        let names: Vec<(usize, &str)> = p.components.iter().map(|c| (c.design, c.name.as_str())).collect();
        assert_eq!(
            names,
            [(0, "engine v1"), (1, "machine v2"), (1, "frame"), (1, "pin")]
        );
        // the member's own occurrences come with it
        let occs: Vec<(usize, usize, &str)> = p
            .occurrences
            .iter()
            .map(|o| (o.component, o.within, o.name.as_str()))
            .collect();
        assert_eq!(
            occs,
            [(1, 0, "machine v2:1"), (2, 1, "frame:1"), (3, 2, "pin:1"), (3, 2, "pin:2")]
        );
        assert_eq!(p.occurrences[0].transform[0][3], 25.4);
        assert_eq!(
            codes(&p.losses),
            [("other-design-unresolved", 1), ("other-design-unread", 1), ("design-not-placed", 2)]
        );
        assert_eq!(p.losses[2].severity, "info");
        assert_eq!((p.occurrences_in_file, p.designs), (6, 2));
    }

    #[test]
    fn an_occurrence_its_parent_does_not_list_is_left_out_with_what_it_places() {
        let mut s = machine();
        s.occurrences[1].listed = false;
        s.losses.push(structure::Loss {
            code: "occurrence-unlisted",
            count: 1,
            message: String::new(),
        });
        s.components.push(component(9, "empty", 0));
        let p = plan(&[("a.f3d".into(), Ok(s))], 0, "file");
        assert_eq!(p.components.len(), 1);
        assert!(p.occurrences.is_empty());
        assert_eq!(
            codes(&p.losses),
            [
                ("occurrence-unlisted", 1),
                ("component-not-placed", 2),
                ("body-not-placed", 2),
                ("component-without-body-not-placed", 1),
                ("occurrence-not-reached", 2)
            ]
        );
        assert_eq!(p.losses[0].severity, "dropped");
        assert_eq!(p.losses[3].severity, "info");
    }

    #[test]
    fn what_the_timeline_removed_is_not_in_the_design_and_no_loss() {
        // the frame is removed with its two pins; a cover that nothing places stays a loss
        let mut s = machine();
        s.occurrences[1].listed = false;
        s.occurrences[1].removed = true;
        s.losses.push(structure::Loss {
            code: "occurrence-removed",
            count: 1,
            message: String::new(),
        });
        s.components.push(component(9, "cover", 1));
        let p = plan(&[("a.f3d".into(), Ok(s))], 0, "file");
        assert_eq!(p.components.len(), 1);
        assert!(p.occurrences.is_empty());
        assert_eq!(
            codes(&p.losses),
            [
                ("occurrence-removed", 1),
                ("component-not-placed", 1),
                ("body-not-placed", 1),
                ("component-removed", 2),
                ("body-removed", 2),
                ("occurrence-removed-with-component", 2)
            ]
        );
        let dropped: Vec<&str> = p.losses.iter().filter(|l| l.severity == "dropped").map(|l| l.code).collect();
        assert_eq!(dropped, ["component-not-placed", "body-not-placed"]);
        let read = Read { plan: p, ..Read::default() };
        let r = read.write().report;
        assert_eq!(r["totals"]["left_out"], json!({ "component-not-placed": 1, "body-not-placed": 1 }));
        assert_eq!(
            r["totals"]["removed"],
            json!({ "occurrence-removed": 1, "component-removed": 2, "body-removed": 2, "occurrence-removed-with-component": 2 })
        );
    }

    #[test]
    fn a_design_whose_structure_is_not_read_is_one_component() {
        let p = plan(&[("a.f3d".into(), Err("no design segment".into()))], 0, "file");
        assert_eq!(
            p.components,
            [Component { design: 0, id: None, name: "file".into() }]
        );
        assert_eq!(codes(&p.losses), [("structure-unread", 1)]);
        assert!(p.losses[0].message.contains("no design segment"));
        // read, but a blob object is not: which bodies are whose is not known
        let mut s = machine();
        s.blobs_read = false;
        let p = plan(&[("a.f3d".into(), Ok(s))], 0, "file");
        assert_eq!(p.components.len(), 1);
        assert!(p.occurrences.is_empty());
        assert_eq!(
            codes(&p.losses),
            [("occurrence-not-placed", 3), ("bodies-not-chosen", 1)]
        );
    }

    #[test]
    fn a_design_whose_streams_do_not_fit_unpacked_is_refused_with_the_numbers() {
        // (`Panther.f3d`: a stream of 0.5 MB in a file of 95 MB unpacks to 75 MB, and
        // SolidCraft ended the import for the plugin's memory)
        let bulk = vec![0u8; 6 << 20];
        let file = crate::zip::tests::archive(&[
            ("FusionAssetName[Active]/Design1/MetaStream.dat", b"meta"),
            ("FusionAssetName[Active]/Design1/BulkStream.dat", &bulk),
        ]);
        assert_eq!(structure::streams_unpacked(&file), (6 << 20) + 4);
        let size = file.len();
        let within = |memory: f64| Within {
            budget: budget::Design::new(&budget::Limits { memory, ..budget::Limits::PLUGIN }, size),
            memory: None,
            progress: Box::leak(Box::new(|_: usize, _: usize| true)),
        };
        let small = 16.0 * 1048576.0;
        let Err(Error::Unsupported(why)) = read_within(file.clone(), "big", &mut within(small)) else {
            panic!("read");
        };
        assert!(why.starts_with("the file is too large for the plugin: the streams that hold a design's components and occurrences unpack to 6 MB beside the 6 MB of the file's designs (it is estimated to take 6 MB of memory, and the plugin has 0 MB left of the 17 MB SolidCraft gives it)"), "{why}");
        // with room for them the design is read (here: streams that say nothing)
        let read = read_within(file, "big", &mut within(budget::Limits::PLUGIN.memory)).unwrap();
        assert_eq!(codes(&read.plan.losses), [("structure-unread", 1)]);
    }

    fn body(component: usize, name: &str) -> Body {
        Body {
            component,
            blob: format!("{name}.smb"),
            key: Some(0),
            record: 4,
            name: name.to_string(),
            solids: 1,
            faces: 6,
            tolerance: Tolerance::default(),
            step: format!("ISO-10303-21; /* {name} */ END-ISO-10303-21;"),
            alone: None,
            left_out: None,
            over_budget: false,
        }
    }

    #[test]
    fn the_report_names_every_body_where_its_occurrences_have_it() {
        let mut s = machine();
        // the frame turned a quarter about z: x → y
        s.occurrences[1].transform[0] = [0.0, -1.0, 0.0, 10.0];
        s.occurrences[1].transform[1] = [1.0, 0.0, 0.0, 0.0];
        let mut read = Read {
            plan: plan(&[("a.f3d".into(), Ok(s))], 0, "file"),
            bodies: vec![body(1, "frame"), body(2, "pin"), body(2, "pin")],
            ..Read::default()
        };
        // the pin is a body of three separate pieces: three bodies in SolidCraft at each place
        read.bodies[1].solids = 3;
        read.leave_out(2, "SolidCraft turns faces of the stored solid over");
        read.leave_out(2, "again");
        let w = read.write();
        let r = &w.report;
        assert_eq!(r["totals"]["bodies"], 2);
        assert_eq!(r["totals"]["bodies_placed"], 3);
        assert_eq!((&r["totals"]["solids"], &r["totals"]["solids_placed"]), (&json!(4), &json!(7)));
        assert_eq!(r["totals"]["placed"], 3);
        assert_eq!(r["totals"]["left_out"], json!({ "body-not-confirmed": 1 }));
        // per component its bodies written and left out (`status_colors`): the frame's
        // component holds one, the pin's one and lost one
        let counts: Vec<(usize, usize)> = w.components.iter().map(|&(_, kept, short)| (kept, short)).collect();
        assert_eq!(counts, [(1, 0), (1, 1)]);
        assert_eq!(
            r["totals"]["bodies_not_confirmed"],
            json!({ "SolidCraft turns faces of the stored solid over": 1 })
        );
        assert_eq!(r["parts"][1]["step"], "pin.step");
        assert_eq!(r["bodies_left_out"][0]["code"], NOT_CONFIRMED);
        let at: Vec<(String, u64, Value)> = r["instances"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["path"].as_str().unwrap().to_string(), i["part"].as_u64().unwrap(), i["translation_mm"].clone()))
            .collect();
        // a pin at x = 1 of the frame stands at y = 1 of the machine
        assert_eq!(
            at,
            [
                ("machine v2:1/frame:1".to_string(), 0, json!([10.0, 0.0, 0.0])),
                ("machine v2:1/frame:1/pin:1".to_string(), 1, json!([10.0, 1.0, 0.0])),
                ("machine v2:1/frame:1/pin:2".to_string(), 1, json!([10.0, 2.0, 0.0])),
            ]
        );
        assert_eq!(r["instances"][1]["rotation"], json!([[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]));
        assert_eq!(w.json["features"].as_array().unwrap().len(), 2);
        assert_eq!(w.json["occurrences"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn a_mirrored_occurrence_is_the_writers_loss_and_its_bodies_are_named() {
        let mut s = machine();
        s.occurrences[1].transform[2][2] = -1.0;
        let read = Read {
            plan: plan(&[("a.f3d".into(), Ok(s))], 0, "file"),
            bodies: vec![body(1, "frame")],
            ..Read::default()
        };
        let w = read.write();
        let codes: Vec<&str> = w.report["loss"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["code"].as_str().unwrap())
            .collect();
        assert_eq!(
            codes,
            [
                "occurrence-not-rigid",
                "occurrence-not-reached",
                "component-not-placed",
                "component-not-placed",
                "body-not-placed"
            ]
        );
        assert_eq!(w.report["totals"]["bodies"], 0);
        assert_eq!(w.report["bodies_left_out"][0]["code"], "component-not-placed");
        assert!(w.report["instances"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_design_past_the_default_open_limit_is_named_and_nothing_of_it_is_missing() {
        assert!(over_open_limit(256 << 20).is_none());
        let l = over_open_limit(278_574_888).expect("named");
        assert_eq!((l.code, l.severity, l.count), ("design-over-open-limit", "degraded", 1));
        assert!(l.message.starts_with("the design is 265 MB,") && l.message.contains("up to 256 MB"), "{}", l.message);
        assert_eq!(l.json()["code"], "design-over-open-limit");
    }
}
