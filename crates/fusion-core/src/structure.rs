//! The structure of a design (docs/fusion/FORMAT.md "The design streams",
//! docs/fusion/MAPPING.md "A design's structure"): its components, the occurrences that
//! place them, and for each component the solid blobs that list its bodies. Read from the two
//! streams of the design's segment folder; whatever is not read is a [`Loss`].

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{zip, Error};

const COMPONENT: &str = "E03784ED-5E19-4E14-B9F2-3B07017018CD";
const OCCURRENCE: &str = "CE2913AA-CFE0-4F04-9102-24424ED3BCFA";
/// The list of the occurrences placed in a component.
const OCCURRENCES_OF: &str = "904F885E-D859-4755-A7EF-6EBED8732FAD";
const CONTAINER: &str = "CD57BC48-50EC-47DC-975A-FB6DEA72F4DA";
/// Names a `.smbh`.
const BLOB_HISTORY: &str = "74CA4562-59F8-4C97-8AD1-F8297C21F9AA";
/// Names a `.smb` (the file writes the GUID so).
const BLOB_MODEL: &str = "40DCC3F41D-E94F-B3B1-3E95-9B6ABE572C";
/// What the design keeps for the display of a body: a box and a motion.
const BODY_BOX: &str = "702B9CD2-537C-429E-8CC4-22BEEEB98C37";
/// A timeline: the items of the history, in order (docs/fusion/FORMAT.md "The timeline").
const TIMELINE: &str = "B65B5682-9355-44C7-8AFC-823058C4A36B";
/// The timeline item that says a feature made an occurrence.
const CREATION: &str = "2D6E13A1-BBEF-4FB3-9277-00D99F634136";
/// The feature Remove (`RemoveInstance`).
const REMOVE: &str = "D3DC9613-9714-4DBE-99C4-0A76DB3327F1";
/// The feature that brings a removed occurrence back, in another component or its old one.
const PUT_BACK: &str = "D57B1A22-9D5A-4D7D-A909-E08C579612CA";
/// What a timeline item keeps of its state; the item's flags stand in front of its
/// reference to it.
const ITEM_STATE: &str = "6CCF41D5-40BE-48ED-A834-18F3EAED6C57";

/// In this stream version every reference names the class of its target.
const CLASS_IN_REFERENCE: u32 = 3;
/// The longest text of each kind a stream is asked for.
const MAX_S8: usize = 4096;
const MAX_S16: usize = 65536;
/// How many UTF-16 units a component's name is looked for.
const MAX_NAME: usize = 400;
/// Where an object's name starts: after the u32 3, three digits and its id.
pub(crate) const HEADER: usize = 15;
/// The segment folders that hold the design, below the active asset folder.
const SEGMENTS: [&str; 2] = ["/Design1", "/FusionDesignSegmentType1"];
/// The file stores centimetres.
const MM: f64 = 10.0;

/// Something of the structure that was not read or not found, with how often.
#[derive(Debug, Clone, PartialEq)]
pub struct Loss {
    pub code: &'static str,
    pub count: usize,
    pub message: String,
}

/// Adds one case of `code` to `losses`.
pub(crate) fn lose(losses: &mut Vec<Loss>, code: &'static str, message: &str) {
    match losses.iter_mut().find(|l| l.code == code) {
        Some(loss) => loss.count += 1,
        None => losses.push(Loss {
            code,
            count: 1,
            message: message.to_string(),
        }),
    }
}

/// A solid blob as a component's blob object lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct BlobList {
    /// The member's name in `Breps.BlobParts`.
    pub name: String,
    /// Whether it is a blob with a history (`.smbh`).
    pub history: bool,
    /// The bodies: (the body's key in the blob, the id of its body object).
    pub bodies: Vec<(u64, u64)>,
    /// Full blob table size, before consumed bodies were excluded.
    pub body_table_len: usize,
}

/// What a body object keeps for the display (docs/fusion/FORMAT.md "Bodies", the box
/// object). It does not say where the body is: that is the blob's current model. With a
/// motion the box is not the body's either.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyBox {
    /// The motion, by rows, lengths in mm; `None` when the file flags the identity.
    pub motion: Option<[[f64; 4]; 4]>,
    /// The box in mm.
    pub min: [f64; 3],
    pub max: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub id: u64,
    /// `None` when the name was not found.
    pub name: Option<String>,
    pub blobs: Vec<BlobList>,
}

impl Component {
    /// The blobs that hold the component's bodies: those with a history when it has any,
    /// else the others.
    pub fn body_blobs(&self) -> impl Iterator<Item = &BlobList> {
        let history = self.blobs.iter().any(|b| b.history);
        self.blobs.iter().filter(move |b| b.history == history)
    }
}

/// What an occurrence places.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    /// A component of this design.
    Component(u64),
    /// An object (3: the root component) of another design.
    Other {
        /// The key of the design in [`Structure::others`].
        key: u64,
        object: u64,
        /// The design's GUID as the occurrence has it.
        guid: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub id: u64,
    /// The name of its own (`Board:1`); `None`: the component's name, a colon and a number.
    pub name: Option<String>,
    pub placed: Placed,
    /// The component it is placed in; `None` for the root occurrence.
    pub parent: Option<u64>,
    /// Whether the parent's list of occurrences names it (the root occurrence: true).
    pub listed: bool,
    /// Not listed, and the timeline says why: none of the features that made it is in
    /// effect, or each was followed by a Remove. It is not in the design.
    pub removed: bool,
    /// The placement in the parent, by rows, lengths in mm.
    pub transform: [[f64; 4]; 4],
}

/// Another design this one refers to.
#[derive(Debug, Clone, PartialEq)]
pub struct OtherDesign {
    pub key: u64,
    pub guid: String,
    pub urn: String,
    /// The member of the `.f3z` that holds it, when found ([`of_file`]).
    pub member: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Structure {
    /// The asset folder the design's segment lies in (`FusionAssetName[Active]`).
    pub folder: String,
    pub stream_version: u32,
    pub components: Vec<Component>,
    pub occurrences: Vec<Occurrence>,
    pub others: Vec<OtherDesign>,
    /// For each listed body, by the id of its body object, what its box object holds; none
    /// for a body whose box object is not found or not read.
    pub boxes: BTreeMap<u64, BodyBox>,
    /// False when a blob object was not read: which bodies are the design's is then not known.
    pub blobs_read: bool,
    pub losses: Vec<Loss>,
}

/// Reads at a place of a stream, every read checked against its end.
pub(crate) struct Cursor<'a> {
    pub(crate) d: &'a [u8],
    pub(crate) p: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(out)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    /// A count of things of `size` bytes each that the rest of the stream can hold.
    pub(crate) fn count(&mut self, size: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n.checked_mul(size)? <= self.d.len() - self.p).then_some(n)
    }
    pub(crate) fn s8(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        if n > MAX_S8 {
            return None;
        }
        Some(self.take(n)?.iter().map(|&b| b as char).collect())
    }
    pub(crate) fn s16(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        if n > MAX_S16 {
            return None;
        }
        utf16(self.take(2 * n)?)
    }
    fn ids(&mut self) -> Option<Vec<u64>> {
        let n = self.count(8)?;
        (0..n).map(|_| self.u64()).collect()
    }
    fn pairs(&mut self) -> Option<Vec<(u64, u64)>> {
        let n = self.count(16)?;
        (0..n).map(|_| Some((self.u64()?, self.u64()?))).collect()
    }
}

fn utf16(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

/// A class of the MetaStream's table.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    /// The GUID in upper case.
    pub guid: String,
    pub version: u32,
    /// The ids of the objects of exactly this class.
    pub objects: Vec<u64>,
}

/// What `MetaStream.dat` says: the directory of `BulkStream.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub version: u32,
    pub classes: Vec<Class>,
    /// (object id, offset in the bulk stream), in the stream's order.
    pub index: Vec<(u64, u64)>,
    pub others: Vec<OtherDesign>,
}

/// Reads `MetaStream.dat`.
pub fn meta(data: &[u8]) -> Result<Meta, String> {
    read_meta(data).ok_or_else(|| "MetaStream.dat is not read (cut off, or another layout)".into())
}

fn read_meta(data: &[u8]) -> Option<Meta> {
    let mut c = Cursor { d: data, p: 0 };
    c.s8()?;
    c.u32()?;
    c.s16()?;
    // the stream's version, in one of two forms
    let version = match c.d.get(c.p..c.p + 4)? == 1234u32.to_le_bytes() {
        true => {
            c.take(4)?;
            let version = c.u32()?;
            c.take(8)?;
            version
        }
        false => {
            c.take(4)?;
            c.u32()?
        }
    };
    c.s8()?;
    c.s8()?;
    c.take(8)?;
    let count = c.count(20)?;
    let mut classes = Vec::with_capacity(count);
    for _ in 0..count {
        let guid = c.s8()?.to_ascii_uppercase();
        c.s8()?;
        let version = c.u32()?;
        c.s8()?;
        classes.push(Class {
            guid,
            version,
            objects: c.ids()?,
        });
    }
    c.ids()?;
    let index = c.pairs()?;
    c.pairs()?;
    c.u64()?;
    let mut others = Vec::new();
    // the list of other designs is absent in old streams
    if c.p + 4 <= data.len() {
        for _ in 0..c.count(28)? {
            let key = c.u64()?;
            let guid = c.s16()?;
            c.s16()?;
            let urn = c.s16()?;
            c.s16()?;
            c.u32()?;
            others.push(OtherDesign {
                key,
                guid,
                urn,
                member: None,
            });
        }
    }
    Some(Meta {
        version,
        classes,
        index,
        others,
    })
}

/// A reference as the stream of `version` writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Ref {
    Null,
    Here(u64),
    Other { id: u64, key: u64 },
}

impl Ref {
    pub(crate) fn id(self) -> Option<u64> {
        match self {
            Ref::Null => None,
            Ref::Here(id) | Ref::Other { id, .. } => Some(id),
        }
    }
}

pub(crate) fn reference(c: &mut Cursor, version: u32) -> Option<Ref> {
    match c.u8()? {
        0 => return Some(Ref::Null),
        1 => {}
        _ => return None,
    }
    let id = c.u64()?;
    if version == CLASS_IN_REFERENCE {
        let class = c.s8()?;
        return (class.len() == 36 && c.take(2)? == [0, 0]).then_some(Ref::Here(id));
    }
    match c.u8()? {
        0 => (c.u8()? == 0).then_some(Ref::Here(id)),
        1 => {
            let key = c.u64()?;
            let zero = c.u8()?;
            let class = c.s8()?;
            (zero == 0 && class.len() == 36 && c.u8()? == 0).then_some(Ref::Other { id, key })
        }
        _ => None,
    }
}

/// The lengths a reference that is not null can have: plain, with its class, into another design.
const REFERENCE_LENGTHS: [usize; 3] = [11, 51, 60];

/// The reference the object `d` ends with: its owner.
pub(crate) fn last_reference(d: &[u8], version: u32) -> Option<Ref> {
    REFERENCE_LENGTHS.iter().find_map(|&back| {
        let p = d.len().checked_sub(back).filter(|&p| p > HEADER)?;
        let mut c = Cursor { d, p };
        let r = reference(&mut c, version)?;
        (r != Ref::Null && c.p == d.len()).then_some(r)
    })
}

/// The name of the object `d` (empty except for roots) and where its fields start.
pub(crate) fn header(d: &[u8], id: u64) -> Option<(String, usize)> {
    let mut c = Cursor { d, p: 0 };
    let three = c.u32()?;
    let digits = c.take(3)?;
    if three != 3 || !digits.iter().all(u8::is_ascii_digit) || c.u64()? != id {
        return None;
    }
    let name = c.s8()?;
    Some((name, c.p))
}

/// The tail of an occurrence from the second reference to its component on.
struct Tail {
    transform: [[f64; 4]; 4],
    name: String,
    guid: String,
    parent: Ref,
    end: usize,
}

/// A 4x4 matrix by rows, its translation (the fourth column) brought to mm; the last row is
/// 0 0 0 1.
fn matrix(c: &mut Cursor) -> Option<[[f64; 4]; 4]> {
    let mut out = [[0.0; 4]; 4];
    for row in out.iter_mut() {
        for value in row.iter_mut() {
            *value = c.f64()?;
        }
    }
    let finite = out.iter().flatten().all(|v| v.is_finite());
    if !finite || out[3] != [0.0, 0.0, 0.0, 1.0] {
        return None;
    }
    (0..3).for_each(|i| out[i][3] *= MM);
    Some(out)
}

/// A box object, read from its end: a byte, in front of it six f64 (maximum, minimum), in
/// front of them the byte 1 (no motion) or a 0 and a matrix.
fn body_box(d: &[u8]) -> Option<BodyBox> {
    /// Six f64 and the last byte; a flag and a matrix.
    const BOX: usize = 49;
    const MOTION: usize = 129;
    let at = d.len().checked_sub(BOX).filter(|&p| p > HEADER + 4)?;
    let mut c = Cursor { d, p: at };
    let mut corners = [0.0; 6];
    for value in corners.iter_mut() {
        *value = c.f64()? * MM;
    }
    if !corners.iter().all(|v| v.is_finite()) {
        return None;
    }
    let motion = match d[at - 1] {
        1 => None,
        _ => {
            let from = at.checked_sub(MOTION).filter(|&p| p > HEADER + 4)?;
            if d[from] != 0 {
                return None;
            }
            Some(matrix(&mut Cursor { d, p: from + 1 })?)
        }
    };
    Some(BodyBox {
        motion,
        max: [corners[0], corners[1], corners[2]],
        min: [corners[3], corners[4], corners[5]],
    })
}

fn tail(d: &[u8], at: usize, version: u32) -> Option<Tail> {
    let mut c = Cursor { d, p: at };
    let mut transform = [[0.0; 4]; 4];
    match c.u8()? {
        1 => (0..4).for_each(|i| transform[i][i] = 1.0),
        0 => transform = matrix(&mut c)?,
        _ => return None,
    }
    let name = c.s16()?;
    let guid = c.s16()?;
    if c.u8()? != 0 {
        return None;
    }
    let parent = reference(&mut c, version)?;
    Some(Tail {
        transform,
        name,
        guid,
        parent,
        end: c.p,
    })
}

/// An occurrence as its object gives it: the reference to what it places, how many such
/// references it holds, and its tail.
fn occurrence(d: &[u8], id: u64, version: u32) -> Option<(Ref, usize, Tail)> {
    let (_, at) = header(d, id)?;
    let mut c = Cursor { d, p: at };
    if c.u8()? != 1 {
        return None;
    }
    let count = c.u32()? as usize;
    if !(1..=4).contains(&count) {
        return None;
    }
    let mut placed = Ref::Null;
    for _ in 0..count {
        placed = reference(&mut c, version)?;
    }
    // the same reference again, in front of the transform: looked for from the end
    let mut pattern = vec![1u8];
    pattern.extend_from_slice(&placed.id()?.to_le_bytes());
    let mut last = None;
    let mut end = d.len();
    while let Some(found) = (c.p..end.saturating_sub(pattern.len() - 1))
        .rev()
        .find(|&p| d[p..].starts_with(&pattern))
    {
        end = found + pattern.len() - 1;
        let mut again = Cursor { d, p: found };
        if reference(&mut again, version).is_none() {
            continue;
        }
        let read = tail(d, again.p, version);
        match read {
            Some(t) if t.end == d.len() => return Some((placed, count, t)),
            // the last one that is a reference decides when none reads to the object's end
            _ if last.is_none() => last = Some(read),
            _ => {}
        }
    }
    Some((placed, count, last??))
}

/// The name of a component: the last text of its object, in front of `00` and the reference
/// to the root occurrence (or `00`), looked for from the end.
fn component_name(d: &[u8], version: u32) -> Option<String> {
    let mut end = d.len().checked_sub(2)?;
    let back = match version == CLASS_IN_REFERENCE {
        true => REFERENCE_LENGTHS[1],
        false => REFERENCE_LENGTHS[0],
    };
    if let Some(p) = d.len().checked_sub(back).filter(|&p| p > HEADER) {
        let mut c = Cursor { d, p };
        let read = reference(&mut c, version);
        if matches!(read, Some(Ref::Here(_))) && c.p == d.len() && d[p - 1] == 0 {
            end = p - 1;
        }
    }
    for n in 0..MAX_NAME {
        let p = end.checked_sub(2 * n + 4).filter(|&p| p >= HEADER + 4)?;
        let mut c = Cursor { d, p };
        if c.u32()? as usize == n {
            if let Some(name) = utf16(&d[p + 4..end]) {
                // an empty text there is not the name
                return (!name.is_empty()).then_some(name);
            }
        }
    }
    None
}

/// A blob object: the member it names, its bodies and its container.
fn current_body_catalogue(d: &[u8], id: u64, version: u32) -> Option<BTreeSet<u64>> {
    let (_, at) = header(d, id)?;
    let mut c = Cursor { d, p: at };
    if c.u8()? != 0 { return None; }
    match c.u8()? {
        0 => (),
        1 if c.u32()? == 0 => (),
        _ => return None,
    }
    if c.u8()? != 0 { return None; }
    c.u32()?; // allocation ordinal, not the current body count
    let count = c.count(1)?;
    let mut bodies = BTreeSet::new();
    for _ in 0..count {
        if !bodies.insert(reference(&mut c, version)?.id()?) { return None; }
    }
    Some(bodies)
}

fn blob_object(d: &[u8], id: u64, model: bool, version: u32) -> Option<(String, Vec<(u64, u64)>, Ref)> {
    let (_, at) = header(d, id)?;
    let mut c = Cursor { d, p: at };
    if c.take(2)? != [0, 0] {
        return None;
    }
    if model {
        reference(&mut c, version)?;
    }
    let bodies = c.pairs()?;
    let container = reference(&mut c, version)?;
    if c.u8()? != 0 {
        return None;
    }
    let name = c.s16()?;
    (c.p == d.len()).then_some((name, bodies, container))
}

/// The references of `d` to objects of `ids`, in order: the id and where the reference starts.
pub(crate) fn references_at(d: &[u8], ids: &BTreeSet<u64>, version: u32) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    let mut p = HEADER.min(d.len());
    while let Some(step) = d[p..].iter().position(|&b| b == 1) {
        p += step;
        let mut c = Cursor { d, p };
        match reference(&mut c, version).and_then(Ref::id) {
            Some(id) if ids.contains(&id) => {
                out.push((id, p));
                p = c.p;
            }
            _ => p += 1,
        }
    }
    out
}

/// The ids of the objects of `ids` that `d` holds a reference to.
fn references_to(d: &[u8], ids: &BTreeSet<u64>, version: u32) -> BTreeSet<u64> {
    references_at(d, ids, version).into_iter().map(|(id, _)| id).collect()
}

/// The items of the timeline `d`: two bytes, its owner, a byte, a count and the references.
fn timeline_items(d: &[u8], id: u64, version: u32) -> Option<Vec<u64>> {
    let (_, at) = header(d, id)?;
    let mut c = Cursor { d, p: at + 2 };
    reference(&mut c, version)?;
    c.u8()?;
    let count = c.count(1)?;
    let mut out = Vec::with_capacity(count.min(1 << 16));
    for _ in 0..count {
        out.extend(reference(&mut c, version)?.id());
    }
    Some(out)
}

/// Whether the flags of the timeline item `d` are clear: the two bytes in front of its
/// reference to its state object (`00 00`, since stream version 5 also `01 00 00`; a
/// suppressed item has `01` there).
fn flags_clear(d: &[u8], states: &BTreeSet<u64>, version: u32) -> bool {
    let at = references_at(d, states, version).last().map(|&(_, p)| p);
    at.is_some_and(|p| p >= HEADER + 2 && d[p - 2..p] == [0, 0])
}

/// What a Remove feature removes: the reference that ends where its first text of 36 GUID
/// characters starts (the creation item of an occurrence).
fn removes(d: &[u8], version: u32) -> Option<u64> {
    const TEXT: usize = 4 + 2 * 36;
    let guid = |p: usize| {
        d[p..p + 4] == [36, 0, 0, 0]
            && d[p + 4..p + TEXT].chunks(2).all(|c| c[1] == 0 && (c[0].is_ascii_hexdigit() || c[0] == b'-'))
    };
    (HEADER..d.len().saturating_sub(TEXT)).filter(|&p| guid(p)).find_map(|p| {
        REFERENCE_LENGTHS.iter().find_map(|&back| {
            let mut c = Cursor { d, p: p.checked_sub(back)? };
            let target = reference(&mut c, version)?;
            (c.p == p).then_some(target.id()).flatten()
        })
    })
}

/// For each occurrence a feature of the timeline made: whether the timeline leaves it in
/// the design (docs/fusion/FORMAT.md "The timeline"). An occurrence is there by a creation
/// item that is an item of a timeline with clear flags, brought back at least as often as
/// removed; Remove and put-back features count when they are such items too. `None` when a
/// timeline is not read: nothing is then known to be removed.
fn left_by_timeline<'a>(
    of: &dyn Fn(&str) -> Vec<(u64, &'a [u8])>,
    occurrences: &BTreeSet<u64>,
    version: u32,
) -> Option<HashMap<u64, bool>> {
    let mut items = BTreeSet::new();
    for (id, d) in of(TIMELINE) {
        items.extend(timeline_items(d, id, version)?);
    }
    let states: BTreeSet<u64> = of(ITEM_STATE).into_iter().map(|(id, _)| id).collect();
    let counts = |id: u64, d: &[u8]| items.contains(&id) && flags_clear(d, &states, version);
    let creations = of(CREATION);
    let records: BTreeSet<u64> = creations.iter().map(|&(id, _)| id).collect();
    let put_back = of(PUT_BACK);
    let backs: BTreeSet<u64> = put_back.iter().map(|&(id, _)| id).collect();
    // for each creation item: put back (by a feature other than the one that made it)
    // less removed
    let mut balance: HashMap<u64, i64> = HashMap::new();
    for (id, d) in of(REMOVE) {
        if let Some(target) = removes(d, version).filter(|_| counts(id, d)) {
            *balance.entry(target).or_insert(0) -= 1;
        }
    }
    let made_by: HashMap<u64, BTreeSet<u64>> = creations
        .iter()
        .map(|&(id, d)| (id, references_to(d, &backs, version)))
        .collect();
    for &(id, d) in put_back.iter().filter(|&&(id, d)| counts(id, d)) {
        for record in references_to(d, &records, version) {
            if !made_by[&record].contains(&id) {
                *balance.entry(record).or_insert(0) += 1;
            }
        }
    }
    let mut left: HashMap<u64, bool> = HashMap::new();
    for &(id, d) in &creations {
        let Some(&(occurrence, _)) = references_at(d, occurrences, version).first() else {
            continue;
        };
        let stays = counts(id, d) && 1 + balance.get(&id).copied().unwrap_or(0) > 0;
        *left.entry(occurrence).or_insert(false) |= stays;
    }
    Some(left)
}

impl Structure {
    /// The structure from the two streams of a design's segment folder.
    pub fn of(meta_stream: &[u8], bulk: &[u8]) -> Result<Structure, String> {
        let meta = meta(meta_stream)?;
        let version = meta.version;
        let objects = objects(&meta, bulk)?;
        let of = |guid: &str| -> Vec<(u64, &[u8])> {
            let classes = meta.classes.iter().filter(|c| c.guid == guid);
            let ids: BTreeSet<u64> = classes.flat_map(|c| c.objects.iter().copied()).collect();
            ids.into_iter()
                .filter_map(|id| Some((id, *objects.get(&id)?)))
                .collect()
        };
        let mut out = Structure {
            stream_version: version,
            others: meta.others.clone(),
            blobs_read: true,
            ..Structure::default()
        };
        let losses = &mut out.losses;

        // the blobs, by the component that owns their container
        let owner = |d: &[u8]| last_reference(d, version).and_then(Ref::id);
        let catalogue_containers: BTreeSet<u64> = meta.classes.iter()
            .filter(|class| class.guid == CONTAINER && class.version == 4)
            .flat_map(|class| class.objects.iter().copied()).collect();
        let containers: HashMap<u64, Option<u64>> = of(CONTAINER)
            .into_iter()
            .map(|(id, d)| (id, owner(d)))
            .collect();
        let mut blobs: BTreeMap<Option<u64>, Vec<BlobList>> = BTreeMap::new();
        for (guid, history) in [(BLOB_HISTORY, true), (BLOB_MODEL, false)] {
            for (id, d) in of(guid) {
                let Some((name, mut bodies, container)) = blob_object(d, id, !history, version) else {
                    out.blobs_read = false;
                    lose(losses, "blob-object-unread", "a blob object is not read");
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let catalogue = container.id().filter(|cid| catalogue_containers.contains(cid)).and_then(|cid| {
                    current_body_catalogue(objects.get(&cid)?, cid, version)
                });
                let Some(catalogue) = catalogue else {
                    // Keep the readable components usable. Setting blobs_read=false
                    // would invoke the legacy all-cache-bodies fallback.
                    lose(losses, "body-catalogue-unread", "blob omitted: current bodies cannot be distinguished from cached bodies");
                    continue;
                };
                // Some catalogue entries are mesh bodies, absent from the BREP table.
                let body_table_len = bodies.len();
                bodies.retain(|(_, body)| catalogue.contains(body));
                let component = container
                    .id()
                    .and_then(|c| containers.get(&c).copied().flatten());
                blobs.entry(component).or_default().push(BlobList {
                    name,
                    history,
                    bodies,
                    body_table_len,
                });
            }
        }
        // what each listed body keeps for its display: the one box object it refers to
        let box_ids: BTreeSet<u64> = of(BODY_BOX).into_iter().map(|(id, _)| id).collect();
        for &(_, body) in blobs.values().flatten().flat_map(|list| &list.bodies) {
            let refers = objects.get(&body).map(|d| references_to(d, &box_ids, version));
            let mut ids = refers.iter().flatten();
            if let (Some(id), None) = (ids.next(), ids.next()) {
                if let Some(read) = objects.get(id).and_then(|d| body_box(d)) {
                    out.boxes.insert(body, read);
                }
            }
        }
        for (id, d) in of(COMPONENT) {
            let name = component_name(d, version);
            if name.is_none() {
                lose(losses, "component-unnamed", "a component's name is not found");
            }
            out.components.push(Component {
                id,
                name,
                blobs: blobs.remove(&Some(id)).unwrap_or_default(),
            });
        }
        for _ in blobs.into_values().flatten() {
            out.blobs_read = false;
            lose(
                losses,
                "blob-without-component",
                "the component of a blob that lists bodies is not found",
            );
        }

        // the occurrences, and the list of each component that names them
        let occurrences = of(OCCURRENCE);
        let ids: BTreeSet<u64> = occurrences.iter().map(|&(id, _)| id).collect();
        let lists: HashMap<u64, (Option<u64>, BTreeSet<u64>)> = of(OCCURRENCES_OF)
            .into_iter()
            .map(|(id, d)| (id, (owner(d), references_to(d, &ids, version))))
            .collect();
        let known: BTreeSet<u64> = out.components.iter().map(|c| c.id).collect();
        let left = left_by_timeline(&of, &ids, version);
        let mut roots = 0;
        for (id, d) in occurrences {
            let Some((placed, count, tail)) = occurrence(d, id, version) else {
                lose(losses, "occurrence-unread", "an occurrence is not read");
                continue;
            };
            if count > 1 {
                lose(
                    losses,
                    "occurrence-several-components",
                    "an occurrence refers to several components: the last is taken",
                );
            }
            let placed = match placed {
                Ref::Here(component) if known.contains(&component) => Placed::Component(component),
                Ref::Other { id: object, key } => {
                    if !out.others.iter().any(|o| o.key == key) {
                        lose(
                            losses,
                            "other-design-unknown",
                            "an occurrence places a design the list of other designs does not hold",
                        );
                    }
                    Placed::Other {
                        key,
                        object,
                        guid: tail.guid,
                    }
                }
                _ => {
                    lose(
                        losses,
                        "occurrence-unread",
                        "an occurrence is not read",
                    );
                    continue;
                }
            };
            let (parent, listed) = match tail.parent {
                Ref::Null => {
                    roots += 1;
                    (None, true)
                }
                parent => match parent.id().and_then(|list| lists.get(&list)) {
                    Some((Some(component), names)) if known.contains(component) => {
                        (Some(*component), names.contains(&id))
                    }
                    _ => {
                        lose(
                            losses,
                            "occurrence-parent-unknown",
                            "the component an occurrence is placed in is not found",
                        );
                        continue;
                    }
                },
            };
            let removed = !listed && left.as_ref().and_then(|l| l.get(&id)) == Some(&false);
            if removed {
                lose(
                    losses,
                    "occurrence-removed",
                    "an occurrence the timeline removed is not in the design",
                );
            } else if !listed {
                lose(
                    losses,
                    "occurrence-unlisted",
                    "an occurrence is not in the list of the component it is placed in, and the timeline does not say that it was removed",
                );
            }
            out.occurrences.push(Occurrence {
                id,
                name: (!tail.name.is_empty()).then_some(tail.name),
                placed,
                parent,
                listed,
                removed,
                transform: tail.transform,
            });
        }
        if roots != 1 {
            lose(
                losses,
                "root-occurrence",
                "the design has not exactly one root occurrence",
            );
        }
        Ok(out)
    }

    /// The component the root occurrence places.
    pub fn root(&self) -> Option<u64> {
        let mut roots = self.occurrences.iter().filter(|o| o.parent.is_none());
        match (roots.next(), roots.next()) {
            (Some(Occurrence { placed: Placed::Component(id), .. }), None) => Some(*id),
            _ => None,
        }
    }
}

/// The folder of the design's segment in the archive members `names`: one of [`SEGMENTS`]
/// below the active asset folder (`FusionAssetName...[Active]`).
fn design_folder<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    names
        .filter_map(|n| n.strip_suffix("/MetaStream.dat"))
        .filter(|f| {
            let asset = f.split('/').next().unwrap_or_default();
            asset.starts_with("FusionAssetName")
                && asset.contains("[Active]")
                && SEGMENTS.iter().any(|s| f.ends_with(s))
        })
        .min()
}

/// The segment folder and the two streams (`MetaStream.dat`, `BulkStream.dat`) of the design
/// in the archive `data` (a `.f3d`).
pub(crate) fn streams(data: &[u8]) -> Result<(String, Vec<u8>, Vec<u8>), Error> {
    let unreadable = Error::Unreadable;
    let members = zip::members(data).map_err(unreadable)?;
    let folder = design_folder(members.iter().map(|m| m.name.as_str())).ok_or_else(|| {
        Error::Unsupported("no design segment in an active FusionAssetName folder".into())
    })?;
    let read = |name: &str| -> Result<Vec<u8>, Error> {
        let path = format!("{folder}/{name}");
        let member = members.iter().find(|m| m.name == path);
        let member = member.ok_or_else(|| Error::Unreadable(format!("{path} is missing")))?;
        zip::read(data, member).map_err(unreadable)
    };
    Ok((folder.to_string(), read("MetaStream.dat")?, read("BulkStream.dat")?))
}

/// Each object's bytes in the bulk stream, from its offset to the next object's.
pub(crate) fn objects<'a>(meta: &Meta, bulk: &'a [u8]) -> Result<HashMap<u64, &'a [u8]>, String> {
    let mut offsets: Vec<usize> = Vec::with_capacity(meta.index.len() + 1);
    for &(_, at) in &meta.index {
        match usize::try_from(at).ok().filter(|&at| at <= bulk.len()) {
            Some(at) => offsets.push(at),
            None => return Err("BulkStream.dat is shorter than its directory says".into()),
        }
    }
    offsets.push(bulk.len());
    offsets.sort_unstable();
    let mut objects: HashMap<u64, &[u8]> = HashMap::with_capacity(meta.index.len());
    for &(id, at) in &meta.index {
        let at = at as usize;
        let next = offsets[offsets.partition_point(|&o| o <= at).min(offsets.len() - 1)];
        objects.insert(id, &bulk[at..next.max(at)]);
    }
    Ok(objects)
}

/// The structure of the design in the archive `data` (a `.f3d`).
pub fn of_design(data: &[u8]) -> Result<Structure, Error> {
    let (folder, meta_stream, bulk) = streams(data)?;
    let mut out = Structure::of(&meta_stream, &bulk).map_err(Error::Unreadable)?;
    out.folder = folder.split('/').next().unwrap_or_default().to_string();
    Ok(out)
}

/// The designs of a file with their structure.
pub struct File {
    /// The design to open, as the `Manifest.json` of a `.f3z` names it.
    pub root: Option<String>,
    /// Each design ([`crate::designs`]) with its structure, or why that is not read.
    pub designs: Vec<(String, Result<Structure, Error>)>,
}

/// The structure of every design of the file `data` (a `.f3d` or a `.f3z`). In a `.f3z` the
/// other designs an occurrence places are looked up among the members
/// ([`OtherDesign::member`]); one that is not found is a loss of the design that places it,
/// as every such occurrence of a lone `.f3d` is.
pub fn of_file(data: &[u8]) -> Result<File, Error> {
    Ok(of_designs(data, &crate::designs(data)?))
}

/// As [`of_file`], for the designs of the file already taken out of it ([`crate::designs`]).
pub fn of_designs(data: &[u8], designs: &[(String, Vec<u8>)]) -> File {
    of_members(crate::root_name(data), designs)
}

/// As [`of_designs`], with the root design the file names ([`crate::root_name`]) in place
/// of the file.
pub fn of_members(root: Option<String>, designs: &[(String, Vec<u8>)]) -> File {
    let extras: Vec<Extras> = designs.iter().map(|(_, d)| extras(d)).collect();
    let mut out = Vec::with_capacity(designs.len());
    for (number, (name, design)) in designs.iter().enumerate() {
        let mut structure = of_design(design);
        if let Ok(s) = &mut structure {
            let names = designs.iter().map(|(n, _)| n.as_str());
            resolve(s, &extras[number], names.zip(&extras));
        }
        out.push((name.clone(), structure));
    }
    File { root, designs: out }
}

/// What a design of a `.f3z` says about the other designs beside its streams.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Extras {
    /// `RedirectionsStream.dat`: (member, lineage URN, version URN) of each design.
    pub redirections: Vec<(String, String, String)>,
    /// `Properties.dat`: the URNs of the design's own versions.
    pub versions: Vec<String>,
}

fn extras(design: &[u8]) -> Extras {
    let mut out = Extras::default();
    let Ok(members) = zip::members(design) else {
        return out;
    };
    let read = |name: &str, skip: usize| -> Option<serde_json::Value> {
        let member = members.iter().find(|m| m.name == name)?;
        serde_json::from_slice(zip::read(design, member).ok()?.get(skip..)?).ok()
    };
    if let Some(json) = read("RedirectionsStream.dat", 0) {
        for d in json["designs"].as_array().into_iter().flatten() {
            let text = |key: &str| d[key].as_str().unwrap_or_default().to_string();
            out.redirections
                .push((text("targetFileName"), text("lineageUrn"), text("versionUrn")));
        }
    }
    // a u32 byte count in front of the JSON
    if let Some(json) = read("Properties.dat", 4) {
        let uris = json["OldVersionUris"].as_array().into_iter().flatten();
        out.versions = uris.filter_map(|u| Some(u.as_str()?.to_string())).collect();
    }
    out
}

/// The id of a version URN (`...:vf.<id>?version=N`) or a lineage URN (`...lineage:<id>`).
fn urn_id(urn: &str) -> &str {
    let tail = urn.rsplit(':').next().unwrap_or_default();
    let tail = tail.strip_prefix("vf.").unwrap_or(tail);
    tail.split('?').next().unwrap_or_default()
}

/// Sets the member of each other design of `structure` that is found among `designs` (name
/// and extras of every design of the file), by the redirections of the design `own`, the
/// versions a design names as its own, or the lineage; an occurrence of a design that is not
/// found becomes a loss.
pub fn resolve<'a>(
    structure: &mut Structure,
    own: &Extras,
    designs: impl Iterator<Item = (&'a str, &'a Extras)> + Clone,
) {
    let member = |target: &str| {
        let mut names = designs.clone().map(|(name, _)| name);
        names.find(|n| *n == target || n.rsplit('/').next() == Some(target))
    };
    for other in &mut structure.others {
        let by_version = own.redirections.iter().find(|r| r.2 == other.urn);
        let by_lineage = || {
            let id = urn_id(&other.urn);
            let mut all = own.redirections.iter();
            all.find(|r| !id.is_empty() && urn_id(&r.1) == id)
        };
        let old = || {
            let mut all = designs.clone();
            all.find(|(_, e)| e.versions.contains(&other.urn))
        };
        other.member = by_version
            .and_then(|r| member(&r.0))
            .or_else(|| old().map(|(name, _)| name))
            .or_else(|| by_lineage().and_then(|r| member(&r.0)))
            .map(str::to_string);
    }
    for occurrence in &structure.occurrences {
        let Placed::Other { key, .. } = &occurrence.placed else {
            continue;
        };
        let found = structure.others.iter().find(|o| o.key == *key);
        if found.is_none_or(|o| o.member.is_none()) {
            lose(
                &mut structure.losses,
                "other-design-unresolved",
                "an occurrence places another design that is not found in the file",
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn s8(text: &str) -> Vec<u8> {
        let mut out = (text.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out
    }

    pub(crate) fn s16(text: &str) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        units.iter().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
        out
    }

    /// A reference to `id` as a stream of `version` writes it.
    pub(crate) fn plain(id: u64, version: u32) -> Vec<u8> {
        let mut out = vec![1];
        out.extend_from_slice(&id.to_le_bytes());
        if version == CLASS_IN_REFERENCE {
            out.extend(s8(COMPONENT));
        }
        out.extend([0, 0]);
        out
    }

    fn into_other(id: u64, key: u64) -> Vec<u8> {
        let mut out = vec![1];
        out.extend_from_slice(&id.to_le_bytes());
        out.push(1);
        out.extend_from_slice(&key.to_le_bytes());
        out.push(0);
        out.extend(s8(COMPONENT));
        out.push(0);
        out
    }

    /// The two streams of a design: `objects` are (class GUID, id, name, fields).
    pub(crate) fn streams(
        version: u32,
        objects: &[(&str, u64, &str, Vec<u8>)],
        others: &[(u64, &str, &str)],
    ) -> (Vec<u8>, Vec<u8>) {
        let mut classes: Vec<&str> = objects.iter().map(|o| o.0).collect();
        classes.dedup();
        let mut bulk = Vec::new();
        let mut index = Vec::new();
        for (class, id, name, fields) in objects {
            index.push((*id, bulk.len() as u64));
            let place = classes.iter().position(|c| c == class).unwrap();
            bulk.extend(3u32.to_le_bytes());
            bulk.extend(format!("{}", 256 + place).bytes());
            bulk.extend(id.to_le_bytes());
            bulk.extend(s8(name));
            bulk.extend(fields);
        }
        let mut meta = s8("Design");
        meta.extend(0u32.to_le_bytes());
        meta.extend(s16("00000000-0000-0000-0000-000000000000"));
        match version >= 7 {
            true => [1234, version, 0, 0].iter().for_each(|v: &u32| meta.extend(v.to_le_bytes())),
            false => {
                meta.extend([7, 9, 0, 8]);
                meta.extend(version.to_le_bytes());
            }
        }
        meta.extend(s8("Design"));
        meta.extend(s8("Fusion"));
        meta.extend([1u32.to_le_bytes(), 0u32.to_le_bytes()].concat());
        meta.extend((classes.len() as u32).to_le_bytes());
        for class in &classes {
            // the file writes a class's GUID in either case
            meta.extend(s8(&class.to_ascii_lowercase()));
            meta.extend(s8(""));
            meta.extend((if *class == CONTAINER { 4u32 } else { 2u32 }).to_le_bytes());
            meta.extend(s8("Component"));
            let ids: Vec<u64> = objects.iter().filter(|o| o.0 == *class).map(|o| o.1).collect();
            meta.extend((ids.len() as u32).to_le_bytes());
            ids.iter().for_each(|id| meta.extend(id.to_le_bytes()));
        }
        meta.extend(0u32.to_le_bytes());
        meta.extend((index.len() as u32).to_le_bytes());
        for (id, at) in &index {
            meta.extend(id.to_le_bytes());
            meta.extend(at.to_le_bytes());
        }
        meta.extend(0u32.to_le_bytes());
        meta.extend(1000u64.to_le_bytes());
        if version >= 5 {
            meta.extend((others.len() as u32).to_le_bytes());
            for (key, guid, urn) in others {
                meta.extend(key.to_le_bytes());
                meta.extend(s16(guid));
                meta.extend(s16(""));
                meta.extend(s16(urn));
                meta.extend(s16(""));
                meta.extend(0u32.to_le_bytes());
            }
        }
        (meta, bulk)
    }

    /// A component's fields: something, its name, `00` and the reference to the root
    /// occurrence when it has one.
    pub(crate) fn component(name: &str, root_occurrence: Option<u64>, version: u32) -> Vec<u8> {
        let mut out = vec![0, 7, 0, 0, 0];
        out.extend(s16("PrismMaterial-018"));
        out.extend(s16(name));
        out.push(0);
        match root_occurrence {
            Some(id) => out.extend(plain(id, version)),
            None => out.push(0),
        }
        out
    }

    /// The fields of a component's list of occurrences.
    pub(crate) fn list(occurrences: &[u64], component: u64, version: u32) -> Vec<u8> {
        let mut out = vec![0];
        out.extend((!occurrences.is_empty() as u32).to_le_bytes());
        out.extend([0, 0]);
        if !occurrences.is_empty() {
            out.extend((occurrences.len() as u32).to_le_bytes());
            occurrences.iter().for_each(|&o| out.extend(plain(o, version)));
        }
        out.extend(plain(component, version));
        out
    }

    /// The fields of an occurrence of `placed` (a reference) in the list `parent`.
    pub(crate) fn occurrence_fields(
        placed: &[u8],
        matrix: Option<[f64; 16]>,
        name: &str,
        guid: &str,
        parent: Option<u64>,
        version: u32,
    ) -> Vec<u8> {
        let mut out = vec![1];
        out.extend(1u32.to_le_bytes());
        out.extend(placed);
        // the middle: an index, flags, the number after the colon, two GUIDs
        out.extend([0, 0, 0, 0, 1, 0, 2, 0, 0, 0]);
        out.extend(s16("0f0e0d0c"));
        out.extend(placed);
        match matrix {
            None => out.push(1),
            Some(m) => {
                out.push(0);
                m.iter().for_each(|v| out.extend(v.to_le_bytes()));
            }
        }
        out.extend(s16(name));
        out.extend(s16(guid));
        out.push(0);
        match parent {
            Some(list) => out.extend(plain(list, version)),
            None => out.push(0),
        }
        out
    }

    /// The fields of a blob object.
    pub(crate) fn blob(file: &str, bodies: &[(u64, u64)], container: u64, version: u32) -> Vec<u8> {
        let mut out = vec![0, 0];
        if file.ends_with(".smb") {
            out.extend(plain(900, version));
        }
        out.extend((bodies.len() as u32).to_le_bytes());
        for (key, object) in bodies {
            out.extend(key.to_le_bytes());
            out.extend(object.to_le_bytes());
        }
        out.extend(plain(container, version));
        out.push(0);
        out.extend(s16(file));
        out
    }

    /// A container's fields: a reference to its blob object, then its component.
    pub(crate) fn container(blob: u64, component: u64, version: u32) -> Vec<u8> {
        let ids: &[u64] = match blob { 40 => &[50,51,52,53,54], 41 => &[52], _ => &[] };
        container_with_bodies(blob, component, version, ids)
    }

    fn container_with_bodies(blob: u64, component: u64, version: u32, ids: &[u64]) -> Vec<u8> {
        let mut out = vec![0, 0, 0];
        out.extend(0u32.to_le_bytes());
        out.extend((ids.len() as u32).to_le_bytes());
        for id in ids { out.extend(plain(*id, version)); }
        out.extend([0, 0]);
        out.extend(plain(blob, version));
        out.extend(plain(component, version));
        out
    }

    #[test]
    fn current_catalogue_excludes_consumed_bodies_and_preserves_hidden_body_ids() {
        for v in [2, 3, 5, 8] {
            let (meta, bulk) = streams(v, &[
                (COMPONENT, 20, "", component("Part", Some(10), v)),
                (OCCURRENCE, 10, "rootInstance", occurrence_fields(&plain(20, v), None, "", "", None, v)),
                (CONTAINER, 30, "", container_with_bodies(40, 20, v, &[50, 52])),
                (BLOB_HISTORY, 40, "", blob("BREP.a.smbh", &[(7,50),(8,51),(9,52)],30,v)),
            ], &[]);
            let result = Structure::of(&meta, &bulk).unwrap();
            assert_eq!(result.components.iter().find(|c| c.id == 20).unwrap().blobs[0].bodies, vec![(7,50),(9,52)]);
        }
    }

    #[test]
    fn empty_or_unread_catalogue_never_restores_cached_bodies() {
        for fields in [container_with_bodies(40,20,2,&[]), vec![0,0,0]] {
            let (meta, bulk) = streams(2, &[
                (COMPONENT, 20, "", component("Part",Some(10),2)),
                (OCCURRENCE,10,"rootInstance",occurrence_fields(&plain(20,2),None,"","",None,2)),
                (CONTAINER,30,"",fields),
                (BLOB_HISTORY,40,"",blob("BREP.a.smbh",&[(7,50)],30,2)),
            ], &[]);
            let result = Structure::of(&meta,&bulk).unwrap();
            assert!(result.components.iter().find(|c| c.id == 20).unwrap().blobs.iter().all(|b| b.bodies.is_empty()));
        }
    }

    const MATRIX: [f64; 16] = [
        0.0, -1.0, 0.0, 2.54, 1.0, 0.0, 0.0, -0.5, 0.0, 0.0, 1.0, 3.0, 0.0, 0.0, 0.0, 1.0,
    ];

    /// A root component 3 with the part 20 placed twice in it, and the part's two blobs.
    pub(crate) fn design(version: u32) -> (Vec<u8>, Vec<u8>) {
        let v = version;
        let here = plain(20, v);
        streams(
            v,
            &[
                (COMPONENT, 3, "", component("Lego v1", Some(10), v)),
                (COMPONENT, 20, "", component("Würfel", None, v)),
                (OCCURRENCES_OF, 4, "", list(&[11, 12], 3, v)),
                (OCCURRENCES_OF, 21, "", list(&[], 20, v)),
                (OCCURRENCE, 10, "rootInstance", occurrence_fields(&plain(3, v), None, "", "", None, v)),
                (OCCURRENCE, 11, "", occurrence_fields(&here, Some(MATRIX), "", "", Some(4), v)),
                (OCCURRENCE, 12, "", occurrence_fields(&here, None, "Board:1", "", Some(4), v)),
                (CONTAINER, 30, "", container(40, 20, v)),
                (CONTAINER, 31, "", container(41, 20, v)),
                (CONTAINER, 32, "", container(42, 20, v)),
                (BLOB_HISTORY, 40, "", blob("BREP.a.smbh", &[(7, 50), (6, 51)], 30, v)),
                (BLOB_HISTORY, 42, "", blob("", &[], 32, v)),
                (BLOB_MODEL, 41, "", blob("BREP.b.smb", &[(0, 52)], 31, v)),
            ],
            &[],
        )
    }

    #[test]
    fn the_directory_gives_the_classes_and_every_objects_bytes() {
        for version in [3, 5, 8] {
            let (meta_stream, bulk) = design(version);
            let meta = meta(&meta_stream).unwrap();
            assert_eq!(meta.version, version);
            let guids: Vec<&str> = meta.classes.iter().map(|c| c.guid.as_str()).collect();
            assert_eq!(
                guids,
                [COMPONENT, OCCURRENCES_OF, OCCURRENCE, CONTAINER, BLOB_HISTORY, BLOB_MODEL]
            );
            assert_eq!(meta.classes[0].objects, [3, 20]);
            assert_eq!(meta.index.len(), 13);
            assert_eq!(meta.index[1].0, 20);
            let at = meta.index[1].1 as usize;
            assert_eq!(header(&bulk[at..], 20), Some((String::new(), HEADER + 4)));
            // cut off anywhere, it is refused and nothing panics
            for cut in 0..meta_stream.len() {
                let _ = super::meta(&meta_stream[..cut]);
                let _ = Structure::of(&meta_stream[..cut], &bulk);
            }
            for cut in (0..bulk.len()).step_by(7) {
                let _ = Structure::of(&meta_stream, &bulk[..cut]);
            }
        }
    }

    #[test]
    fn a_reference_has_three_forms() {
        let read = |bytes: &[u8], version| {
            let mut c = Cursor { d: bytes, p: 0 };
            reference(&mut c, version).filter(|_| c.p == bytes.len())
        };
        assert_eq!(read(&[0], 5), Some(Ref::Null));
        assert_eq!(read(&plain(9, 5), 5), Some(Ref::Here(9)));
        assert_eq!(plain(9, 5).len(), 11);
        // with the class of the target, in old streams
        assert_eq!(read(&plain(9, 3), 3), Some(Ref::Here(9)));
        assert_eq!(plain(9, 3).len(), 51);
        assert_eq!(read(&plain(9, 3), 5), None);
        // into another design
        assert_eq!(read(&into_other(3, 77), 8), Some(Ref::Other { id: 3, key: 77 }));
        assert_eq!(into_other(3, 77).len(), 60);
        assert_eq!(read(&[2, 0, 0], 5), None);
        assert_eq!(read(&plain(9, 5)[..10], 5), None);
    }

    #[test]
    fn occurrences_have_their_component_parent_and_transform_in_mm() {
        for version in [3, 4, 8] {
            let (meta, bulk) = design(version);
            let s = Structure::of(&meta, &bulk).unwrap();
            assert_eq!(s.losses, []);
            assert_eq!(s.root(), Some(3));
            let names: Vec<_> = s.components.iter().map(|c| c.name.as_deref()).collect();
            assert_eq!(names, [Some("Lego v1"), Some("Würfel")]);
            let [root, moved, named] = &s.occurrences[..] else {
                panic!("three occurrences")
            };
            assert_eq!((root.id, root.parent, root.listed), (10, None, true));
            assert_eq!(root.placed, Placed::Component(3));
            // a matrix by rows, its translation from centimetres
            assert_eq!((moved.id, moved.parent, moved.listed), (11, Some(3), true));
            assert_eq!(moved.placed, Placed::Component(20));
            assert_eq!(moved.transform[0], [0.0, -1.0, 0.0, 25.4]);
            assert_eq!(moved.transform[1], [1.0, 0.0, 0.0, -5.0]);
            assert_eq!(moved.transform[2], [0.0, 0.0, 1.0, 30.0]);
            assert_eq!(moved.transform[3], [0.0, 0.0, 0.0, 1.0]);
            assert_eq!(moved.name, None);
            // the identity is a flag, no matrix
            assert_eq!(named.name.as_deref(), Some("Board:1"));
            assert_eq!(named.transform[1], [0.0, 1.0, 0.0, 0.0]);
            assert_eq!(named.transform[2][3], 0.0);
        }
    }

    #[test]
    fn a_component_has_the_blobs_that_list_its_bodies() {
        let (meta, bulk) = design(5);
        let s = Structure::of(&meta, &bulk).unwrap();
        assert!(s.blobs_read);
        assert!(s.components[0].blobs.is_empty());
        let part = &s.components[1];
        let listed: Vec<_> = part.blobs.iter().map(|b| (b.name.as_str(), &b.bodies[..])).collect();
        assert_eq!(
            listed,
            [
                ("BREP.a.smbh", &[(7, 50), (6, 51)][..]),
                ("BREP.b.smb", &[(0, 52)][..])
            ]
        );
        let chosen: Vec<_> = part.body_blobs().map(|b| b.name.as_str()).collect();
        assert_eq!(chosen, ["BREP.a.smbh"]);
    }

    /// The fields of a box object: two references, the flag of the motion, the box.
    fn box_fields(motion: Option<[f64; 16]>, max: [f64; 3], min: [f64; 3], version: u32) -> Vec<u8> {
        let mut out = vec![0, 0];
        out.extend([2u32.to_le_bytes(), 2u32.to_le_bytes()].concat());
        out.extend(plain(901, version));
        out.extend(3u32.to_le_bytes());
        out.extend(plain(902, version));
        out.extend([0; 28]);
        match motion {
            None => out.push(1),
            Some(m) => {
                out.push(0);
                m.iter().for_each(|v| out.extend(v.to_le_bytes()));
            }
        }
        max.iter().chain(&min).for_each(|v| out.extend(v.to_le_bytes()));
        out.push(1);
        out
    }

    /// A body object's fields: references to another body, its container and its box
    /// objects among other bytes.
    fn body_fields(boxes: &[u64], version: u32) -> Vec<u8> {
        let mut out = vec![0, 1, 0, 0, 0];
        out.extend(plain(50, version));
        out.extend(plain(30, version));
        boxes.iter().for_each(|&b| out.extend(plain(b, version)));
        out.extend(s16("PrismMaterial-018"));
        out.extend(1.0f32.to_le_bytes());
        out
    }

    #[test]
    fn a_listed_body_has_what_its_box_object_holds() {
        const BODY: &str = "D3937028-C20C-4E65-B010-94AD418A5C20";
        for v in [3, 5, 8] {
            let (max, min) = ([3.25, 1.5, 1.125], [0.0, -0.5, 0.0]);
            let mut bad = MATRIX;
            bad[15] = 2.0;
            let (meta, bulk) = streams(
                v,
                &[
                    (COMPONENT, 20, "", component("Part", Some(10), v)),
                    (OCCURRENCE, 10, "rootInstance", occurrence_fields(&plain(20, v), None, "", "", None, v)),
                    (CONTAINER, 30, "", container(40, 20, v)),
                    (BLOB_HISTORY, 40, "", blob("BREP.a.smbh", &[(7, 50), (6, 51), (5, 52), (4, 53), (3, 54)], 30, v)),
                    (BODY, 50, "", body_fields(&[60], v)),
                    (BODY, 51, "", body_fields(&[61], v)),
                    // a matrix whose last row is not 0 0 0 1; two box objects; one that is cut off
                    (BODY, 52, "", body_fields(&[62], v)),
                    (BODY, 53, "", body_fields(&[60, 61], v)),
                    (BODY, 54, "", body_fields(&[63], v)),
                    (BODY_BOX, 60, "", box_fields(None, max, min, v)),
                    (BODY_BOX, 61, "", box_fields(Some(MATRIX), max, min, v)),
                    (BODY_BOX, 62, "", box_fields(Some(bad), max, min, v)),
                    (BODY_BOX, 63, "", vec![0; 30]),
                ],
                &[],
            );
            let s = Structure::of(&meta, &bulk).unwrap();
            assert_eq!(s.losses, []);
            assert_eq!(s.boxes.keys().copied().collect::<Vec<_>>(), [50, 51]);
            // centimetres in the file; the flag says that there is no motion
            let plain = &s.boxes[&50];
            assert_eq!(plain.motion, None);
            assert_eq!((plain.min, plain.max), ([0.0, -5.0, 0.0], [32.5, 15.0, 11.25]));
            let moved = &s.boxes[&51];
            let motion = moved.motion.unwrap();
            assert_eq!(motion[0], [0.0, -1.0, 0.0, 25.4]);
            assert_eq!(motion[2], [0.0, 0.0, 1.0, 30.0]);
            assert_eq!(moved.max, [32.5, 15.0, 11.25]);
            for cut in (0..bulk.len()).step_by(5) {
                let _ = Structure::of(&meta, &bulk[..cut]);
            }
        }
    }

    #[test]
    fn what_is_not_read_is_a_loss() {
        let v = 5;
        let other = into_other(3, 77);
        let (meta, bulk) = streams(
            v,
            &[
                (COMPONENT, 3, "", component("Root", Some(10), v)),
                (COMPONENT, 20, "", vec![0; 12]),
                (OCCURRENCES_OF, 4, "", list(&[11], 3, v)),
                (OCCURRENCE, 10, "rootInstance", occurrence_fields(&plain(3, v), None, "", "", None, v)),
                (OCCURRENCE, 11, "", occurrence_fields(&other, None, "", "guid-77", Some(4), v)),
                // placed in the root, whose list does not name it
                (OCCURRENCE, 12, "", occurrence_fields(&plain(20, v), None, "", "", Some(4), v)),
                // a matrix whose last row is not 0 0 0 1
                (OCCURRENCE, 13, "", occurrence_fields(&plain(20, v), Some([2.0; 16]), "", "", Some(4), v)),
                // its parent is no list
                (OCCURRENCE, 14, "", occurrence_fields(&plain(20, v), None, "", "", Some(3), v)),
                (CONTAINER, 30, "", container(40, 20, v)),
                (BLOB_HISTORY, 40, "", vec![9, 9, 9]),
            ],
            &[(77, "guid-77", "urn:adsk.wipprod:fs.file:vf.AbC?version=2")],
        );
        let mut s = Structure::of(&meta, &bulk).unwrap();
        let codes = |s: &Structure| -> Vec<(&str, usize)> {
            s.losses.iter().map(|l| (l.code, l.count)).collect()
        };
        assert_eq!(
            codes(&s),
            [
                ("blob-object-unread", 1),
                ("component-unnamed", 1),
                ("occurrence-unlisted", 1),
                ("occurrence-unread", 1),
                ("occurrence-parent-unknown", 1),
            ]
        );
        assert!(!s.blobs_read);
        let ids: Vec<u64> = s.occurrences.iter().map(|o| o.id).collect();
        assert_eq!(ids, [10, 11, 12]);
        assert!(!s.occurrences[2].listed);
        let placed = Placed::Other {
            key: 77,
            object: 3,
            guid: "guid-77".into(),
        };
        assert_eq!(s.occurrences[1].placed, placed);

        // the other design: by the version the redirections name, by a design's own old
        // versions, by the lineage; else a loss
        let extras = |member: &str, lineage: &str, version: &str, old: &[&str]| Extras {
            redirections: vec![(member.into(), lineage.into(), version.into())],
            versions: old.iter().map(|s| s.to_string()).collect(),
        };
        let urn = s.others[0].urn.clone();
        let none = Extras::default();
        let cases = [
            (extras("b.f3d", "", &urn, &[]), none.clone(), Some("b.f3d")),
            (none.clone(), extras("", "", "", &[&urn]), Some("b.f3d")),
            (extras("b.f3d", "urn:adsk.wipprod:dm.lineage:AbC", "", &[]), none.clone(), Some("b.f3d")),
            (extras("c.f3d", "urn:adsk.wipprod:dm.lineage:AbC", "", &[]), none.clone(), None),
            (none.clone(), none.clone(), None),
        ];
        for (own, of_b, member) in cases {
            let mut resolved = s.clone();
            resolve(&mut resolved, &own, [("a.f3d", &own), ("b.f3d", &of_b)].into_iter());
            assert_eq!(resolved.others[0].member.as_deref(), member);
            let lost = resolved.losses.iter().any(|l| l.code == "other-design-unresolved");
            assert_eq!(lost, member.is_none());
        }
        resolve(&mut s, &none, std::iter::empty());
        assert_eq!(codes(&s).last(), Some(&("other-design-unresolved", 1)));
    }

    /// A timeline item's end: its flags in front of the reference to its state object 100.
    fn item_end(flags: &[u8], v: u32) -> Vec<u8> {
        [flags.to_vec(), plain(100, v), vec![0]].concat()
    }

    /// The creation item of `occurrence`, made by `feature`.
    fn creation(occurrence: u64, feature: u64, flags: &[u8], v: u32) -> Vec<u8> {
        [vec![0, 0], plain(occurrence, v), item_end(flags, v), plain(feature, v), plain(900, v)].concat()
    }

    /// A Remove feature of the creation item `target`.
    fn remove(target: u64, flags: &[u8], v: u32) -> Vec<u8> {
        let mut out = vec![0; 14];
        out.extend(plain(target, v));
        out.extend(s16("00000000-0000-0000-0000-000000000000"));
        out.extend([0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        out.extend(s16("RemoveInstance"));
        out.extend(plain(901, v));
        out.extend(item_end(flags, v));
        out
    }

    /// The feature that brings the occurrence of the creation item `record` back after `remove`.
    fn put_back(remove: u64, record: u64, v: u32) -> Vec<u8> {
        [vec![0, 0], plain(remove, v), plain(record, v), plain(record, v), item_end(&[0, 0], v)].concat()
    }

    fn timeline(items: &[u64], v: u32) -> Vec<u8> {
        let mut out = [vec![0, 0], plain(902, v), vec![1]].concat();
        out.extend((items.len() as u32).to_le_bytes());
        items.iter().for_each(|&i| out.extend(plain(i, v)));
        out
    }

    #[test]
    fn the_timeline_says_which_unlisted_occurrences_were_removed() {
        for v in [3, 4, 8] {
            // since stream version 5 an item has three flag bytes
            let (clear, set): (&[u8], &[u8]) = if v >= 5 { (&[1, 0, 0], &[1, 1, 0]) } else { (&[0, 0], &[1, 1]) };
            let part = plain(20, v);
            let placed = |id: u64| (OCCURRENCE, id, "", occurrence_fields(&part, None, "", "", Some(4), v));
            let objects = vec![
                (COMPONENT, 3, "", component("Root", Some(10), v)),
                (COMPONENT, 20, "", component("Part", None, v)),
                (OCCURRENCES_OF, 4, "", list(&[11], 3, v)),
                (OCCURRENCE, 10, "rootInstance", occurrence_fields(&plain(3, v), None, "", "", None, v)),
                placed(11),
                placed(12),
                placed(13),
                placed(14),
                placed(15),
                placed(16),
                placed(17),
                placed(18),
                (ITEM_STATE, 100, "", vec![0; 8]),
                (CREATION, 61, "", creation(11, 90, clear, v)),
                // removed
                (CREATION, 62, "", creation(12, 90, clear, v)),
                // removed and put back
                (CREATION, 63, "", creation(13, 90, clear, v)),
                // made by a suppressed feature
                (CREATION, 64, "", creation(14, 90, set, v)),
                // no item of the timeline any more
                (CREATION, 65, "", creation(15, 90, clear, v)),
                // removed by a suppressed Remove
                (CREATION, 66, "", creation(16, 90, clear, v)),
                // made by a put-back, then removed
                (CREATION, 67, "", creation(18, 81, clear, v)),
                (REMOVE, 70, "", remove(62, clear, v)),
                (REMOVE, 71, "", remove(63, clear, v)),
                (REMOVE, 72, "", remove(66, set, v)),
                (REMOVE, 73, "", remove(67, clear, v)),
                (PUT_BACK, 80, "", put_back(71, 63, v)),
                (PUT_BACK, 81, "", put_back(70, 67, v)),
                (TIMELINE, 30, "", timeline(&[61, 62, 63, 64, 66, 67, 70, 71, 72, 73, 80, 81], v)),
                (TIMELINE, 31, "", timeline(&[], v)),
            ];
            let (meta, bulk) = streams(v, &objects, &[]);
            let s = Structure::of(&meta, &bulk).unwrap();
            let state: Vec<(u64, bool, bool)> = s.occurrences.iter().map(|o| (o.id, o.listed, o.removed)).collect();
            assert_eq!(
                state,
                [
                    (10, true, false),
                    (11, true, false),
                    (12, false, true),
                    (13, false, false),
                    (14, false, true),
                    (15, false, true),
                    (16, false, false),
                    // no feature made it: nothing says that it was removed
                    (17, false, false),
                    (18, false, true),
                ],
                "stream version {v}"
            );
            let codes: Vec<(&str, usize)> = s.losses.iter().map(|l| (l.code, l.count)).collect();
            assert_eq!(codes, [("occurrence-removed", 4), ("occurrence-unlisted", 3)]);
            // a timeline that is not read proves nothing
            let mut cut = objects.clone();
            cut[26].3.truncate(20);
            let (meta, bulk) = streams(v, &cut, &[]);
            let s = Structure::of(&meta, &bulk).unwrap();
            assert!(s.occurrences.iter().all(|o| !o.removed));
        }
    }

    #[test]
    fn the_design_segment_is_the_one_of_the_active_asset_folder() {
        let folder = |names: &[&'static str]| design_folder(names.iter().copied());
        assert_eq!(
            folder(&[
                "FusionAssetName[Active]/FusionACTSegmentType1/MetaStream.dat",
                "FusionAssetName[Active]/FusionDesignSegmentType1/MetaStream.dat",
                "FusionAssetName[Active]/FusionDesignSegmentType1/BulkStream.dat",
            ]),
            Some("FusionAssetName[Active]/FusionDesignSegmentType1")
        );
        assert_eq!(
            folder(&["FusionAssetName_2[Active]/Design1/MetaStream.dat"]),
            Some("FusionAssetName_2[Active]/Design1")
        );
        assert_eq!(
            folder(&["FusionAssetName/Design1/MetaStream.dat", "Toolpath[Active]/x"]),
            None
        );
    }
}
