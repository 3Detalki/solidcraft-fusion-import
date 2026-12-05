//! The features made in an assembly (docs/inventor/FORMAT.md section 8, "Features of the assembly"):
//! cuts, holes, chamfers and fillets through several parts, weld beads, the sketches and the
//! work geometry of the assembly itself, and the solids the assembly stores for the
//! occurrences its features changed (`AmBREPSegment`). Nothing of this is written into a
//! design yet: the importer names each feature as a loss item, and the check compares a
//! changed occurrence with the solid stored here (docs/inventor/MAPPING.md "Assemblies: features of
//! the assembly").

use std::collections::HashMap;

use crate::brep;
use crate::container::{Cursor, PartFile, RawNode};
use crate::layouts::{self, FeatureItemLayout};

pub const DESIGN_SEGMENT: &str = "AmDcSegment";
/// The segment of the design views (view representations).
pub const VIEW_SEGMENT: &str = "DesignViewSegment";
const VIEW_ROOT: &str = "328fc2ea";
const VIEW: &str = "9dc2a241";
const VIEW_KIND: &str = "8902b593";
const VIEW_ENTRY: &str = "d9980532";
const VIEW_VISIBILITY: &str = "71c22321";
const VIEW_PATH: &str = "216b3a55";
const VIEW_OF_OCCURRENCE: &str = "d4dde1f5";
pub const SOLID_SEGMENT: &str = "AmBREPSegment";

const LABEL: &str = "2b48a42b";
const FEATURE_ITEM: &str = "6b19c0d9";
const WELD_ITEM: &str = "2ebc1160";
const PATTERN_ITEM: &str = "b8e70bb5";
const SKETCH_ITEM: &str = "32c3dc38";
const WELD_FOLDER: &str = "26445303";
const WELDING_SYMBOL: &str = "d1de893f";
const FINISHES: &str = "39ddc933";
const FINISH: &str = "cba26fc8";
pub(crate) const UCS: &str = "4aca204d";
pub(crate) const WORK_PLANE: &str = "ce52df42";
pub(crate) const WORK_AXIS: &str = "8ef06c89";
pub(crate) const WORK_POINT: &str = "ce52df3e";
#[cfg(test)]
const PARTICIPANT: &str = "7f614712";
const PARTICIPANT_BODY: &str = "659be14e";
const APPLIED_IN: &str = "1f213de0";
const CONTEXT: &str = "375eaee5";
const BODY: &str = "90874d47";
const FEATURE: &str = "90874d91";
const MIRROR: &str = "fad9a9b5";
const RECTANGULAR: &str = "20673244";
const CIRCULAR: &str = "06977131";

/// What a feature of an assembly is, by the properties of its feature nodes (the rules of a
/// part's features) and by the item that lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Extrusion,
    Revolution,
    Hole,
    Fillet,
    Chamfer,
    FilletWeld,
    GrooveWeld,
    CosmeticWeld,
    RectangularPattern,
    CircularPattern,
    Mirror,
    /// A weld bead whose kind the properties do not tell.
    Weld,
    /// A pattern item without a feature node that tells which.
    Pattern,
    /// A feature whose kind the properties do not tell.
    Other,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Extrusion,
        Kind::Revolution,
        Kind::Hole,
        Kind::Fillet,
        Kind::Chamfer,
        Kind::FilletWeld,
        Kind::GrooveWeld,
        Kind::CosmeticWeld,
        Kind::RectangularPattern,
        Kind::CircularPattern,
        Kind::Mirror,
        Kind::Weld,
        Kind::Pattern,
        Kind::Other,
    ];

    /// The word Inventor's browser shows before the number (the English one).
    pub fn word(self) -> &'static str {
        match self {
            Kind::Extrusion => "Extrusion",
            Kind::Revolution => "Revolution",
            Kind::Hole => "Hole",
            Kind::Fillet => "Fillet",
            Kind::Chamfer => "Chamfer",
            Kind::FilletWeld => "Fillet Weld",
            Kind::GrooveWeld => "Groove Weld",
            Kind::CosmeticWeld => "Cosmetic Weld",
            Kind::RectangularPattern => "Rectangular Pattern",
            Kind::CircularPattern => "Circular Pattern",
            Kind::Mirror => "Mirror",
            Kind::Weld => "Weld",
            Kind::Pattern => "Pattern",
            Kind::Other => "Feature",
        }
    }

    /// What it does to bodies: `removes` material from the occurrences it names (the
    /// features of a plain assembly and a weldment's preparations and machining), `adds` a
    /// body of its own (a weld bead with a solid), or `none` (a cosmetic weld: an edge marked
    /// as welded).
    pub fn effect(self) -> &'static str {
        match self {
            Kind::FilletWeld | Kind::GrooveWeld | Kind::Weld => "adds",
            Kind::CosmeticWeld => "none",
            _ => "removes",
        }
    }
}

/// Where a feature stands in the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Directly in the assembly.
    Assembly,
    /// In a weldment's three folders.
    Preparations,
    Welds,
    Machining,
}

impl Group {
    pub fn word(self) -> &'static str {
        match self {
            Group::Assembly => "assembly",
            Group::Preparations => "preparations",
            Group::Welds => "welds",
            Group::Machining => "machining",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub kind: Kind,
    pub group: Group,
    /// The number after the kind in the name the browser shows (`Hole 3`), counted per kind.
    pub number: u32,
    /// The name the user gave it; none: the browser shows the kind and the number, in the
    /// language of the program.
    pub renamed: Option<String>,
    /// The header flags of its item (not decoded).
    pub flags: u32,
    /// The occurrences it is applied to: paths of occurrence ids from this assembly down.
    pub participants: Vec<Vec<u32>>,
    /// How many of its browser children are sketches.
    pub sketches: usize,
}

impl Feature {
    /// The name as the browser shows it (English kind word when it was not renamed).
    pub fn name(&self) -> String {
        match &self.renamed {
            Some(n) => n.clone(),
            None => format!("{} {}", self.kind.word(), self.number),
        }
    }
}

/// Geometry of the assembly itself that shapes nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// `work plane`, `work axis`, `work point`, `UCS`, `sketch`, `welding symbol`, `finish`.
    pub what: &'static str,
    /// The stored name; empty when the user did not rename it (a sketch).
    pub name: String,
    /// A work plane, axis or point after the origin's: where it stands, or why that does not
    /// read; none for the other kinds.
    pub work: Option<Result<Work, String>>,
}

impl Reference {
    pub fn named(what: &'static str, name: String) -> Reference {
        Reference {
            what,
            name,
            work: None,
        }
    }
}

/// Where a work plane, axis or point of the assembly stands: mm, in the coordinates of the
/// assembly file (FORMAT.md "The assembly's own work planes, axes and points").
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WorkGeometry {
    /// Its origin and two unit directions square to each other (normal = x_dir × y_dir).
    Plane {
        origin: [f64; 3],
        x_dir: [f64; 3],
        y_dir: [f64; 3],
    },
    /// A point on it and its unit direction.
    Axis {
        point: [f64; 3],
        direction: [f64; 3],
    },
    Point([f64; 3]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Work {
    pub geometry: WorkGeometry,
    /// The file shows it: it has the flag [`layouts::WORK_SHOWN`], and the active design
    /// view neither names it nor hides its kind ([`ViewHides`]).
    pub shown: bool,
    /// It is hidden by the document's setting for its kind alone (Object Visibility): the
    /// item itself is not switched off.
    pub by_kind: bool,
}

/// What the active design view of an assembly file hides of the file's own work planes, axes
/// and points (FORMAT.md "What a design view hides").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewHides {
    /// The bits of the kinds it hides (`layouts::VIEW_HIDES_*` among them).
    pub kinds: u32,
    /// The `index` of each node of the assembly it hides by name.
    pub items: Vec<u32>,
}

/// What the active view hides, from the nodes of the view segment of a file saved by the
/// release `year`: the view whose name the root has. None when there is no such view (the
/// master view, a file without views): nothing is known beyond the items' own flags.
pub fn view_hides(dv: &[RawNode], year: u32) -> Option<ViewHides> {
    let pad = FeatureItemLayout::for_year(year).content_pad;
    let get = |number: u32| {
        dv.get((number as usize).checked_sub(1)?)
            .filter(|n| n.number == number)
    };
    let root = dv.iter().find(|n| n.type_id == VIEW_ROOT)?;
    let mut r = R::at(&root.data, 6);
    let views = r.list()?;
    let active = r.0.text16().ok()?;
    let members = views.iter().find_map(|&v| {
        let v = get(v).filter(|v| v.type_id == VIEW)?;
        let mut r = R::at(&v.data, 6);
        (r.0.text16().ok()? == active).then(|| r.list())?
    })?;
    let mut out = ViewHides::default();
    for n in members.iter().filter_map(|&m| get(m)) {
        match n.type_id.as_str() {
            VIEW_KIND => {
                out.kinds |= R::at(&n.data, layouts::VIEW_KIND_AT).u32().unwrap_or(0);
            }
            VIEW_ENTRY => {
                let form = layouts::VIEW_ENTRY_FORM_AT + pad;
                if R::at(&n.data, form).0.u16().ok() == Some(layouts::VIEW_ENTRY_OWN_NODE) {
                    let at = form + layouts::VIEW_ENTRY_INDEX_AFTER_FORM;
                    out.items.extend(R::at(&n.data, at).u32());
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Which occurrences the active design view of an assembly file hides (FORMAT.md "Which
/// occurrences a view hides").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OccurrenceHides {
    /// Each hidden occurrence: ids from this assembly down through its sub-assemblies. An
    /// occurrence below a hidden one is not listed again.
    pub hidden: Vec<Vec<u32>>,
    /// Visibility nodes of the view whose occurrence does not read.
    pub unread: usize,
}

/// The occurrences the active view hides, from the nodes of the view segment of a file saved
/// by the release `year`: its visibility nodes with the value that hides, those under its
/// nodes for the views of sub-assemblies too. None when the root names no view of the file
/// (the master view, a file without views): nothing is hidden as far as the file says.
pub fn occurrence_hides(dv: &[RawNode], year: u32) -> Option<OccurrenceHides> {
    let get = |number: u32| {
        dv.get((number as usize).checked_sub(1)?)
            .filter(|n| n.number == number)
    };
    let root = dv.iter().find(|n| n.type_id == VIEW_ROOT)?;
    let mut r = R::at(&root.data, 6);
    let views = r.list()?;
    let active = r.0.text16().ok()?;
    let members = views.iter().find_map(|&v| {
        let v = get(v).filter(|v| v.type_id == VIEW)?;
        let mut r = R::at(&v.data, 6);
        (r.0.text16().ok()? == active).then(|| r.list())?
    })?;
    let inline = year >= layouts::VIEW_PATH_INLINE_FROM;
    // the path at the node's place for it, and the cursor after it
    let path = |n: &RawNode| -> Option<(Vec<u32>, usize)> {
        let mut r = R::at(&n.data, layouts::VIEW_PATH_AT);
        let ids = if inline {
            r.list()?
        } else {
            let p = get(r.reference()?).filter(|p| p.type_id == VIEW_PATH)?;
            R::at(&p.data, layouts::VIEW_PATH_AT).list()?
        };
        (!ids.is_empty()).then_some((ids, r.0.pos))
    };
    let mut out = OccurrenceHides::default();
    let mut todo: Vec<(u32, usize)> = members.iter().map(|&m| (m, 0)).collect();
    let mut seen = 0usize;
    while let Some((m, depth)) = todo.pop() {
        seen += 1;
        let Some(n) = get(m) else { continue };
        match n.type_id.as_str() {
            VIEW_VISIBILITY => match path(n) {
                Some((ids, at)) => match n.data.get(at) {
                    Some(&v) if v == layouts::VIEW_OCCURRENCE_HIDDEN => out.hidden.push(ids),
                    Some(_) => {}
                    None => out.unread += 1,
                },
                None => out.unread += 1,
            },
            // the view of a sub-assembly's own file that an occurrence shows: after its
            // path the view's name, then (not in the oldest releases) what is set below it
            VIEW_OF_OCCURRENCE if depth < 64 && seen < 1_000_000 => {
                let Some((_, at)) = path(n) else { continue };
                let mut r = R::at(&n.data, at);
                if r.0.text16().is_err() {
                    continue;
                }
                if let Some(children) = r.list() {
                    todo.extend(children.into_iter().map(|c| (c, depth + 1)));
                }
            }
            _ => {}
        }
    }
    // shortest first, each once, none below another
    out.hidden.sort();
    out.hidden.dedup();
    let all = std::mem::take(&mut out.hidden);
    for p in all {
        if !out.hidden.iter().any(|h| p.starts_with(h)) {
            out.hidden.push(p);
        }
    }
    Some(out)
}

/// [`occurrence_hides`] of the assembly file `data`; None too when its view segment does not
/// read.
pub fn read_occurrence_hides(data: &[u8]) -> Option<OccurrenceHides> {
    let file = PartFile::open_segments(data, None, &[VIEW_SEGMENT]).ok()?;
    let dv = file.segment(VIEW_SEGMENT).ok().flatten()?;
    occurrence_hides(&dv, file.release.year)
}

/// An occurrence that features of the assembly changed, and the solid stored for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    /// The occurrence: ids from this assembly down through its sub-assemblies.
    pub path: Vec<u32>,
    /// The `index` of its body node; the descriptor of `AmBREPSegment` with it names the
    /// body in the stream.
    pub index: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Features {
    /// In the browser's order.
    pub features: Vec<Feature>,
    pub reference: Vec<Reference>,
    pub changed: Vec<Changed>,
    /// Whether the assembly is a weldment (it has the three folders).
    pub weldment: bool,
    /// Entries of the feature kinds that did not read: (node number, type, why).
    pub unread: Vec<(u32, String, String)>,
}

impl Features {
    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
            && self.reference.is_empty()
            && self.changed.is_empty()
            && self.unread.is_empty()
    }
}

struct R<'a>(Cursor<'a>);

impl<'a> R<'a> {
    fn at(data: &'a [u8], pos: usize) -> R<'a> {
        R(Cursor { data, pos })
    }
    fn u32(&mut self) -> Option<u32> {
        self.0.u32().ok()
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.0.skip(n).ok()
    }
    fn reference(&mut self) -> Option<u32> {
        self.u32().map(|v| v & 0x7FFF_FFFF)
    }
    fn list(&mut self) -> Option<Vec<u32>> {
        let kind = self.0.u16().ok()?;
        self.0.u16().ok()?;
        let count = self.u32()? as usize;
        if count > 100_000 {
            return None;
        }
        if count > 0 {
            self.skip(match kind {
                2 | 6 => 8,
                8 => 4,
                _ => 0,
            })?;
        }
        (0..count).map(|_| self.reference()).collect()
    }
}

pub(crate) struct Nodes<'a> {
    pub(crate) nodes: &'a [RawNode],
    pub(crate) l: FeatureItemLayout,
}

impl<'a> Nodes<'a> {
    pub(crate) fn get(&self, number: u32) -> Option<&'a RawNode> {
        let n = self.nodes.get((number as usize).checked_sub(1)?)?;
        (n.number == number).then_some(n)
    }
    fn type_of(&self, number: u32) -> &'a str {
        self.get(number).map_or("", |n| n.type_id.as_str())
    }
    /// Header A: (first attribute, flags, parent, index).
    pub(crate) fn head(&self, n: &RawNode) -> Option<(u32, u32, u32, u32)> {
        let mut r = R::at(&n.data, 6);
        let first = r.reference()?;
        let flags = r.u32()?;
        r.skip(self.l.content_pad)?;
        Some((first, flags, r.reference()?, r.u32()?))
    }
    /// The label of `n`: (children, name); none when it has no label.
    pub(crate) fn label(&self, n: &RawNode) -> Option<(Vec<u32>, String)> {
        let label = self.get(self.head(n)?.0).filter(|l| l.type_id == LABEL)?;
        let mut r = R::at(&label.data, layouts::LABEL_POSITION_AT + self.l.content_pad);
        r.u32()?;
        let children = r.list()?;
        Some((children, r.0.text16().ok()?))
    }
    /// The occurrence path of a context node.
    fn path(&self, context: u32) -> Option<Vec<u32>> {
        let c = self.get(context).filter(|c| c.type_id == CONTEXT)?;
        let mut r = R::at(&c.data, layouts::CONTEXT_TEXT_AT + self.l.content_pad);
        r.0.text16().ok()?;
        r.0.text16()
            .ok()?
            .split(':')
            .map(|id| id.parse().ok())
            .collect()
    }
    /// The properties of a feature node `90874d91`: header AS, a u32, the list.
    fn properties(&self, n: &RawNode) -> Option<Vec<u32>> {
        R::at(&n.data, 22 + self.l.content_pad + 8).list()
    }
}

/// The geometry of a work plane, axis or point of the assembly itself (the layout of a
/// constraint side's copy whose context is 0), saved by the release `year`.
pub(crate) fn work_of(
    n: &RawNode,
    (flags, index): (u32, u32),
    view: Option<&ViewHides>,
    year: u32,
) -> Result<Work, String> {
    let l = layouts::ConstraintLayout::for_year(year);
    let b = &n.data;
    let start = 22 + l.content_pad + l.header_pad;
    let floats = |at: Option<usize>, count: usize| -> Option<Vec<f64>> {
        let mut r = R::at(b, at?);
        (0..count)
            .map(|_| r.0.f64().ok().filter(|v| v.is_finite()))
            .collect()
    };
    let mm = |v: &[f64]| {
        [
            v[0] * layouts::ASSEMBLY_MM_PER_UNIT,
            v[1] * layouts::ASSEMBLY_MM_PER_UNIT,
            v[2] * layouts::ASSEMBLY_MM_PER_UNIT,
        ]
    };
    let norm = |v: [f64; 3]| -> Option<[f64; 3]> {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
    };
    match R::at(b, start + 4).reference() {
        Some(0) => {}
        Some(_) => return Err("it names a context: not geometry of the assembly itself".into()),
        None => return Err("the node is too short".into()),
    }
    let geometry = match n.type_id.as_str() {
        WORK_PLANE => {
            let v = floats(b.len().checked_sub(layouts::COPY_PLANE_BACK), 9)
                .ok_or("its numbers do not read")?;
            let x = norm([v[3], v[4], v[5]]).ok_or("its plane has no first direction")?;
            let y = [v[6], v[7], v[8]];
            let d = x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
            // square to the first direction (they are in every file seen)
            let y = norm([y[0] - d * x[0], y[1] - d * x[1], y[2] - d * x[2]])
                .ok_or("its plane has no second direction")?;
            WorkGeometry::Plane {
                origin: mm(&v[0..3]),
                x_dir: x,
                y_dir: y,
            }
        }
        WORK_AXIS => {
            let v = floats(b.len().checked_sub(layouts::COPY_LINE_BACK), 6)
                .ok_or("its numbers do not read")?;
            WorkGeometry::Axis {
                point: mm(&v[0..3]),
                direction: norm([v[3], v[4], v[5]]).ok_or("its axis has no direction")?,
            }
        }
        WORK_POINT => WorkGeometry::Point(mm(&floats(
            Some(start + layouts::WORK_POINT_AT + l.extra),
            3,
        )
        .ok_or("its numbers do not read")?)),
        other => return Err(format!("not a work plane, axis or point ({other})")),
    };
    let kind = match geometry {
        WorkGeometry::Plane { .. } => layouts::VIEW_HIDES_USER_PLANES,
        WorkGeometry::Axis { .. } => layouts::VIEW_HIDES_USER_AXES,
        WorkGeometry::Point(_) => layouts::VIEW_HIDES_USER_POINTS,
    };
    // the item's own state first: its flag, and the view naming it
    let own = flags & layouts::WORK_SHOWN != 0 && !view.is_some_and(|v| v.items.contains(&index));
    let by_kind = own && view.is_some_and(|v| v.kinds & kind != 0);
    Ok(Work {
        geometry,
        shown: own && !by_kind,
        by_kind,
    })
}

/// The kind of a feature from one of its feature nodes.
fn kind_of(nodes: &Nodes<'_>, n: &RawNode, weld: bool) -> Kind {
    match n.type_id.as_str() {
        RECTANGULAR => return Kind::RectangularPattern,
        CIRCULAR => return Kind::CircularPattern,
        MIRROR => return Kind::Mirror,
        _ => {}
    }
    let fallback = if weld { Kind::Weld } else { Kind::Other };
    let Some(properties) = nodes.properties(n) else {
        return fallback;
    };
    let t = |i: usize| properties.get(i).map_or("", |&p| nodes.type_of(p));
    match (t(0), weld) {
        ("729abe28", false) if t(2) == "ce52df40" => Kind::Extrusion,
        ("729abe28", false) if t(2) == "8ef06c89" => Kind::Revolution,
        ("43cd7c11", false) => Kind::Hole,
        ("1b48e9da", false) => Kind::Fillet,
        ("90874d51", false) if t(4) == "7daa0032" => Kind::Chamfer,
        ("90874d51", true) => Kind::CosmeticWeld,
        ("24bcb2f1", true) if t(1) == "24bcb2f1" && t(2) == BODY => Kind::GrooveWeld,
        ("24bcb2f1", true) if t(2) == "24bcb2f1" => Kind::FilletWeld,
        _ => fallback,
    }
}

/// The features of the assembly whose design segment has the nodes `dc`, saved by the
/// release `year`.
pub fn read_nodes(dc: &[RawNode], year: u32) -> Features {
    read_nodes_in(dc, None, year)
}

/// As [`read_nodes`], with what the file's active design view hides ([`view_hides`]).
pub fn read_nodes_in(dc: &[RawNode], view: Option<&ViewHides>, year: u32) -> Features {
    let nodes = Nodes {
        nodes: dc,
        l: FeatureItemLayout::for_year(year),
    };
    let mut out = Features::default();
    let Some(root) = nodes.get(1) else { return out };
    let Some((top, _)) = nodes.label(root) else {
        return out;
    };
    // per holder: the feature nodes it owns and the occurrences they are applied to
    let mut owned: HashMap<u32, Vec<&RawNode>> = HashMap::new();
    let mut applied: HashMap<u32, Vec<Vec<u32>>> = HashMap::new();
    for n in dc {
        match n.type_id.as_str() {
            FEATURE | MIRROR | RECTANGULAR | CIRCULAR => {
                if let Some((_, _, parent, _)) = nodes.head(n) {
                    owned.entry(parent).or_default().push(n);
                }
            }
            APPLIED_IN => {
                let mut r = R::at(&n.data, layouts::APPLIED_IN_HOLDER_AT);
                if let (Some(holder), Some(context)) = (r.reference(), r.reference()) {
                    if let Some(path) = nodes.path(context) {
                        let paths = applied.entry(holder).or_default();
                        if !paths.contains(&path) {
                            paths.push(path);
                        }
                    }
                }
            }
            PARTICIPANT_BODY => {
                let read = || -> Option<Changed> {
                    let mut r = R::at(
                        &n.data,
                        nodes.l.head_a() + layouts::PARTICIPANT_BODY_LIST_AT,
                    );
                    r.list()?;
                    let path = nodes.path(r.reference()?)?;
                    // a list of kind 6 with one entry: a number and the body node
                    let mut rest = R::at(r.0.data, r.0.pos);
                    rest.skip(layouts::PARTICIPANT_BODY_REF_AT)?;
                    let body = nodes.get(rest.reference()?).filter(|b| b.type_id == BODY)?;
                    Some(Changed {
                        path,
                        index: nodes.head(body)?.3,
                    })
                };
                match read() {
                    Some(c) => out.changed.push(c),
                    None => out.unread.push((
                        n.number,
                        n.type_id.clone(),
                        "the participant's body does not read".into(),
                    )),
                }
            }
            _ => {}
        }
    }
    let item = |n: &RawNode, group: Group, out: &mut Features| {
        let weld = n.type_id == WELD_ITEM;
        let read = || -> Option<Feature> {
            let (_, flags, _, _) = nodes.head(n)?;
            let mut r = R::at(&n.data, nodes.l.head_a() + layouts::FEATURE_ITEM_HOLDER_AT);
            let holder = r.reference()?;
            let number = r.u32()?;
            let (children, name) = nodes.label(n).unwrap_or_default();
            let kind = match owned.get(&holder).and_then(|f| f.first()) {
                Some(f) => kind_of(&nodes, f, weld),
                None if n.type_id == PATTERN_ITEM => Kind::Pattern,
                None if weld => Kind::Weld,
                None => Kind::Other,
            };
            Some(Feature {
                kind,
                group,
                number,
                renamed: (!name.is_empty()).then_some(name),
                flags,
                participants: applied.get(&holder).cloned().unwrap_or_default(),
                sketches: children
                    .iter()
                    .filter(|&&c| nodes.type_of(c) == SKETCH_ITEM)
                    .count(),
            })
        };
        match read() {
            Some(f) => out.features.push(f),
            None => out.unread.push((
                n.number,
                n.type_id.clone(),
                "the feature item does not read".into(),
            )),
        }
    };
    let named = |n: &RawNode| nodes.label(n).map(|l| l.1).unwrap_or_default();
    // the origin's planes, axes and point come first; work geometry of the user follows
    let (mut planes, mut axes, mut points) = (0, 0, 0);
    for &c in &top {
        let Some(n) = nodes.get(c) else { continue };
        let reference = |what: &'static str, out: &mut Features| {
            out.reference.push(Reference::named(what, named(n)))
        };
        let work = |what: &'static str, out: &mut Features| {
            let read = nodes
                .head(n)
                .ok_or_else(|| "its header does not read".to_string())
                .and_then(|h| work_of(n, (h.1, h.3), view, year));
            out.reference.push(Reference {
                what,
                name: named(n),
                work: Some(read),
            });
        };
        match n.type_id.as_str() {
            WORK_PLANE => {
                planes += 1;
                if planes > layouts::ORIGIN_PLANES {
                    work("work plane", &mut out);
                }
            }
            WORK_AXIS => {
                axes += 1;
                if axes > layouts::ORIGIN_AXES {
                    work("work axis", &mut out);
                }
            }
            WORK_POINT => {
                points += 1;
                if points > layouts::ORIGIN_POINTS {
                    work("work point", &mut out);
                }
            }
            UCS => reference("UCS", &mut out),
            SKETCH_ITEM => reference("sketch", &mut out),
            FEATURE_ITEM | PATTERN_ITEM | WELD_ITEM => item(n, Group::Assembly, &mut out),
            FINISHES => {
                for &f in &nodes.label(n).map(|l| l.0).unwrap_or_default() {
                    if let Some(f) = nodes.get(f).filter(|f| f.type_id == FINISH) {
                        out.reference.push(Reference::named("finish", named(f)));
                    }
                }
            }
            WELD_FOLDER => {
                out.weldment = true;
                let group = match nodes.head(n).map(|h| h.1 & layouts::WELD_FOLDER_MASK) {
                    Some(layouts::WELD_FOLDER_PREPARATIONS) => Group::Preparations,
                    Some(layouts::WELD_FOLDER_WELDS) => Group::Welds,
                    Some(layouts::WELD_FOLDER_MACHINING) => Group::Machining,
                    _ => Group::Assembly,
                };
                for &f in &nodes.label(n).map(|l| l.0).unwrap_or_default() {
                    let Some(f) = nodes.get(f) else { continue };
                    match f.type_id.as_str() {
                        FEATURE_ITEM | PATTERN_ITEM | WELD_ITEM => item(f, group, &mut out),
                        SKETCH_ITEM => out.reference.push(Reference::named("sketch", named(f))),
                        WELDING_SYMBOL => out
                            .reference
                            .push(Reference::named("welding symbol", named(f))),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    // sketches a feature consumed stand below it
    for f in &out.features {
        for _ in 0..f.sketches {
            out.reference
                .push(Reference::named("sketch", String::new()));
        }
    }
    out
}

/// The features of the assembly file `data`; an error when its design segment does not read.
pub fn read(data: &[u8]) -> Result<Features, String> {
    let file = PartFile::open_segments(data, None, &[DESIGN_SEGMENT, VIEW_SEGMENT])
        .map_err(|e| e.to_string())?;
    if file.release.year < layouts::FEATURE_ITEMS_FROM {
        return Err(format!(
            "the feature nodes are not decoded for release {}",
            file.release.year
        ));
    }
    let dc = file
        .segment(DESIGN_SEGMENT)
        .map_err(|e| format!("{DESIGN_SEGMENT} does not read ({e})"))?
        .ok_or("no design segment (AmDcSegment)")?;
    // a view segment that does not read leaves the items' own flags
    let view = file
        .segment(VIEW_SEGMENT)
        .ok()
        .flatten()
        .and_then(|dv| view_hides(&dv, file.release.year));
    Ok(read_nodes_in(&dc, view.as_ref(), file.release.year))
}

/// A body of the assembly's solid segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    /// The `index` of its body node in the design segment ([`Changed::index`]).
    pub index: u32,
    /// The descriptor's kind byte: 0 a solid.
    pub kind: u8,
    /// The body, or why it cannot be carried over.
    pub solid: Result<brep::Solid, Vec<String>>,
}

/// Every body the assembly file `data` stores in its solid segment, read as a part's stored
/// solid is (the same node types and stream); empty when it stores none.
pub fn stored(data: &[u8]) -> Result<Vec<Stored>, String> {
    let file = PartFile::open_segments(data, None, &[SOLID_SEGMENT]).map_err(|e| e.to_string())?;
    let Some(nodes) = file
        .segment(SOLID_SEGMENT)
        .map_err(|e| format!("{SOLID_SEGMENT} does not read ({e})"))?
    else {
        return Ok(Vec::new());
    };
    Ok(stored_in(&nodes))
}

/// As [`stored`], of the bodies whose node index is in `indices` only.
pub fn stored_among(data: &[u8], indices: &[u32]) -> Result<Vec<Stored>, String> {
    let file = PartFile::open_segments(data, None, &[SOLID_SEGMENT]).map_err(|e| e.to_string())?;
    let nodes = file
        .segment(SOLID_SEGMENT)
        .map_err(|e| format!("{SOLID_SEGMENT} does not read ({e})"))?;
    let Some(nodes) = nodes else {
        return Ok(Vec::new());
    };
    Ok(stored_of(&nodes, Some(indices)))
}

/// [`stored`] of the nodes of the solid segment.
pub fn stored_in(nodes: &[RawNode]) -> Vec<Stored> {
    stored_of(nodes, None)
}

/// [`stored_in`], of the bodies with these node indices only (none: all).
fn stored_of(nodes: &[RawNode], indices: Option<&[u32]>) -> Vec<Stored> {
    let descriptors: Vec<(u32, u8, i32)> = nodes
        .iter()
        .filter(|n| n.type_id == brep::BODY_NODE)
        .filter_map(|n| layouts::body_descriptor(&n.data))
        .filter(|(index, _, _)| indices.is_none_or(|wanted| wanted.contains(index)))
        .collect();
    if descriptors.is_empty() {
        return Vec::new();
    }
    let node = nodes.iter().find(|n| n.type_id == brep::SOLID_NODE);
    let parsed = node
        .ok_or_else(|| vec![format!("no solid node in {SOLID_SEGMENT}")])
        .and_then(|n| {
            brep::Parsed::of(&n.data)
                .map(|p| (n, p))
                .map_err(|b| b.reasons)
        });
    descriptors
        .into_iter()
        .map(|(index, kind, id)| {
            let solid = match &parsed {
                Err(why) => Err(why.clone()),
                Ok(_) if id == -1 => Err(vec!["the descriptor names no body".to_string()]),
                Ok((n, p)) => brep::read_in(p, &n.data, &[id]).map_err(|b| b.reasons),
            };
            Stored { index, kind, solid }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Node bytes written by hand.
    #[derive(Default, Clone)]
    struct B(Vec<u8>);

    impl B {
        fn u32(mut self, v: u32) -> B {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn r(self, n: u32) -> B {
            self.u32(n | 0x8000_0000)
        }
        fn zeros(mut self, n: usize) -> B {
            self.0.extend(std::iter::repeat_n(0, n));
            self
        }
        fn text(mut self, t: &str) -> B {
            let units: Vec<u16> = t.encode_utf16().collect();
            self = self.u32(units.len() as u32);
            for u in units {
                self.0.extend(u.to_le_bytes());
            }
            self
        }
        fn list(mut self, kind: u16, items: &[u32]) -> B {
            self.0.extend(kind.to_le_bytes());
            self.0.extend(0x3000u16.to_le_bytes());
            self = self.u32(items.len() as u32);
            if !items.is_empty() {
                self = self.zeros(if kind == 8 { 4 } else { 8 });
            }
            items.iter().fold(self, |b, &i| b.r(i))
        }
        /// The list of kind 6 with one entry that names a participant's body node.
        fn body(mut self, node: u32) -> B {
            self.0.extend(6u16.to_le_bytes());
            self.0.extend(0x3000u16.to_le_bytes());
            self.u32(1).zeros(8).u32(2).r(node)
        }
        /// Header A of a release without "C": 6 bytes, first attribute, flags, parent, index.
        fn head(first: u32, flags: u32, parent: u32, index: u32) -> B {
            let b = B::default().zeros(6);
            let b = if first == 0 { b.u32(0) } else { b.r(first) };
            let b = b.u32(flags);
            let b = if parent == 0 { b.u32(0) } else { b.r(parent) };
            b.u32(index)
        }
    }

    fn label(children: &[u32], name: &str) -> B {
        B::default()
            .zeros(layouts::LABEL_POSITION_AT)
            .u32(1)
            .list(2, children)
            .text(name)
    }

    fn item(label: u32, holder: u32, number: u32, participants: &[u32]) -> B {
        B::head(label, 0x504200, 1, 0)
            .u32(0xFFFF_FFFF)
            .r(90)
            .r(holder)
            .u32(number)
            .list(2, participants)
    }

    fn feature(holder: u32, properties: &[u32]) -> B {
        B::head(0, 0x6200, holder, 0)
            .u32(0)
            .u32(0)
            .list(2, properties)
    }

    fn context(path: &str) -> B {
        B::default()
            .zeros(layouts::CONTEXT_TEXT_AT)
            .text("DCx")
            .text(path)
            .zeros(2)
    }

    /// A weldment: a hole in the machining folder applied to two occurrences (one inside a
    /// sub-assembly), a fillet weld, a cosmetic weld renamed by the user, a welding symbol,
    /// a work plane after the origin's three and a sketch that no feature uses.
    fn weldment() -> Vec<RawNode> {
        let nodes: Vec<(&str, B)> = vec![
            ("90874d46", B::head(2, 0x40, 0, 0)),                 // 1 root
            (LABEL, label(&[3, 4, 5, 6, 8, 10, 12, 14, 30], "")), // 2
            (WORK_PLANE, B::head(31, 0x20200, 1, 0)),             // 3 origin
            (WORK_PLANE, B::head(31, 0x20200, 1, 0)),             // 4 origin
            (WORK_PLANE, B::head(31, 0x20200, 1, 0)),             // 5 origin
            (WORK_PLANE, B::head(7, 0x200, 1, 0)),                // 6 the user's
            (LABEL, label(&[], "Work Plane1")),                   // 7
            (
                WELD_FOLDER,
                B::head(9, layouts::WELD_FOLDER_PREPARATIONS | 0x200, 1, 0),
            ), // 8
            (LABEL, label(&[], "")),                              // 9
            (
                WELD_FOLDER,
                B::head(11, layouts::WELD_FOLDER_WELDS | 0x200, 1, 0),
            ), // 10
            (LABEL, label(&[16, 18, 20], "")),                    // 11
            (
                WELD_FOLDER,
                B::head(13, layouts::WELD_FOLDER_MACHINING | 0x200, 1, 0),
            ), // 12
            (LABEL, label(&[22], "")),                            // 13
            (SKETCH_ITEM, B::head(15, 0x100200, 1, 0)),           // 14
            (LABEL, label(&[], "Layout")),                        // 15
            (WELD_ITEM, item(17, 40, 1, &[])),                    // 16 fillet weld
            (LABEL, label(&[], "")),                              // 17
            (WELD_ITEM, item(19, 41, 2, &[])),                    // 18 cosmetic weld
            (LABEL, label(&[], "Seam")),                          // 19
            (WELDING_SYMBOL, B::head(21, 0x24200, 1, 0)),         // 20
            (LABEL, label(&[], "Welding Symbol 1")),              // 21
            (FEATURE_ITEM, item(23, 42, 3, &[24, 24])),           // 22 hole
            (LABEL, label(&[24, 26], "")),                        // 23
            (PARTICIPANT, B::head(25, 0x240, 1, 0)),              // 24
            (LABEL, label(&[], "")),                              // 25
            (SKETCH_ITEM, B::head(27, 0x1500200, 1, 0)),          // 26 consumed
            (LABEL, label(&[], "")),                              // 27
            (CONTEXT, context("2")),                              // 28
            (CONTEXT, context("16:10")),                          // 29
            ("ae1c96c9", B::head(31, 0xa00200, 1, 0)),            // 30 end
            (LABEL, label(&[], "")),                              // 31
            (BODY, B::head(0, 0x3004200, 1, 199)),                // 32
            (BODY, B::head(0, 0x3004200, 1, 205)),                // 33
            // participant bodies: FFFFFFFF, list node, 0, 1, the participant, the context, (2, body)
            (
                PARTICIPANT_BODY,
                B::head(0, 0x4200, 1, 0)
                    .u32(0xFFFF_FFFF)
                    .r(90)
                    .u32(0)
                    .u32(1)
                    .list(2, &[24])
                    .r(28)
                    .body(32),
            ), // 34
            (
                PARTICIPANT_BODY,
                B::head(0, 0x4200, 1, 0)
                    .u32(0xFFFF_FFFF)
                    .r(90)
                    .u32(0)
                    .u32(1)
                    .list(2, &[24])
                    .r(29)
                    .body(33),
            ), // 35
            ("24bcb2f1", B::default()),            // 36 face collection
            ("90874d51", B::default()),            // 37 edge collection
            ("43cd7c11", B::default()),            // 38 hole kind
            ("90874d26", B::default()),            // 39 parameter
            ("90874d63", B::head(0, 0, 0, 0)),     // 40 holder of the fillet weld
            ("90874d63", B::head(0, 0, 0, 0)),     // 41 of the cosmetic weld
            ("90874d63", B::head(0, 0, 0, 0)),     // 42 of the hole
            (FEATURE, feature(40, &[36, 39, 36])), // 43
            (FEATURE, feature(41, &[37, 39])),     // 44
            (FEATURE, feature(42, &[38, 39])),     // 45 the hole in occurrence 2
            (FEATURE, feature(42, &[38, 39])),     // 46 and in 16:10
            (
                APPLIED_IN,
                B::default()
                    .zeros(layouts::APPLIED_IN_HOLDER_AT)
                    .r(42)
                    .r(28)
                    .u32(0),
            ), // 47
            (
                APPLIED_IN,
                B::default()
                    .zeros(layouts::APPLIED_IN_HOLDER_AT)
                    .r(42)
                    .r(29)
                    .u32(0),
            ), // 48
        ];
        nodes
            .into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    #[test]
    fn the_browser_order_gives_the_features_with_kind_number_and_name() {
        let f = read_nodes(&weldment(), 2019);
        assert!(f.weldment && f.unread.is_empty(), "{:?}", f.unread);
        let shown: Vec<(String, &str, &str, &str)> = f
            .features
            .iter()
            .map(|x| (x.name(), x.kind.word(), x.group.word(), x.kind.effect()))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("Fillet Weld 1".to_string(), "Fillet Weld", "welds", "adds"),
                ("Seam".to_string(), "Cosmetic Weld", "welds", "none"),
                ("Hole 3".to_string(), "Hole", "machining", "removes"),
            ]
        );
        assert_eq!(f.features[1].renamed.as_deref(), Some("Seam"));
        assert_eq!(f.features[2].participants, vec![vec![2], vec![16, 10]]);
        assert_eq!(f.features[2].sketches, 1);
    }

    #[test]
    fn the_changed_occurrences_name_their_bodies() {
        let f = read_nodes(&weldment(), 2019);
        assert_eq!(
            f.changed,
            vec![
                Changed {
                    path: vec![2],
                    index: 199
                },
                Changed {
                    path: vec![16, 10],
                    index: 205
                }
            ]
        );
    }

    #[test]
    fn work_geometry_after_the_origin_sketches_and_symbols_are_reference_geometry() {
        let f = read_nodes(&weldment(), 2019);
        let shown: Vec<(&str, &str)> = f
            .reference
            .iter()
            .map(|r| (r.what, r.name.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("work plane", "Work Plane1"),
                ("welding symbol", "Welding Symbol 1"),
                ("sketch", "Layout"),
                ("sketch", "")
            ]
        );
    }

    fn floats(mut b: B, v: &[f64]) -> B {
        for x in v {
            b.0.extend(x.to_le_bytes());
        }
        b
    }

    /// A work node of the assembly itself as release `year` writes it: header A, `H` bytes,
    /// a u32, the context (0), 4 bytes and from 2018 4 more; then `tail`.
    fn work_node(year: u32, flags: u32, tail: impl Fn(B) -> B) -> B {
        let l = layouts::ConstraintLayout::for_year(year);
        let b = B::head(31, flags, 1, 40)
            .zeros(l.header_pad)
            .u32(0x0080_2000)
            .u32(0)
            .zeros(4 + l.extra);
        tail(b)
    }

    /// The root's work plane, axis and point after the origin's give their numbers in mm (the
    /// file's cm), unit directions and whether they are shown; the origin's are left out.
    #[test]
    fn work_geometry_reads_where_the_file_has_it() {
        for year in [2013, 2019] {
            // a plane through (89.6, 12.7, 0) cm spanned by -z and (-0.5, 0.866, 0): the last 72 bytes
            let plane = work_node(year, 0x24200, |b| {
                floats(
                    b.zeros(10),
                    &[89.6, 12.7, 0.0, 0.0, 0.0, -1.0, -0.5, 0.75f64.sqrt(), 0.0],
                )
            });
            // an axis: point and direction (not of unit length), then one byte
            let axis = work_node(year, 0x24200, |b| {
                floats(b.zeros(10), &[67.6, 0.0, 0.0, 0.0, 0.0, 2.0]).zeros(1)
            });
            // a point right after the context, hidden (no 0x4000)
            let point = work_node(year, 0x20200, |b| floats(b, &[1.0, 2.0, 3.0]).zeros(16));
            // a plane that names a context is a copy, not geometry of the assembly
            let copy = B::head(31, 0x24200, 1, 41)
                .zeros(layouts::ConstraintLayout::for_year(year).header_pad)
                .u32(0)
                .r(9)
                .zeros(80);
            let origin = || work_node(year, 0x20200, |b| b.zeros(80));
            let nodes: Vec<(&str, B)> = vec![
                ("90874d46", B::head(2, 0x40, 0, 0)),
                (LABEL, label(&[3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], "")),
                (WORK_PLANE, origin()),
                (WORK_PLANE, origin()),
                (WORK_PLANE, origin()),
                (WORK_AXIS, origin()),
                (WORK_AXIS, origin()),
                (WORK_AXIS, origin()),
                (WORK_POINT, origin()),
                (WORK_PLANE, plane),
                (WORK_AXIS, axis),
                (WORK_POINT, point),
                (WORK_PLANE, copy),
            ];
            let nodes: Vec<RawNode> = nodes
                .into_iter()
                .enumerate()
                .map(|(i, (t, b))| RawNode {
                    number: i as u32 + 1,
                    type_id: t.to_string(),
                    data: b.0,
                })
                .collect();
            let f = read_nodes(&nodes, year);
            let work: Vec<&Result<Work, String>> = f
                .reference
                .iter()
                .map(|r| r.work.as_ref().unwrap())
                .collect();
            assert_eq!(work.len(), 4, "{year}");
            let Ok(Work {
                geometry:
                    WorkGeometry::Plane {
                        origin,
                        x_dir,
                        y_dir,
                    },
                shown: true,
                by_kind: false,
            }) = work[0]
            else {
                panic!("{year}: {:?}", work[0])
            };
            assert!(
                (origin[0] - 896.0).abs() < 1e-9
                    && (origin[1] - 127.0).abs() < 1e-9
                    && x_dir == &[0.0, 0.0, -1.0],
                "{year}"
            );
            assert!(
                (y_dir[0] + 0.5).abs() < 1e-12 && (y_dir[1] - 0.75f64.sqrt()).abs() < 1e-12,
                "{year}"
            );
            assert_eq!(
                work[1],
                &Ok(Work {
                    geometry: WorkGeometry::Axis {
                        point: [676.0, 0.0, 0.0],
                        direction: [0.0, 0.0, 1.0]
                    },
                    shown: true,
                    by_kind: false
                }),
                "{year}"
            );
            assert_eq!(
                work[2],
                &Ok(Work {
                    geometry: WorkGeometry::Point([10.0, 20.0, 30.0]),
                    shown: false,
                    by_kind: false
                }),
                "{year}"
            );
            assert_eq!(
                work[3],
                &Err("it names a context: not geometry of the assembly itself".to_string()),
                "{year}"
            );
        }
    }

    /// The nodes of a view segment: the root names the active view `active`; the view
    /// `Default` hides the kinds `kinds` and the nodes `items`, the view `Other` the user's
    /// planes. An entry is written as release `year` writes it.
    fn views(year: u32, active: &str, kinds: &[u32], items: &[u32]) -> Vec<RawNode> {
        let head = |index: u16| {
            let mut b = B::default().zeros(4);
            b.0.extend(index.to_le_bytes());
            b
        };
        let entry = |form: u16, index: u32| {
            let b = if year >= 2024 {
                head(0).list(2, &[])
            } else {
                head(0).u32(0)
            };
            let mut b = b.zeros(1);
            b.0.extend(form.to_le_bytes());
            let b = b.u32(1).u32(index);
            if year >= 2018 {
                b.u32(0)
            } else {
                b
            }
        };
        let mut nodes: Vec<(&str, B)> = vec![
            (VIEW_ROOT, head(1).list(2, &[2, 3]).text(active)),
            (VIEW, B::default()),
            (VIEW, head(3).text("Other").list(2, &[4, 5]).zeros(6)),
            ("08823621", head(4).zeros(100)),
            (VIEW_KIND, head(5).u32(layouts::VIEW_HIDES_USER_PLANES)),
        ];
        let first = nodes.len() as u32 + 1;
        for &k in kinds {
            nodes.push((VIEW_KIND, head(6).u32(k)));
        }
        for &i in items {
            nodes.push((VIEW_ENTRY, entry(layouts::VIEW_ENTRY_OWN_NODE, i)));
        }
        // an entry of another form (something inside a part) names no node of the assembly
        nodes.push((VIEW_ENTRY, entry(0x0500, 77)));
        let members: Vec<u32> = (first..=nodes.len() as u32).collect();
        nodes[1].1 = head(2).text("Default").list(2, &members).zeros(6);
        nodes
            .into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    /// The active view is the one whose name the root has: it gives the kinds it hides and
    /// the nodes it names, in the entry layout of each release; a root name without a view
    /// (the master view) gives nothing.
    #[test]
    fn the_active_view_says_what_it_hides() {
        for year in [2013, 2019, 2024] {
            assert_eq!(
                view_hides(&views(year, "Default", &[0x1, 0x10, 0x200], &[50, 9]), year),
                Some(ViewHides {
                    kinds: 0x211,
                    items: vec![50, 9]
                }),
                "{year}"
            );
            assert_eq!(
                view_hides(&views(year, "Other", &[0x10], &[50]), year),
                Some(ViewHides {
                    kinds: layouts::VIEW_HIDES_USER_PLANES,
                    items: vec![]
                }),
                "{year}"
            );
            assert_eq!(
                view_hides(&views(year, "Default", &[], &[]), year),
                Some(ViewHides::default()),
                "{year}"
            );
            assert_eq!(
                view_hides(&views(year, "Master", &[0x10], &[50]), year),
                None
            );
        }
        assert_eq!(view_hides(&[], 2019), None);
    }

    /// The nodes of a view segment whose view `Default` has, in the layout of release `year`:
    /// visibility nodes for the occurrences `[1]` (hidden), `[2]` (shown), `[3, 7]` (hidden)
    /// and `[1, 4]` (shown, below a hidden one), a node of another property for `[5]`, and
    /// the node of the view `Open` of the sub-assembly `[3]` with a hidden `[3, 8]` and a
    /// node for the view of `[3, 9]` below it that hides `[3, 9, 2]`; the view `Other`
    /// hides `[6]`.
    fn occurrence_views(year: u32, active: &str) -> Vec<RawNode> {
        let head = || B::default().zeros(6);
        let inline = year >= layouts::VIEW_PATH_INLINE_FROM;
        let mut nodes: Vec<(&str, B)> = vec![
            (VIEW_ROOT, head().list(2, &[2, 3]).text(active)),
            (VIEW, B::default()),
            (VIEW, B::default()),
        ];
        // a node of type `t` that names `path`, with `rest` after it
        fn named(nodes: &mut Vec<(&'static str, B)>, inline: bool, t: &'static str, path: &[u32], rest: B) -> u32 {
            let b = B::default().zeros(6);
            let mut b = if inline {
                b.list(2, path)
            } else {
                nodes.push((VIEW_PATH, B::default().zeros(6).list(2, path).zeros(28)));
                b.r(nodes.len() as u32)
            };
            b.0.extend(rest.0);
            nodes.push((t, b));
            nodes.len() as u32
        }
        let byte = |v: u8| B(vec![v]);
        let mut members = Vec::new();
        for (path, value) in [(&[1u32][..], 0u8), (&[2], 1), (&[3, 7], 0), (&[1, 4], 1)] {
            members.push(named(&mut nodes, inline, VIEW_VISIBILITY, path, byte(value)));
        }
        members.push(named(&mut nodes, inline, "47c98a81", &[5], byte(0)));
        let deep = named(&mut nodes, inline, VIEW_VISIBILITY, &[3, 9, 2], byte(0));
        let inner = named(&mut nodes, inline, VIEW_OF_OCCURRENCE, &[3, 9], B::default().text("In").list(2, &[deep]).zeros(1));
        let below = named(&mut nodes, inline, VIEW_VISIBILITY, &[3, 8], byte(0));
        let rest = B::default().text("Open").list(2, &[below, inner]).zeros(1);
        members.push(named(&mut nodes, inline, VIEW_OF_OCCURRENCE, &[3], rest));
        // a sub-assembly's view in the oldest releases: nothing after its name
        members.push(named(&mut nodes, inline, VIEW_OF_OCCURRENCE, &[2], B::default().text("Default")));
        let other = named(&mut nodes, inline, VIEW_VISIBILITY, &[6], byte(0));
        nodes[1].1 = head().text("Default").list(2, &members).zeros(6);
        nodes[2].1 = head().text("Other").list(2, &[other]).zeros(6);
        nodes
            .into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    /// The active view hides the occurrences whose visibility nodes have the value 0, at any
    /// depth and below the nodes of sub-assemblies' views, in the layout of each release;
    /// one below a hidden occurrence is not listed again.
    #[test]
    fn the_active_view_says_which_occurrences_it_hides() {
        for year in [2013, 2019, 2023, 2024, 2027] {
            assert_eq!(
                occurrence_hides(&occurrence_views(year, "Default"), year),
                Some(OccurrenceHides {
                    hidden: vec![vec![1], vec![3, 7], vec![3, 8], vec![3, 9, 2]],
                    unread: 0
                }),
                "{year}"
            );
            assert_eq!(
                occurrence_hides(&occurrence_views(year, "Other"), year).map(|h| h.hidden),
                Some(vec![vec![6]]),
                "{year}"
            );
            assert_eq!(occurrence_hides(&occurrence_views(year, "Master"), year), None);
            // a visibility node cut before its value is counted, not guessed
            let mut cut = occurrence_views(year, "Other");
            let last = cut.len() - 1;
            cut[last].data.pop();
            assert_eq!(
                occurrence_hides(&cut, year),
                Some(OccurrenceHides {
                    hidden: vec![],
                    unread: 1
                }),
                "{year}"
            );
        }
        assert_eq!(occurrence_hides(&[], 2019), None);
    }

    /// A work plane, axis or point is shown when it has its flag, the active view does not
    /// name it and does not hide its kind; one hidden by its kind alone is told apart.
    #[test]
    fn the_view_hides_work_geometry_by_item_and_by_kind() {
        let year = 2019;
        let indexed = |mut b: B, index: u32| {
            b.0[18..22].copy_from_slice(&index.to_le_bytes());
            b
        };
        let plane = |flags: u32, index: u32| {
            indexed(
                work_node(year, flags, |b| {
                    floats(b.zeros(10), &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
                }),
                index,
            )
        };
        let axis = |index: u32| {
            indexed(
                work_node(year, 0x24200, |b| {
                    floats(b.zeros(10), &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).zeros(1)
                }),
                index,
            )
        };
        let point = |index: u32| {
            indexed(
                work_node(year, 0x24200, |b| floats(b, &[1.0, 2.0, 3.0]).zeros(16)),
                index,
            )
        };
        let origin = || work_node(year, 0x20200, |b| b.zeros(80));
        let nodes: Vec<(&str, B)> = vec![
            ("90874d46", B::head(2, 0x40, 0, 0)),
            (
                LABEL,
                label(&[3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], ""),
            ),
            (WORK_PLANE, origin()),
            (WORK_PLANE, origin()),
            (WORK_PLANE, origin()),
            (WORK_AXIS, origin()),
            (WORK_AXIS, origin()),
            (WORK_AXIS, origin()),
            (WORK_POINT, origin()),
            (WORK_PLANE, plane(0x24200, 50)),
            (WORK_PLANE, plane(0x24200, 51)),
            (WORK_PLANE, plane(0x20200, 52)),
            (WORK_AXIS, axis(53)),
            (WORK_AXIS, axis(54)),
            (WORK_POINT, point(55)),
        ];
        let nodes: Vec<RawNode> = nodes
            .into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect();
        let states = |view: Option<&ViewHides>| -> Vec<(bool, bool)> {
            read_nodes_in(&nodes, view, year)
                .reference
                .iter()
                .map(|r| {
                    let w = r.work.as_ref().unwrap().as_ref().unwrap();
                    (w.shown, w.by_kind)
                })
                .collect()
        };
        let (shown, item, kind) = ((true, false), (false, false), (false, true));
        // no view: the flag alone
        assert_eq!(states(None), [shown, shown, item, shown, shown, shown]);
        // the view names plane 50 and axis 54 and hides the axes: the named axis is hidden
        // one by one, the other by its kind
        let view = ViewHides {
            kinds: layouts::VIEW_HIDES_USER_AXES | 0x1 | 0x200,
            items: vec![50, 54],
        };
        assert_eq!(states(Some(&view)), [item, shown, item, kind, item, shown]);
        // every kind of work geometry off: what was shown is hidden by its kind
        let all = ViewHides {
            kinds: 0x1e3f,
            items: vec![50],
        };
        assert_eq!(states(Some(&all)), [item, kind, item, kind, kind, kind]);
    }

    #[test]
    fn an_assembly_without_features_gives_nothing() {
        let nodes: Vec<RawNode> = weldment()
            .into_iter()
            .take(2)
            .map(|mut n| {
                if n.number == 2 {
                    n.data = label(&[], "").0;
                }
                n
            })
            .collect();
        assert!(read_nodes(&nodes, 2019).is_empty());
        assert!(read_nodes(&[], 2019).is_empty());
    }

    #[test]
    fn descriptors_name_the_bodies_and_a_missing_stream_is_a_reason() {
        let mut d = vec![0u8; 23];
        d[layouts::BODY_INDEX_AT..layouts::BODY_INDEX_AT + 4]
            .copy_from_slice(&199u32.to_le_bytes());
        d[layouts::BODY_ID_AT..layouts::BODY_ID_AT + 4].copy_from_slice(&126i32.to_le_bytes());
        let nodes = vec![RawNode {
            number: 1,
            type_id: brep::BODY_NODE.into(),
            data: d,
        }];
        let stored = stored_in(&nodes);
        assert_eq!(stored.len(), 1);
        assert_eq!((stored[0].index, stored[0].kind), (199, 0));
        assert_eq!(
            stored[0].solid.as_ref().err().map(|e| e[0].as_str()),
            Some("no solid node in AmBREPSegment")
        );
        assert!(stored_in(&[]).is_empty());
    }
}
