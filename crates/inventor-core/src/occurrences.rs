//! The occurrences of one assembly (docs/inventor/FORMAT.md section 8, "Occurrences"; docs/inventor/MAPPING.md
//! "Assemblies: occurrences and placement"): for each placed instance its name, the document
//! it places, where it stands and its flags, as a flat list. Sub-assemblies are files with
//! lists of their own; [`Placement::then`] composes through them.

use crate::assembly::{self, Block, Document};
use crate::container::{PartFile, RawNode};
use crate::geom::V3;
use crate::layouts::{self, AssemblyLayout, OccurrenceLayout};
use crate::Error;
use std::collections::HashMap;

pub const OCCURRENCE: &str = "90874d61";
pub const COMPONENT: [&str; 2] = ["90874d60", "06dcefa9"];
/// The record of a weldment's occurrence that stands for its weld beads, in place of a
/// component record (FORMAT.md "Features of the assembly": none elsewhere).
pub const BEAD_RECORD: &str = "33f69125";
pub const BOX: &str = "cb072b3b";
pub const LABEL: &str = "2b48a42b";
pub const PATTERN_ELEMENT: &str = "889e21c1";
pub const PLACEMENT: &str = "232792bc";
pub const BROWSER_ENTRY: &str = "767a2031";
/// The classes of a browser entry that stands for an occurrence.
pub const BROWSER_CLASSES: [&str; 2] = ["AmPartInstEntry", "AmAssmInstEntry"];

/// Flag bits of an occurrence node.
pub const SUPPRESSED: u32 = 0x0000_0100;
/// Presumed: not checked against a file whose state is known.
pub const GROUNDED: u32 = 0x0200_0000;
pub const PATTERN: u32 = 0x0400_0000;

/// How far a rotation's rows may be from unit length and from square to each other.
const RIGID: f64 = 1e-6;

/// A rigid placement: a point `p` of the placed document (a column vector, mm, in the
/// document's own coordinates) stands in the assembly at `rotation · p + translation`;
/// `rotation[i]` is row `i` of the matrix, `translation` is in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub rotation: [V3; 3],
    pub translation: V3,
}

impl Placement {
    pub const IDENTITY: Placement = Placement {
        rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        translation: [0.0; 3],
    };

    pub fn apply(&self, p: V3) -> V3 {
        let r = &self.rotation;
        let t = &self.translation;
        std::array::from_fn(|i| r[i][0] * p[0] + r[i][1] * p[1] + r[i][2] * p[2] + t[i])
    }

    /// `inner` first, then `self`: the placement of a document placed by `inner` in a
    /// sub-assembly that `self` places.
    pub fn then(&self, inner: &Placement) -> Placement {
        let a = &self.rotation;
        let b = &inner.rotation;
        let rotation = std::array::from_fn(|i| {
            std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j])
        });
        let moved = self.apply(inner.translation);
        Placement {
            rotation,
            translation: moved,
        }
    }

    pub fn determinant(&self) -> f64 {
        let r = &self.rotation;
        r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
            - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
            + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
    }

    /// The largest difference between `rotation · rotationᵀ` and the unit matrix: 0 for a
    /// rotation or a mirror image.
    pub fn off_rigid(&self) -> f64 {
        let r = &self.rotation;
        let mut worst: f64 = 0.0;
        for i in 0..3 {
            for j in 0..3 {
                let dot = r[i][0] * r[j][0] + r[i][1] * r[j][1] + r[i][2] * r[j][2];
                worst = worst.max((dot - if i == j { 1.0 } else { 0.0 }).abs());
            }
        }
        worst
    }

    /// A mirror image: orthonormal with determinant −1.
    pub fn mirrored(&self) -> bool {
        self.determinant() < 0.0
    }
}

/// Which document an occurrence places.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    /// The entry of [`Document::references`] with this index.
    Reference(usize),
    /// None: the file says so (a weld bead, a wire of a harness, a virtual component).
    NoDocument,
    /// Not known, and why.
    Unknown(String),
}

/// Where a name comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameFrom {
    /// The browser's entry: the name as the browser showed it.
    Browser,
    /// The occurrence's label.
    Label,
    /// The name stored in the occurrence's block of `UFRxDoc`.
    Block,
    /// Made by the default rule (display name or file name without extension, `:`, instance
    /// number); presumed.
    Default,
    None,
}

impl NameFrom {
    pub fn text(self) -> &'static str {
        match self {
            NameFrom::Browser => "browser",
            NameFrom::Label => "label",
            NameFrom::Block => "block",
            NameFrom::Default => "default rule (presumed)",
            NameFrom::None => "none",
        }
    }
}

/// The names an occurrence has in the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Names {
    pub browser: Option<String>,
    pub label: Option<String>,
    pub block: Option<String>,
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    /// The occurrence id: the number that joins its records.
    pub id: u32,
    pub name: String,
    pub name_from: NameFrom,
    pub names: Names,
    pub placed: Placed,
    /// The number after the colon in the default name.
    pub instance: u32,
    /// Where it stands, or why that is not known.
    pub placement: Result<Placement, String>,
    /// The flags of its node in the design segment; none when it has no such node.
    pub flags: Option<u32>,
    /// The pattern element that names it: (the pattern's node, the element's number).
    pub pattern: Option<(u32, u32)>,
    /// `[min, max]` (mm) of the placed document's bodies in its own coordinates, as the
    /// assembly stores it; none when it stores no box.
    pub stored_box: Option<[V3; 2]>,
    /// Whether its record is a [`BEAD_RECORD`]: the file marks it as a weldment's occurrence
    /// that stands for the weld beads.
    pub weld_beads: bool,
}

impl Occurrence {
    pub fn suppressed(&self) -> Option<bool> {
        self.flags.map(|f| f & SUPPRESSED != 0)
    }
    /// Presumed ([`GROUNDED`]).
    pub fn grounded(&self) -> Option<bool> {
        self.flags.map(|f| f & GROUNDED != 0)
    }
    pub fn pattern_element(&self) -> Option<bool> {
        self.flags.map(|f| f & PATTERN != 0)
    }
}

/// An assembly: its document and its occurrences, or why they cannot be read.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembly {
    pub document: Document,
    pub occurrences: Result<Vec<Occurrence>, String>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at.checked_add(2)?)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at.checked_add(4)?)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}
fn f64_at(b: &[u8], at: usize) -> Option<f64> {
    b.get(at..at.checked_add(8)?)
        .map(|x| f64::from_le_bytes(x.try_into().unwrap()))
}
fn ref_at(b: &[u8], at: usize) -> Option<u32> {
    u32_at(b, at).map(|v| v & 0x7FFF_FFFF)
}
fn back(b: &[u8], n: usize) -> Option<usize> {
    b.len().checked_sub(n)
}
fn text16_at(b: &[u8], at: usize) -> Option<String> {
    let n = u32_at(b, at)? as usize;
    let bytes = b.get(at + 4..(at + 4).checked_add(n.checked_mul(2)?)?)?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

/// The text16 that ends at `end`: the only length whose count stands before its characters
/// (a text holds no character 0). Answers the text and where it starts.
fn text16_before(b: &[u8], end: usize) -> Option<(String, usize)> {
    for n in 0..=600usize {
        let start = end.checked_sub(4 + 2 * n)?;
        if u32_at(b, start)? as usize == n {
            return text16_at(b, start).map(|t| (t, start));
        }
    }
    None
}

/// After a list (u16 kind, u16, u32 count, and with entries 8 bytes and the references).
fn after_list(b: &[u8], at: usize) -> Option<usize> {
    let count = u32_at(b, at + 4)? as usize;
    let end = at
        + 8
        + if count > 0 {
            8usize.checked_add(count.checked_mul(4)?)?
        } else {
            0
        };
    (end <= b.len()).then_some(end)
}

/// The first three rows of a 4 × 4 matrix written as two masks and the cells they leave open
/// (docs/inventor/FORMAT.md "`232792bc` placement"): u16 `ones`, u16 `zeros` at `at`, then one f64 per
/// cell in neither. Also where the bytes after it start.
pub fn masked_matrix(b: &[u8], at: usize) -> Option<([f64; 12], usize)> {
    let (ones, zeros) = (u16_at(b, at)?, u16_at(b, at + 2)?);
    let mut at = at + 4;
    let mut m = [0.0f64; 12];
    for (i, cell) in m.iter_mut().enumerate() {
        *cell = match (zeros >> i & 1 == 1, ones >> i & 1 == 1) {
            (true, true) => -1.0,
            (true, false) => 0.0,
            (false, true) => 1.0,
            (false, false) => {
                let v = f64_at(b, at)?;
                at += 8;
                v
            }
        };
    }
    Some((m, at))
}

/// The matrix of a placement node and the numbers at its end: (placement or why not,
/// occurrence id, index).
fn placement(
    b: &[u8],
    layout: &OccurrenceLayout,
) -> Option<(Result<Placement, String>, u32, Option<u32>)> {
    let id = u32_at(b, back(b, layout.placement_id_back)?)?;
    let index = match layout.placement_index_back {
        Some(n) => Some(u32_at(b, back(b, n)?)?),
        None => None,
    };
    let masks = |at: usize| -> Option<(u16, u16)> {
        let (ones, zeros) = (u16_at(b, at)?, u16_at(b, at + 2)?);
        // the last row of the matrix is 0 0 0 1
        (zeros & 0xF000 == 0x7000 && ones & 0xF000 == 0x8000).then_some((ones, zeros))
    };
    // u32 0, u16, reference; one node of a file holds four more bytes before the masks
    let Some((at, _)) = [10usize, 14]
        .into_iter()
        .find_map(|at| masks(at).map(|m| (at, m)))
    else {
        return Some((
            Err("the matrix of its placement does not read".into()),
            id,
            index,
        ));
    };
    let Some((m, _)) = masked_matrix(b, at) else {
        return Some((
            Err("the matrix of its placement does not read".into()),
            id,
            index,
        ));
    };
    let k = layouts::ASSEMBLY_MM_PER_UNIT;
    let p = Placement {
        rotation: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
        translation: [m[3] * k, m[7] * k, m[11] * k],
    };
    let off = p.off_rigid();
    let placed = if m.iter().all(|v| v.is_finite()) && off <= RIGID {
        Ok(p)
    } else {
        Err(format!(
            "its placement is not rigid (rows off unit length or square by {off:.3e})"
        ))
    };
    Some((placed, id, index))
}

struct Node {
    number: u32,
    flags: u32,
    index: u32,
    label: Option<String>,
    id: Option<u32>,
    stored_box: Option<[V3; 2]>,
}

/// The box of a box node, mm; none when it holds none.
fn stored_box(b: &[u8], layout: &OccurrenceLayout) -> Option<[V3; 2]> {
    let at = after_list(b, 14 + layout.content_pad)? + layouts::BOX_ZEROS;
    if *b.get(at)? != 1 {
        return None;
    }
    let mut v = [0.0f64; 6];
    for (i, x) in v.iter_mut().enumerate() {
        *x = f64_at(b, at + 1 + 8 * i)? * layouts::ASSEMBLY_MM_PER_UNIT;
    }
    // an empty box: +max, −max
    let real =
        v.iter().all(|x| x.is_finite() && x.abs() < 1e12) && (0..3).all(|i| v[i] <= v[i + 3]);
    real.then_some([[v[0], v[1], v[2]], [v[3], v[4], v[5]]])
}

/// The names of the browser's occurrence entries by occurrence id.
fn browser_names(browser: &[RawNode]) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for n in browser.iter().filter(|n| n.type_id == BROWSER_ENTRY) {
        let b = &n.data;
        if !b.ends_with(&layouts::BROWSER_END) {
            continue;
        }
        let Some(id_at) = back(b, layouts::BROWSER_ID_BACK) else {
            continue;
        };
        let Some(id) = u32_at(b, id_at) else { continue };
        for gap in layouts::BROWSER_CLASS_GAPS {
            let Some(end) = id_at.checked_sub(gap) else {
                continue;
            };
            let Some((class, start)) = text16_before(b, end) else {
                continue;
            };
            if !BROWSER_CLASSES.contains(&class.as_str()) {
                continue;
            }
            if let Some((name, _)) = text16_before(b, start) {
                out.entry(id).or_insert(name);
            }
            break;
        }
    }
    out
}

/// The default name: the reference's display name (else its file name without extension),
/// `:`, the instance number.
pub fn default_name(reference: &assembly::Reference, instance: u32) -> String {
    let stem = match reference.file_name.rfind('.') {
        Some(dot) if dot > 0 => &reference.file_name[..dot],
        _ => reference.file_name.as_str(),
    };
    let base = if reference.display_name.is_empty() {
        stem
    } else {
        reference.display_name.as_str()
    };
    format!("{base}:{instance}")
}

/// The occurrences from the document's blocks and the nodes of the design segment
/// (`AmDcSegment`), the placement segment (`AmRxSegment`) and the browser segment.
pub fn join(
    document: &Document,
    blocks: &[Block],
    layout: &OccurrenceLayout,
    dc: &[RawNode],
    rx: &[RawNode],
    browser: &[RawNode],
) -> Vec<Occurrence> {
    let c = layout.content_pad;
    let by_number: HashMap<u32, &RawNode> = dc.iter().map(|n| (n.number, n)).collect();
    let mut nodes: HashMap<u32, Node> = HashMap::new();
    for n in dc.iter().filter(|n| n.type_id == OCCURRENCE) {
        let b = &n.data;
        let (Some(first), Some(flags), Some(index)) =
            (ref_at(b, 6), u32_at(b, 10), u32_at(b, 18 + c))
        else {
            continue;
        };
        let label = by_number
            .get(&first)
            .filter(|l| l.type_id == LABEL)
            .and_then(|l| text16_at(&l.data, after_list(&l.data, 30 + c)?))
            .filter(|t| !t.is_empty());
        nodes.insert(
            n.number,
            Node {
                number: n.number,
                flags,
                index,
                label,
                id: None,
                stored_box: None,
            },
        );
    }
    for n in dc
        .iter()
        .filter(|n| COMPONENT.contains(&n.type_id.as_str()))
    {
        let b = &n.data;
        if !b.ends_with(&layouts::COMPONENT_END) {
            continue;
        }
        let at = |n| back(b, n);
        let (Some(occurrence), Some(box_node), Some(id)) = (
            at(layouts::COMPONENT_OCCURRENCE_BACK).and_then(|a| ref_at(b, a)),
            at(layouts::COMPONENT_BOX_BACK).and_then(|a| ref_at(b, a)),
            at(layouts::COMPONENT_ID_BACK).and_then(|a| u32_at(b, a)),
        ) else {
            continue;
        };
        if let Some(node) = nodes.get_mut(&occurrence) {
            node.id = Some(id);
            node.stored_box = by_number
                .get(&box_node)
                .filter(|x| x.type_id == BOX)
                .and_then(|x| stored_box(&x.data, layout));
        }
    }
    // the occurrence ids a weldment's bead record names (its occurrence node beside it)
    let mut bead_ids: Vec<u32> = Vec::new();
    for n in dc.iter().filter(|n| n.type_id == BEAD_RECORD) {
        let b = &n.data;
        let occurrence = back(b, layouts::BEAD_RECORD_OCCURRENCE_BACK).and_then(|a| ref_at(b, a));
        if let (Some(o), Some(id)) = (
            occurrence,
            back(b, layouts::BEAD_RECORD_ID_BACK).and_then(|a| u32_at(b, a)),
        ) {
            if nodes.contains_key(&o) {
                bead_ids.push(id);
            }
        }
    }
    let mut patterns: HashMap<u32, (u32, u32)> = HashMap::new();
    for n in dc.iter().filter(|n| n.type_id == PATTERN_ELEMENT) {
        let b = &n.data;
        let (Some(element), Some(count)) = (u32_at(b, 6), u32_at(b, 18)) else {
            continue;
        };
        let count = count as usize;
        let first = 22 + if count > 0 { 8 } else { 0 };
        let Some(pattern) = count.checked_mul(4).and_then(|n| ref_at(b, first + n)) else {
            continue;
        };
        for k in 0..count {
            if let Some(occurrence) = ref_at(b, first + 4 * k) {
                patterns.entry(occurrence).or_insert((pattern, element));
            }
        }
    }
    let by_index: HashMap<u32, &Node> = nodes.values().map(|n| (n.index, n)).collect();
    let by_id: HashMap<u32, &Node> = nodes
        .values()
        .filter_map(|n| n.id.map(|id| (id, n)))
        .collect();
    // placements by occurrence id, with the node of the design segment each belongs to
    let mut places: Vec<(u32, Result<Placement, String>, Option<&Node>)> = Vec::new();
    for n in rx.iter().filter(|n| n.type_id == PLACEMENT) {
        let Some((placed, id, index)) = placement(&n.data, layout) else {
            continue;
        };
        let node = match index {
            Some(i) => by_index
                .get(&i)
                .filter(|n| n.id.is_none_or(|own| own == id))
                .or(by_id.get(&id)),
            None => by_id.get(&id),
        };
        places.push((id, placed, node.copied()));
    }
    let place_of: HashMap<u32, usize> = places
        .iter()
        .enumerate()
        .rev()
        .map(|(i, p)| (p.0, i))
        .collect();
    let reference_of: HashMap<u32, usize> = document
        .references
        .iter()
        .map(|r| (r.id, r.index))
        .collect();
    let shown = browser_names(browser);

    let build = |id: u32, block: Option<&Block>, place: Option<usize>| -> Occurrence {
        let node = match place {
            Some(i) => places[i].2,
            None => by_id.get(&id).copied(),
        };
        let placed = match block {
            None => Placed::Unknown("no block of the document stream names this occurrence".into()),
            Some(b) if b.reference_id == 0 => Placed::NoDocument,
            Some(b) => match reference_of.get(&b.reference_id) {
                Some(&i) => Placed::Reference(i),
                None => Placed::Unknown(format!(
                    "its block names reference {} and the list has none with that number",
                    b.reference_id
                )),
            },
        };
        let instance = block.map_or(0, |b| b.instance);
        let names = Names {
            browser: shown.get(&id).cloned(),
            label: node.and_then(|n| n.label.clone()),
            block: block.map(|b| b.name.clone()).filter(|n| !n.is_empty()),
            default: match &placed {
                Placed::Reference(i) => Some(default_name(&document.references[*i], instance)),
                _ => None,
            },
        };
        let (name, name_from) = [
            (&names.browser, NameFrom::Browser),
            (&names.label, NameFrom::Label),
            (&names.block, NameFrom::Block),
            (&names.default, NameFrom::Default),
        ]
        .into_iter()
        .find_map(|(n, from)| n.clone().map(|n| (n, from)))
        .unwrap_or((String::new(), NameFrom::None));
        Occurrence {
            id,
            name,
            name_from,
            names,
            placed,
            instance,
            placement: match place {
                Some(i) => places[i].1.clone(),
                None => Err("the file holds no placement for it".into()),
            },
            flags: node.map(|n| n.flags),
            pattern: node.and_then(|n| patterns.get(&n.number).copied()),
            stored_box: node.and_then(|n| n.stored_box),
            weld_beads: bead_ids.contains(&id),
        }
    };

    let mut out = Vec::new();
    let mut used = vec![false; places.len()];
    for b in blocks.iter().filter(|b| b.is_occurrence()) {
        let place = place_of.get(&b.occurrence_id).copied();
        if let Some(i) = place {
            used[i] = true;
        }
        out.push(build(b.occurrence_id, Some(b), place));
    }
    for i in 0..places.len() {
        if !used[i] && place_of.get(&places[i].0) == Some(&i) {
            out.push(build(places[i].0, None, Some(i)));
        }
    }
    out
}

/// The document and the occurrences of the assembly in `data`.
pub fn read(data: &[u8]) -> Result<Assembly, Error> {
    let document = assembly::read(data)?;
    let occurrences = occurrences_of(data, &document);
    Ok(Assembly {
        document,
        occurrences,
    })
}

fn occurrences_of(data: &[u8], document: &Document) -> Result<Vec<Occurrence>, String> {
    let blocks = document
        .blocks
        .as_ref()
        .map_err(|why| format!("the blocks after the list of references do not read ({why})"))?;
    let layout = AssemblyLayout::for_year(document.year)
        .occurrences
        .ok_or_else(|| {
            format!(
                "the occurrence nodes are not decoded for release {}",
                document.year
            )
        })?;
    // the three segments alone: an assembly file holds far more (33 MB in one of the corpus),
    // and the plugin's memory is 128 MiB
    let file = PartFile::open_segments(
        data,
        None,
        &["AmDcSegment", "AmRxSegment", "AmBrowserSegment"],
    )
    .map_err(|e| e.to_string())?;
    let segment = |name: &str| -> Result<Option<Vec<RawNode>>, String> {
        file.segment(name)
            .map_err(|e| format!("{name} does not read ({e})"))
    };
    let dc = segment("AmDcSegment")?.ok_or("no design segment (AmDcSegment)")?;
    let rx = segment("AmRxSegment")?.ok_or("no placement segment (AmRxSegment)")?;
    // without the browser the names come from the other sources
    let browser = segment("AmBrowserSegment")
        .ok()
        .flatten()
        .unwrap_or_default();
    Ok(join(document, blocks, &layout, &dc, &rx, &browser))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assembly::tests::{entry, text, ufrxdoc};

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn a_placement_moves_a_column_vector_and_composes() {
        // a quarter turn about z, then 10 along x
        let outer = Placement {
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [10.0, 0.0, 0.0],
        };
        assert!(close(outer.apply([1.0, 0.0, 0.0]), [10.0, 1.0, 0.0]));
        let inner = Placement {
            rotation: Placement::IDENTITY.rotation,
            translation: [0.0, 5.0, 0.0],
        };
        let both = outer.then(&inner);
        assert!(close(
            both.apply([1.0, 0.0, 0.0]),
            outer.apply(inner.apply([1.0, 0.0, 0.0]))
        ));
        assert!(close(both.translation, [5.0, 0.0, 0.0]));
        assert!(outer.off_rigid() < 1e-12 && !outer.mirrored());
        let mirror = Placement {
            rotation: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [0.0; 3],
        };
        assert!(mirror.off_rigid() < 1e-12 && mirror.mirrored());
        let scaled = Placement {
            rotation: [[2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [0.0; 3],
        };
        assert!(scaled.off_rigid() > 1.0);
    }

    fn node(number: u32, type_id: &str, data: Vec<u8>) -> RawNode {
        RawNode {
            number,
            type_id: type_id.to_string(),
            data,
        }
    }
    fn u32s(out: &mut Vec<u8>, v: &[u32]) {
        for x in v {
            out.extend(x.to_le_bytes());
        }
    }
    fn reference(n: u32) -> u32 {
        n | 0x8000_0000
    }
    fn list(out: &mut Vec<u8>, refs: &[u32]) {
        out.extend([2, 0, 0, 0]);
        u32s(out, &[refs.len() as u32]);
        if !refs.is_empty() {
            out.extend([0u8; 8]);
            u32s(out, &refs.iter().map(|&r| reference(r)).collect::<Vec<_>>());
        }
    }

    /// The nodes of one occurrence as FORMAT.md describes them: label (number `n`),
    /// occurrence (`n + 1`), box (`n + 2`), component record (`n + 3`).
    pub(crate) fn design_nodes(
        year: u32,
        n: u32,
        id: u32,
        index: u32,
        flags: u32,
        label: &str,
        cm: Option<[f64; 6]>,
    ) -> Vec<RawNode> {
        let c = if year >= 2024 { 4 } else { 0 };
        let h = if year >= 2021 {
            8
        } else if year >= 2019 {
            4
        } else {
            0
        };
        let mut l = vec![0u8; 30 + c];
        list(&mut l, &[]);
        text(&mut l, label);
        l.extend([0x2b, 0x48, 0xa4, 0x2b]);
        let mut o = vec![0u8; 6];
        u32s(&mut o, &[reference(n), flags]);
        o.extend(vec![0u8; c]);
        u32s(&mut o, &[reference(1), index]);
        o.extend(vec![0xFFu8; h]);
        u32s(&mut o, &[7, reference(n + 3)]);
        let mut b = vec![0u8; 14 + c];
        list(&mut b, &[n + 1]);
        b.extend([0u8; 44]);
        match cm {
            Some(v) => {
                b.push(1);
                v.iter().for_each(|x| b.extend(x.to_le_bytes()));
            }
            None => {
                b.push(0);
                [
                    f64::MAX,
                    f64::MAX,
                    f64::MAX,
                    -f64::MAX,
                    -f64::MAX,
                    -f64::MAX,
                ]
                .iter()
                .for_each(|x| b.extend(x.to_le_bytes()));
            }
        }
        b.extend(vec![
            0x33u8;
            if year >= 2024 {
                97
            } else if year >= 2022 {
                65
            } else if year >= 2015 {
                64
            } else {
                0
            }
        ]);
        let mut k = vec![0u8; 22 + c + h];
        list(&mut k, &[]);
        u32s(&mut k, &[0]);
        list(&mut k, &[n + 1]);
        k.truncate(k.len() - 4);
        u32s(&mut k, &[reference(n + 1), reference(n + 2)]);
        k.extend([0, 0]);
        u32s(&mut k, &[id]);
        k.extend(layouts::COMPONENT_END);
        vec![
            node(n, LABEL, l),
            node(n + 1, OCCURRENCE, o),
            node(n + 2, BOX, b),
            node(n + 3, COMPONENT[0], k),
        ]
    }

    /// A placement node: the cells 0, 1 and −1 packed into the masks, the others written.
    pub(crate) fn placement_node(
        year: u32,
        number: u32,
        id: u32,
        index: u32,
        rows: [[f64; 4]; 3],
        extra: bool,
    ) -> RawNode {
        let mut d = vec![0u8; 4];
        d.extend([5, 0]);
        u32s(&mut d, &[reference(2)]);
        if extra {
            d.extend([3, 2, 0, 0]);
        }
        let (mut ones, mut zeros) = (0x8000u16, 0x7000u16);
        let mut cells = Vec::new();
        for (i, v) in rows.iter().flatten().enumerate() {
            match *v {
                x if x == 0.0 => zeros |= 1 << i,
                x if x == 1.0 => ones |= 1 << i,
                x if x == -1.0 => {
                    ones |= 1 << i;
                    zeros |= 1 << i;
                }
                x => cells.extend(x.to_le_bytes()),
            }
        }
        d.extend(ones.to_le_bytes());
        d.extend(zeros.to_le_bytes());
        d.extend(cells);
        if year >= 2015 {
            d.extend(vec![0x44u8; 112]);
            u32s(&mut d, &[id, 0, index]);
        } else {
            d.extend(vec![0x44u8; 109]);
            u32s(&mut d, &[id, 0]);
        }
        node(number, PLACEMENT, d)
    }

    pub(crate) fn browser_node(
        number: u32,
        id: u32,
        class: &str,
        name: &str,
        gap: usize,
    ) -> RawNode {
        let mut d = vec![0x55u8; 40];
        text(&mut d, "other");
        d.extend([1, 2, 3]);
        text(&mut d, name);
        text(&mut d, class);
        d.extend(vec![0u8; gap]);
        u32s(&mut d, &[id]);
        d.extend(layouts::BROWSER_END);
        node(number, BROWSER_ENTRY, d)
    }

    fn pattern_node(number: u32, element: u32, occurrences: &[u32], pattern: u32) -> RawNode {
        let mut d = vec![0u8; 6];
        u32s(&mut d, &[element, 0]);
        list(&mut d, occurrences);
        u32s(&mut d, &[reference(pattern)]);
        node(number, PATTERN_ELEMENT, d)
    }

    pub(crate) struct B<'a> {
        pub kind: u32,
        pub reference: u32,
        pub id: u32,
        pub instance: u32,
        pub name: &'a str,
        pub member: u32,
    }

    pub(crate) fn block(reference: u32, id: u32, instance: u32, name: &str) -> B<'_> {
        B {
            kind: 0,
            reference,
            id,
            instance,
            name,
            member: 0,
        }
    }

    fn section(out: &mut Vec<u8>, keys: &[u8]) {
        u32s(out, &[keys.len() as u32, keys.len() as u32]);
        for &key in keys {
            out.extend([1, key]);
            u32s(out, &[1]);
            out.push(key);
            match key {
                0x07 | 0x0d | 0x0f | 0x10 | 0x1d => out.push(1),
                0x19 => u32s(out, &[9]),
                0x05 | 0x1e => text(out, "Lid"),
                _ => out.extend([0x66; 16]),
            }
            u32s(out, &[0]);
        }
    }

    /// What follows the list of references, as FORMAT.md "After the list" describes it:
    /// `others` other files, then the blocks; `links` linked parameters in each block
    /// that has sections.
    pub(crate) fn after_the_list(year: u32, others: usize, blocks: &[B], links: usize) -> Vec<u8> {
        let mut d = Vec::new();
        if year >= 2015 {
            d.push(0);
        }
        u32s(&mut d, &[others as u32]);
        for i in 0..others {
            u32s(&mut d, &[i as u32 + 1, 0x1234, 0x01d7_0000, 1, 0]);
            if year >= 2016 {
                u32s(&mut d, &[0x11]);
            }
            text(&mut d, "C:\\Work\\Box\\label.png");
            u32s(&mut d, &[0xFFFF_FFFF]);
            text(&mut d, "Workspace");
            d.extend([1, 0]);
            text(&mut d, "");
            d.extend([0u8; 8]);
        }
        if year >= 2015 {
            d.push(0);
        }
        u32s(&mut d, &[blocks.len() as u32]);
        let mut longer = false;
        for (i, b) in blocks.iter().enumerate() {
            u32s(&mut d, &[b.kind]);
            if longer {
                d.extend([0x77; 16]);
                u32s(&mut d, &[0]);
            }
            u32s(&mut d, &[b.reference, b.id, i as u32 + 1, b.instance]);
            text(&mut d, b.name);
            u32s(&mut d, &[0]);
            let sections = b.reference != 0;
            match year {
                ..=2014 => d.push(1),
                2015..=2016 => d.extend([1, 0]),
                2017..=2021 => d.extend([1, 1, 0]),
                _ => {
                    u32s(
                        &mut d,
                        &[
                            if sections { 0x2080_0000 } else { 0x6080_0000 },
                            if b.kind == 1 && !sections { 2 } else { 0 },
                        ],
                    );
                    d.push(sections as u8);
                    d.extend([0u8; 7]);
                }
            }
            if sections {
                section(&mut d, &[0x02, 0x05, 0x07, 0x19, 0x1e, 0x2e]);
                section(&mut d, &[0x03, 0x0d]);
            }
            if sections || year < 2022 {
                let n = if sections { links } else { 0 };
                u32s(&mut d, &[n as u32]);
                for _ in 0..n {
                    text(&mut d, "width");
                    d.extend([0x88; 16]);
                    u32s(&mut d, &[6]);
                    d.extend(b"Export");
                }
                u32s(&mut d, &[0]);
            }
            u32s(&mut d, &[b.member]);
            match year {
                ..=2014 => d.extend([0u8; 2]),
                2015..=2021 => d.extend([0u8; 3]),
                _ => {
                    d.extend([0, 0]);
                    u32s(&mut d, &[0xFFFF_FFFF]);
                    text(&mut d, if sections { "" } else { "12" });
                    d.push(0);
                }
            }
            longer = b.kind == 1 && b.reference == 0;
        }
        d.extend([0xEE; 24]);
        d
    }

    /// A `UFRxDoc` with two references (`Lid.ipt` with a display name, `Inner.iam`) and these blocks.
    pub(crate) fn stream(year: u32, others: usize, blocks: &[B], links: usize) -> Vec<u8> {
        let entries = [
            entry("C:\\Work\\Box\\Lid.ipt", 7),
            entry("C:\\Work\\Box\\Sub\\Inner.iam", 9),
        ];
        let mut ufr = ufrxdoc(year, 5, "C:\\Work\\Box\\Box.iam", &entries, 0);
        ufr.truncate(ufr.len() - 40);
        ufr.extend(after_the_list(year, others, blocks, links));
        ufr
    }

    #[test]
    fn the_blocks_read_in_each_layout() {
        for year in [2009, 2011, 2014, 2015, 2016, 2019, 2021, 2022, 2024, 2027] {
            let blocks = [
                block(1, 3, 1, ""),
                block(0, 4, 1, "Weld bead"),
                block(2, 9, 2, "Inner:2"),
                B {
                    kind: 0,
                    reference: 1,
                    id: 11,
                    instance: 1,
                    name: "",
                    member: 3,
                },
                B {
                    kind: 1,
                    reference: 0,
                    id: 0,
                    instance: 0,
                    name: "",
                    member: 0,
                },
                block(1, 12, 2, ""),
                B {
                    kind: 1,
                    reference: 2,
                    id: 0,
                    instance: 0,
                    name: "",
                    member: 0,
                },
            ];
            let doc =
                assembly::read_stream(&stream(year, 2, &blocks, 1), year, Vec::new()).unwrap();
            assert_eq!(doc.other_files, 2, "{year}");
            let read = doc.blocks.unwrap_or_else(|e| panic!("{year}: {e}"));
            let got: Vec<_> = read
                .iter()
                .map(|b| {
                    (
                        b.kind,
                        b.reference_id,
                        b.occurrence_id,
                        b.instance,
                        b.name.as_str(),
                    )
                })
                .collect();
            let want: Vec<_> = blocks
                .iter()
                .map(|b| (b.kind, b.reference, b.id, b.instance, b.name))
                .collect();
            assert_eq!(got, want, "{year}");
            let occurrences: Vec<u32> = read
                .iter()
                .filter(|b| b.is_occurrence())
                .map(|b| b.occurrence_id)
                .collect();
            assert_eq!(occurrences, [3, 4, 9, 12], "{year}");
        }
    }

    #[test]
    fn blocks_that_do_not_read_give_a_reason_and_keep_the_list() {
        // release 2007 frames the sections another way: not decoded
        let doc =
            assembly::read_stream(&stream(2007, 0, &[block(1, 3, 1, "")], 0), 2007, Vec::new())
                .unwrap();
        assert_eq!(doc.references.len(), 2);
        assert!(doc
            .blocks
            .unwrap_err()
            .contains("not decoded for release 2007"));
        // a stream cut inside a block, and one with a byte the framing does not allow
        let whole = stream(2019, 0, &[block(1, 3, 1, ""), block(2, 4, 1, "")], 0);
        let cut = assembly::read_stream(&whole[..whole.len() - 60], 2019, Vec::new()).unwrap();
        assert!(cut.blocks.unwrap_err().contains("block 2 of 2"));
        let mut odd = whole.clone();
        let at = odd.len() - 24 - 1;
        odd[at] = 9;
        let e = assembly::read_stream(&odd, 2019, Vec::new())
            .unwrap()
            .blocks
            .unwrap_err();
        assert!(e.contains("block 2 of 2: end: not zero"), "{e}");
        // the framing of another release does not pass for this one
        let other =
            assembly::read_stream(&stream(2015, 0, &[block(1, 3, 1, "")], 0), 2019, Vec::new())
                .unwrap();
        assert!(other.blocks.is_err());
    }

    const TURN: [[f64; 4]; 3] = [
        [0.0, -1.0, 0.0, 1.5],
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, -2.0],
    ];
    const TILT: [[f64; 4]; 3] = [
        [0.6, -0.8, 0.0, 0.25],
        [0.8, 0.6, 0.0, 3.0],
        [0.0, 0.0, 1.0, 0.0],
    ];

    fn joined(year: u32) -> Vec<Occurrence> {
        let blocks = [
            block(1, 3, 1, ""),
            block(2, 9, 2, "Stored:2"),
            block(0, 4, 1, ""),
            block(1, 12, 2, ""),
            block(1, 13, 3, ""),
        ];
        let doc = assembly::read_stream(&stream(year, 0, &blocks, 0), year, Vec::new()).unwrap();
        let layout = AssemblyLayout::for_year(year).occurrences.unwrap();
        let mut dc = vec![node(1, "90874d63", vec![0; 40])];
        dc.extend(design_nodes(
            year,
            10,
            3,
            0,
            0x0200_0200,
            "",
            Some([-1.0, -2.0, 0.0, 1.0, 2.0, 0.5]),
        ));
        dc.extend(design_nodes(year, 20, 9, 1, 0x0000_0300, "Label:2", None));
        dc.extend(design_nodes(year, 30, 4, 2, 0x4000_0200, "", None));
        dc.extend(design_nodes(year, 40, 12, 3, 0x0400_0200, "", None));
        dc.push(pattern_node(50, 2, &[41], 60));
        // the bead record of a weldment for the occurrence of node 31 (id 4), and one whose
        // reference is not an occurrence node
        let bead = |occurrence: u32, id: u32| {
            let mut b = vec![0u8; 40];
            for v in [occurrence | 0x8000_0000, 32 | 0x8000_0000] {
                b.extend(v.to_le_bytes());
            }
            b.extend([2, 2]);
            b.extend(id.to_le_bytes());
            b.extend((70u32 | 0x8000_0000).to_le_bytes());
            b
        };
        dc.push(node(61, BEAD_RECORD, bead(31, 4)));
        dc.push(node(62, BEAD_RECORD, bead(1, 3)));
        let rx = vec![
            placement_node(year, 1, 3, 0, TURN, false),
            placement_node(year, 2, 9, 1, TILT, true),
            placement_node(
                year,
                3,
                4,
                2,
                [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
                false,
            ),
            placement_node(
                year,
                4,
                12,
                3,
                [
                    [-1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
                false,
            ),
            placement_node(
                year,
                5,
                77,
                9,
                [
                    [2.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
                false,
            ),
        ];
        let browser = vec![
            browser_node(1, 3, "AmPartInstEntry", "Lid shown:1", 7),
            browser_node(2, 9, "AmAssmInstEntry", "Inner shown:2", 11),
            browser_node(3, 12, "AmOtherEntry", "not an occurrence", 7),
        ];
        join(
            &doc,
            doc.blocks.as_ref().unwrap(),
            &layout,
            &dc,
            &rx,
            &browser,
        )
    }

    #[test]
    fn occurrences_join_in_each_layout() {
        for year in [2011, 2014, 2015, 2019, 2021, 2023, 2026] {
            let o = joined(year);
            assert_eq!(
                o.iter().map(|o| o.id).collect::<Vec<_>>(),
                [3, 9, 4, 12, 13, 77],
                "{year}"
            );
            // the first: a part, turned a quarter about z, 15 mm along x and −20 along z
            assert_eq!(
                (o[0].name.as_str(), o[0].name_from, &o[0].placed),
                ("Lid shown:1", NameFrom::Browser, &Placed::Reference(0)),
                "{year}"
            );
            assert_eq!(o[0].names.default.as_deref(), Some("Lid:1"));
            let p = o[0].placement.clone().unwrap();
            assert!(
                close(p.translation, [15.0, 0.0, -20.0])
                    && close(p.apply([10.0, 0.0, 0.0]), [15.0, 10.0, -20.0]),
                "{year}"
            );
            assert_eq!(
                (o[0].grounded(), o[0].suppressed(), o[0].pattern_element()),
                (Some(true), Some(false), Some(false))
            );
            assert_eq!(
                o[0].stored_box,
                Some([[-10.0, -20.0, 0.0], [10.0, 20.0, 5.0]]),
                "{year}"
            );
            // the second: a sub-assembly, suppressed, its node with four more bytes, no box
            assert_eq!(
                (o[1].name.as_str(), &o[1].placed, o[1].suppressed()),
                ("Inner shown:2", &Placed::Reference(1), Some(true)),
                "{year}"
            );
            assert_eq!(
                (o[1].names.label.as_deref(), o[1].names.block.as_deref()),
                (Some("Label:2"), Some("Stored:2"))
            );
            let p = o[1].placement.clone().unwrap();
            assert!(
                close(p.rotation[0], [0.6, -0.8, 0.0]) && close(p.translation, [2.5, 30.0, 0.0]),
                "{year}"
            );
            assert_eq!(o[1].stored_box, None);
            // no document; a mirrored element of a pattern, named by the default rule
            assert_eq!(
                (&o[2].placed, o[2].name_from, o[2].name.as_str()),
                (&Placed::NoDocument, NameFrom::None, ""),
                "{year}"
            );
            // marked as a weldment's bead occurrence by its record; no other
            assert_eq!(
                o.iter().map(|o| o.weld_beads).collect::<Vec<_>>(),
                [false, false, true, false, false, false],
                "{year}"
            );
            assert_eq!(
                (o[3].name.as_str(), o[3].name_from, o[3].pattern),
                ("Lid:2", NameFrom::Default, Some((60, 2))),
                "{year}"
            );
            assert!(
                o[3].placement.clone().unwrap().mirrored() && o[3].pattern_element() == Some(true)
            );
            // a block without a placement, and a placement without a block that is not rigid
            assert!(
                o[4].placement.clone().unwrap_err().contains("no placement")
                    && o[4].flags.is_none(),
                "{year}"
            );
            assert!(
                matches!(&o[5].placed, Placed::Unknown(why) if why.contains("no block")),
                "{year}"
            );
            assert!(
                o[5].placement.clone().unwrap_err().contains("not rigid"),
                "{year}"
            );
        }
    }

    #[test]
    fn named_reasons_for_a_file() {
        // release 2009: the blocks read, the nodes are not decoded
        let ufr = stream(2009, 0, &[block(1, 3, 1, "")], 0);
        let a = read(&crate::assembly::tests::file(2009, &ufr, &[])).unwrap();
        assert_eq!(a.document.blocks.as_ref().unwrap().len(), 1);
        assert!(a
            .occurrences
            .unwrap_err()
            .contains("not decoded for release 2009"));
        let ufr = stream(2007, 0, &[block(1, 3, 1, "")], 0);
        let a = read(&crate::assembly::tests::file(2007, &ufr, &[])).unwrap();
        assert!(a
            .occurrences
            .unwrap_err()
            .contains("not decoded for release 2007"));
        // no segments in the file
        let ufr = stream(2019, 0, &[block(1, 3, 1, "")], 0);
        let a = read(&crate::assembly::tests::file(2019, &ufr, &[])).unwrap();
        assert!(a.occurrences.unwrap_err().contains("AmDcSegment"));
    }
}
