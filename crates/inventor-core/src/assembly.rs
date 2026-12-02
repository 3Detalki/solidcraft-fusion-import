//! The document stream `UFRxDoc` of an assembly (docs/inventor/FORMAT.md section 8, "`UFRxDoc`" and
//! "Reading it", "After the list"): the document's own record, the list of the files it
//! refers to and the blocks that tie each occurrence to one of them.

use crate::layouts::{
    self, AssemblyLayout, BlockEnd, BlockHead, BlockLayout, EmptyListAt, SectionValue,
};
use crate::{cfb, Error};

/// What a reference is, by the extension of its file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Part,
    Assembly,
    Other,
}

impl Kind {
    pub fn of(file_name: &str) -> Kind {
        let lower = file_name.to_lowercase();
        if lower.ends_with(".ipt") {
            Kind::Part
        } else if lower.ends_with(".iam") {
            Kind::Assembly
        } else {
            Kind::Other
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Part => "part",
            Kind::Assembly => "sub-assembly",
            Kind::Other => "other",
        }
    }
}

/// `kind flags` of an entry: a member of a family, referenced without an occurrence.
pub const MEMBER: u32 = 0x20;
pub const NO_OCCURRENCE: u32 = 0x10;
/// `z` of an entry: the factory behind a family member.
pub const FACTORY: u16 = 0x2000;

/// One entry of the list of referenced files.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// Its place in the list, from 0.
    pub index: usize,
    /// The path as the file stores it (absolute on the machine that saved it, mostly).
    pub stored_path: String,
    /// The file name (the last part of the stored path).
    pub file_name: String,
    pub kind: Kind,
    /// The stored path relative to the folder of the document's own stored path, as names
    /// (`..` to go up); none when the two lie on different drives or shares.
    pub relative: Option<Vec<String>>,
    pub location: String,
    pub location_kind: u16,
    pub display_name: String,
    /// The referenced document's internal name (its guid B) and revision (guid A).
    pub internal_name: String,
    pub revision: String,
    /// The number by which the occurrences name this reference, and how many there are.
    pub id: u32,
    pub uses: u32,
    pub flags: u32,
    pub kind_flags: u32,
    /// The row of the family table when the entry is a member of a family.
    pub member: Option<String>,
    /// The family's file behind a member.
    pub factory: bool,
    /// The key of the storage `LocalDocs/KEY` when the document is kept inside the assembly.
    pub embedded: Option<String>,
}

impl Reference {
    pub fn no_occurrence(&self) -> bool {
        self.kind_flags & NO_OCCURRENCE != 0
    }
}

/// The document's own record and its list of references.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The release that saved the file.
    pub year: u32,
    pub revision: String,
    pub internal_name: String,
    /// The path the file had on the machine that saved it last.
    pub stored_path: String,
    /// The name the list carries (a name the document had before; never a reference).
    pub list_name: String,
    pub references: Vec<Reference>,
    /// The keys of the storages `LocalDocs/KEY` the file holds.
    pub local_docs: Vec<String>,
    /// How many other files (images, spreadsheets, imported files) the document links.
    pub other_files: usize,
    /// The blocks after the list, or why they cannot be read.
    pub blocks: Result<Vec<Block>, String>,
}

/// One block after the list (FORMAT.md "After the list"): which document an occurrence places.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// 0 and 2: an occurrence; 1: not an occurrence.
    pub kind: u32,
    /// The `id` of a reference, or 0: the occurrence has no document.
    pub reference_id: u32,
    pub occurrence_id: u32,
    /// The number after the colon in the default name.
    pub instance: u32,
    /// The occurrence's name where one is stored, else empty.
    pub name: String,
    /// In the block of a factory behind a member occurrence: that occurrence's id; else 0.
    pub member: u32,
}

impl Block {
    /// Whether the block stands for an occurrence of its own.
    pub fn is_occurrence(&self) -> bool {
        self.kind != 1 && self.member == 0
    }
}

/// The document's own record only (internal name, revision, stored path).
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    pub year: u32,
    pub revision: String,
    pub internal_name: String,
    pub stored_path: String,
}

fn guid_text(g: &[u8]) -> String {
    let h = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let rev = |b: &[u8]| h(&b.iter().rev().copied().collect::<Vec<u8>>());
    format!(
        "{}-{}-{}-{}-{}",
        rev(&g[0..4]),
        rev(&g[4..6]),
        rev(&g[6..8]),
        h(&g[8..10]),
        h(&g[10..16])
    )
}

/// Reads at an offset; every read answers `None` past the end, so a guess at a wrong offset
/// fails quietly.
struct At<'a>(&'a [u8]);

impl At<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        self.0
            .get(at..at.checked_add(2)?)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, at: usize) -> Option<u32> {
        self.0
            .get(at..at.checked_add(4)?)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&self, at: usize) -> Option<u64> {
        self.0
            .get(at..at.checked_add(8)?)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn guid(&self, at: usize) -> Option<String> {
        self.0.get(at..at.checked_add(16)?).map(guid_text)
    }
    /// A text16 of at most `max` characters; without control characters unless `control`.
    fn text(&self, at: usize, max: usize, control: bool) -> Option<(String, usize)> {
        let n = self.u32(at)? as usize;
        if n > max {
            return None;
        }
        let end = at + 4 + 2 * n;
        let units: Vec<u16> = self
            .0
            .get(at + 4..end)?
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if !control && units.iter().any(|&u| u < 0x20) {
            return None;
        }
        Some((String::from_utf16(&units).ok()?, end))
    }
}

const STAMP: usize = 14;
const TEXT_MAX: usize = 2048;

/// A version stamp at `at` (FORMAT.md "Reading it"): mark + N, N 1 or a release up to the
/// file's own, a time that is 0 or has 0x01 as its top byte.
fn stamp(d: &At, at: usize, layout: &AssemblyLayout) -> bool {
    let (Some(head), Some(time)) = (d.u16(at), d.u64(at + 6)) else {
        return false;
    };
    let n = (head & 0xFF) as u32;
    head & 0xFF00 == layout.stamp_mark
        && n >= 1
        && n <= layout.major
        && (time == 0 || time >> 56 == 1)
}

/// The own record, and the offset after it.
fn own_record(d: &At, layout: &AssemblyLayout) -> Result<(Own, usize), String> {
    let (lo, hi) = AssemblyLayout::FIRST_STAMP;
    let first = (lo..hi)
        .step_by(2)
        .find(|&at| stamp(d, at, layout) && stamp(d, at + STAMP + 2, layout))
        .ok_or("no version stamps at its start")?;
    let mut at = first + 2 * STAMP + 2;
    // the message (creation message, schema message, or empty), when stamps follow it
    if let Some((_, end)) = d.text(at, 8 * TEXT_MAX, true) {
        if stamp(d, end + 2, layout) {
            at = end;
        }
    }
    while stamp(d, at + 2, layout) {
        at += 2 + STAMP;
    }
    let gap = layout.own_gap;
    let revision = d.guid(at).ok_or("ends inside its own record")?;
    let internal_name = d.guid(at + 16 + gap).ok_or("ends inside its own record")?;
    let (stored_path, end) = d
        .text(at + 32 + gap, TEXT_MAX, false)
        .ok_or("its own stored path does not read")?;
    let own = Own {
        year: layout.year,
        revision,
        internal_name,
        stored_path,
    };
    Ok((own, end))
}

/// One entry of the list at `at` (FORMAT.md "The list of references"), and the offset after it.
fn entry(d: &At, at: usize, index: usize) -> Option<(Reference, usize)> {
    let (stored_path, at) = d.text(at, TEXT_MAX, false)?;
    if stored_path.is_empty() {
        return None;
    }
    let flags = d.u32(at)?;
    let (location, at) = d.text(at + 4, TEXT_MAX, false)?;
    let location_kind = d.u16(at)?;
    let (display_name, at) = d.text(at + 2, TEXT_MAX, false)?;
    if d.u32(at)? != 0 || d.u16(at + 6)? != 0 {
        return None;
    }
    let z = d.u16(at + 4)?;
    let internal_name = d.guid(at + 8)?;
    let revision = d.guid(at + 24)?;
    let id = d.u32(at + 40)?;
    let uses = d.u32(at + 44)?;
    let kind_flags = d.u32(at + 52)?;
    let mut end = at + 56;
    let mut member = None;
    if kind_flags & MEMBER != 0 {
        let (row, after) = d.text(end, TEXT_MAX, false)?;
        d.u32(after)?;
        member = Some(row);
        end = after + 4;
    }
    let (file_name, embedded) = match embedded_name(&stored_path) {
        Some((key, name)) => (name, Some(key)),
        None => (file_name(&stored_path).to_string(), None),
    };
    let reference = Reference {
        index,
        kind: Kind::of(&file_name),
        file_name,
        stored_path,
        relative: None,
        location,
        location_kind,
        display_name,
        internal_name,
        revision,
        id,
        uses,
        flags,
        kind_flags,
        member,
        factory: z == FACTORY,
        embedded,
    };
    Some((reference, end))
}

/// `**CONTAINER*LocalDocs*KEY*NAME`: the key and the name of a document kept inside the file.
fn embedded_name(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("**")?;
    let parts: Vec<&str> = rest.split('*').collect();
    match parts.as_slice() {
        [_, "LocalDocs", key, name] if !key.is_empty() && !name.is_empty() => {
            Some((key.to_string(), name.to_string()))
        }
        _ => None,
    }
}

/// The list at `at`, when it reads whole: its name, entries and end.
fn list_at(d: &At, at: usize) -> Option<(String, Vec<Reference>, usize)> {
    let count = d.u32(at)? as usize;
    // an entry takes at least 72 bytes
    if count > d.0.len().saturating_sub(at) / 72 {
        return None;
    }
    let (name, mut p) = d.text(at + 4, TEXT_MAX, false)?;
    if d.u32(p)? != 0 {
        return None;
    }
    p += 4;
    let mut references = Vec::with_capacity(count);
    for index in 0..count {
        let (r, next) = entry(d, p, index)?;
        references.push(r);
        p = next;
    }
    Some((name, references, p))
}

/// Steps through the bytes after the list; every failure says where and what.
struct Walk<'a> {
    d: &'a At<'a>,
    at: usize,
}

impl Walk<'_> {
    fn end<T>(&self, v: Option<T>) -> Result<T, String> {
        v.ok_or_else(|| format!("the stream ends at offset {:#x}", self.at))
    }
    fn u8(&mut self) -> Result<u8, String> {
        let v = self.end(self.d.0.get(self.at).copied())?;
        self.at += 1;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let v = self.end(self.d.u32(self.at))?;
        self.at += 4;
        Ok(v)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.end(self.d.0.get(self.at..self.at.saturating_add(n)))?;
        self.at += n;
        Ok(())
    }
    /// `n` bytes that must be 0.
    fn zeros(&mut self, n: usize, what: &str) -> Result<(), String> {
        let b = self.end(self.d.0.get(self.at..self.at.saturating_add(n)))?;
        if b.iter().any(|&x| x != 0) {
            return Err(format!("{what}: not zero at offset {:#x}", self.at));
        }
        self.at += n;
        Ok(())
    }
    fn text(&mut self, what: &str) -> Result<String, String> {
        let (t, end) = self
            .d
            .text(self.at, TEXT_MAX, true)
            .ok_or_else(|| format!("{what}: no text at offset {:#x}", self.at))?;
        self.at = end;
        Ok(t)
    }
    /// A count that the rest of the stream can hold at `least` bytes each.
    fn count(&mut self, least: usize, what: &str) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n > self.d.0.len().saturating_sub(self.at) / least {
            return Err(format!(
                "{what}: a count of {n} at offset {:#x}",
                self.at - 4
            ));
        }
        Ok(n)
    }

    /// One property section of a block: its values are stepped over.
    fn section(&mut self) -> Result<(), String> {
        let n = self.count(11, "section")?;
        if self.u32()? as usize != n {
            return Err(format!(
                "section: its two counts differ at offset {:#x}",
                self.at - 8
            ));
        }
        for _ in 0..n {
            if self.u8()? > 1 {
                return Err(format!(
                    "section: an entry starts with neither 0 nor 1 at offset {:#x}",
                    self.at - 1
                ));
            }
            let key = self.u8()?;
            let values = self.count(2, "section entry")?;
            for _ in 0..values {
                if self.u8()? != key {
                    return Err(format!(
                        "section: a value without its key {key:#04x} at offset {:#x}",
                        self.at - 1
                    ));
                }
                match layouts::section_value(key) {
                    SectionValue::Byte => self.skip(1)?,
                    SectionValue::Word => self.skip(4)?,
                    SectionValue::Guid => self.skip(16)?,
                    SectionValue::Text => {
                        self.text("section")?;
                    }
                }
            }
            self.zeros(4, "section entry end")?;
        }
        Ok(())
    }

    /// The other files: their count.
    fn other_files(&mut self, layout: &BlockLayout) -> Result<usize, String> {
        if layout.lead {
            self.zeros(1, "before the other files")?;
        }
        let n = self.count(layout.other_head + 22, "other files")?;
        for _ in 0..n {
            self.skip(layout.other_head)?;
            self.text("other file")?;
            self.skip(4)?;
            self.text("other file")?;
            self.skip(2)?;
            self.text("other file")?;
            self.zeros(8, "other file end")?;
        }
        Ok(n)
    }

    fn blocks(&mut self, layout: &BlockLayout) -> Result<Vec<Block>, String> {
        if layout.lead {
            self.zeros(1, "before the blocks")?;
        }
        let n = self.count(29, "blocks")?;
        let mut out = Vec::with_capacity(n);
        // a block of kind 1 without a reference puts 20 bytes into the head of the next
        let mut longer = false;
        for i in 0..n {
            let fail = |why: String| format!("block {} of {n}: {why}", i + 1);
            let kind = self.u32()?;
            if kind > 2 {
                return Err(fail(format!("kind {kind:#x} at offset {:#x}", self.at - 4)));
            }
            if longer {
                self.skip(16)?;
                self.zeros(4, "after the inserted id").map_err(fail)?;
            }
            let reference_id = self.u32()?;
            let occurrence_id = self.u32()?;
            self.u32()?;
            let instance = self.u32()?;
            let name = self.text("name").map_err(fail)?;
            self.zeros(4, "head").map_err(fail)?;
            let sections = match layout.head {
                BlockHead::Short { extra } => {
                    if self.u8()? != 1 {
                        return Err(fail(format!("head: no 1 at offset {:#x}", self.at - 1)));
                    }
                    if extra > 0 {
                        if self.u8()? > 1 {
                            return Err(fail(format!(
                                "head: f above 1 at offset {:#x}",
                                self.at - 1
                            )));
                        }
                        self.zeros(extra - 1, "head").map_err(fail)?;
                    }
                    reference_id != 0
                }
                BlockHead::Flags => {
                    let flags = self.u32()?;
                    if flags & !layouts::BLOCK_FLAGS_MAY != layouts::BLOCK_FLAGS_ALWAYS {
                        return Err(fail(format!(
                            "head: flags {flags:#010x} at offset {:#x}",
                            self.at - 4
                        )));
                    }
                    self.u32()?;
                    let has = self.u8()?;
                    if has > 1 {
                        return Err(fail(format!(
                            "head: {has} where 0 or 1 says whether sections follow"
                        )));
                    }
                    self.zeros(7, "head").map_err(fail)?;
                    has == 1
                }
            };
            if sections {
                self.section().map_err(fail)?;
                self.section().map_err(fail)?;
            }
            if sections || matches!(layout.end, BlockEnd::Zeros(_)) {
                let links = self.count(24, "links").map_err(fail)?;
                for _ in 0..links {
                    self.text("link").map_err(fail)?;
                    self.skip(16)?;
                    let n = self.count(1, "link").map_err(fail)?;
                    self.skip(n)?;
                }
                self.zeros(4, "after the links").map_err(fail)?;
            }
            let member = self.u32()?;
            match layout.end {
                BlockEnd::Zeros(n) => self.zeros(n, "end").map_err(fail)?,
                BlockEnd::Named => {
                    self.zeros(2, "end").map_err(fail)?;
                    self.skip(4)?;
                    self.text("end").map_err(fail)?;
                    self.zeros(1, "end").map_err(fail)?;
                }
            }
            longer = kind == 1 && reference_id == 0;
            out.push(Block {
                kind,
                reference_id,
                occurrence_id,
                instance,
                name,
                member,
            });
        }
        Ok(out)
    }
}

/// The count of other files and the blocks that follow the list ending at `at`.
fn after_list(d: &At, at: usize, layout: &AssemblyLayout) -> (usize, Result<Vec<Block>, String>) {
    let Some(blocks) = &layout.blocks else {
        return (
            0,
            Err(format!(
                "the blocks after the list of references are not decoded for release {}",
                layout.year
            )),
        );
    };
    let mut w = Walk { d, at };
    match w.other_files(blocks) {
        Err(why) => (0, Err(why)),
        Ok(n) => (n, w.blocks(blocks)),
    }
}

/// Whether an empty list may stand at `at` (FORMAT.md "Reading it").
fn empty_place(d: &At, at: usize, layout: &AssemblyLayout) -> bool {
    let check = || -> Option<bool> {
        Some(match layout.empty_list {
            EmptyListAt::AfterStamp => {
                d.u16(at.checked_sub(2)?)? != 0 && stamp(d, at.checked_sub(16)?, layout)
            }
            EmptyListAt::After54 => {
                let s = d.u16(at.checked_sub(54)?)?;
                (0x10..0x30).contains(&s) && d.u16(at - 38)? == 0 && d.u32(at - 4)? == 0
            }
            EmptyListAt::After22 => {
                d.u32(at.checked_sub(18)?)? == 0
                    && d.u16(at - 14)? == 1
                    && d.u16(at - 6)? == 0
                    && d.u32(at - 4)? == 0
            }
        })
    };
    check().unwrap_or(false)
}

/// The file name of a stored path (after the last `\` or `/`).
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The root of a Windows path (`c:` or `\\server\share`, lower case) and its names.
fn split_windows(path: &str) -> Option<(String, Vec<&str>)> {
    if let Some(rest) = path.strip_prefix("\\\\") {
        let mut parts = rest.split(['\\', '/']).filter(|p| !p.is_empty());
        let server = parts.next()?;
        let share = parts.next()?;
        return Some((
            format!("\\\\{server}\\{share}").to_lowercase(),
            parts.collect(),
        ));
    }
    let b = path.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        let names = path[2..]
            .split(['\\', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        return Some((path[..2].to_lowercase(), names));
    }
    None
}

/// `target` relative to the folder of `own` (both stored Windows paths), as names with `..`
/// to go up; none when they lie on different drives or shares or one is not absolute.
pub fn relative(own: &str, target: &str) -> Option<Vec<String>> {
    let (own_root, own_names) = split_windows(own)?;
    let (root, names) = split_windows(target)?;
    if own_root != root || own_names.is_empty() || names.is_empty() {
        return None;
    }
    let folder = &own_names[..own_names.len() - 1];
    let common = folder
        .iter()
        .zip(&names)
        .take_while(|(a, b)| a.to_lowercase() == b.to_lowercase())
        .count();
    let mut out: Vec<String> =
        std::iter::repeat_n("..".to_string(), folder.len() - common).collect();
    out.extend(names[common..].iter().map(|s| s.to_string()));
    Some(out)
}

/// The release, the `UFRxDoc` stream and the `LocalDocs` keys of the compound file in `data`.
fn open(data: &[u8]) -> Result<(u32, Vec<u8>, Vec<String>), Error> {
    let mut local = Vec::new();
    let streams = cfb::streams_where(data, &mut |path| {
        if let Some(rest) = path.strip_prefix("LocalDocs/") {
            if let Some(key) = rest.split('/').next() {
                if !local.iter().any(|k| k == key) {
                    local.push(key.to_string());
                }
            }
            return false;
        }
        path == "UFRxDoc"
            || path == "RSeStorage/RSeDb"
            || path.ends_with("/RSeDb") && !path.contains("LocalDocs")
    })?;
    let fail = |why: &str| Error::Format(why.to_string());
    let db = streams
        .iter()
        .find(|s| s.path == "RSeStorage/RSeDb")
        .or_else(|| streams.iter().find(|s| s.path.ends_with("/RSeDb")))
        .ok_or_else(|| fail("not an Inventor file: no database header (RSeDb)"))?;
    let major = *db
        .data
        .get(22)
        .ok_or_else(|| fail("database header (RSeDb) too short"))? as u32;
    let ufr = streams
        .into_iter()
        .find(|s| s.path == "UFRxDoc")
        .ok_or_else(|| {
            fail(&format!(
                "release {}: no document stream (UFRxDoc)",
                major + 1996
            ))
        })?;
    Ok((major + 1996, ufr.data, local))
}

/// The own record of the Inventor file in `data` (a part or an assembly).
pub fn read_own(data: &[u8]) -> Result<Own, Error> {
    let (year, ufr, _) = open(data)?;
    own_of(&ufr, year)
}

fn own_of(ufr: &[u8], year: u32) -> Result<Own, Error> {
    let layout = AssemblyLayout::for_year(year);
    own_record(&At(ufr), &layout)
        .map(|(own, _)| own)
        .map_err(|why| {
            Error::Format(format!(
                "document stream (UFRxDoc) of release {year}: {why}"
            ))
        })
}

/// The document of the assembly in `data`: its own record and its list of references.
pub fn read(data: &[u8]) -> Result<Document, Error> {
    let (year, ufr, local_docs) = open(data)?;
    read_stream(&ufr, year, local_docs)
}

/// The document from a `UFRxDoc` stream of a file saved by release `year`.
pub fn read_stream(ufr: &[u8], year: u32, local_docs: Vec<String>) -> Result<Document, Error> {
    let layout = AssemblyLayout::for_year(year);
    let d = At(ufr);
    let fail = |why: &str| {
        Error::Format(format!(
            "document stream (UFRxDoc) of release {year}: {why}"
        ))
    };
    let (own, start) = own_record(&d, &layout).map_err(|why| fail(&why))?;
    for at in start..ufr.len().saturating_sub(11) {
        let Some(count) = d.u32(at) else { break };
        if count == 0 && !empty_place(&d, at, &layout) {
            continue;
        }
        if let Some((list_name, mut references, end)) = list_at(&d, at) {
            for r in &mut references {
                if r.embedded.is_none() {
                    r.relative = relative(&own.stored_path, &r.stored_path);
                }
            }
            let (other_files, blocks) = after_list(&d, end, &layout);
            return Ok(Document {
                year,
                revision: own.revision,
                internal_name: own.internal_name,
                stored_path: own.stored_path,
                list_name,
                references,
                local_docs,
                other_files,
                blocks,
            });
        }
    }
    Err(fail("no list of referenced files found"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn text(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        out.extend((units.len() as u32).to_le_bytes());
        for u in units {
            out.extend(u.to_le_bytes());
        }
    }

    fn stamp_bytes(out: &mut Vec<u8>, head: u16, time: u64) {
        out.extend(head.to_le_bytes());
        out.extend([0, 0, 0x30, 0x2a]);
        out.extend(time.to_le_bytes());
    }

    pub(crate) struct Entry<'a> {
        pub path: &'a str,
        pub internal: u8,
        pub kind_flags: u32,
        pub member: Option<&'a str>,
    }

    pub(crate) fn entry(path: &str, internal: u8) -> Entry<'_> {
        Entry {
            path,
            internal,
            kind_flags: 1,
            member: None,
        }
    }

    /// A `UFRxDoc` of release `year` as FORMAT.md section 8 describes it: head, own record
    /// with internal name `[own; 16]`, representation names, the list at the place an
    /// empty list stands (or after `filler` bytes), then a little more.
    pub(crate) fn ufrxdoc(
        year: u32,
        own: u8,
        own_path: &str,
        entries: &[Entry],
        filler: usize,
    ) -> Vec<u8> {
        let n = (year - 1996) as u16;
        let mark = if year >= 2012 { 0x4000 } else { 0x8000 };
        let time = 0x01d7_0000_0000_0000u64;
        let mut d = vec![0u8; if year >= 2022 { 0x3c } else { 0x36 }];
        stamp_bytes(&mut d, mark + n, time);
        d.extend([0, 0]);
        stamp_bytes(&mut d, mark + n, time);
        text(
            &mut d,
            "Document N:\\Templates\\Standard.iam was created using in-development software\r\n",
        );
        d.extend([0, 0]);
        stamp_bytes(&mut d, mark + 1, 0);
        d.extend([0, 0]);
        stamp_bytes(&mut d, mark + n, time);
        d.extend([0x11; 16]); // revision
        d.extend(if year <= 2007 {
            vec![0u8; 2]
        } else {
            vec![0u8; 4]
        });
        d.extend([own; 16]);
        text(&mut d, own_path);
        d.extend([0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        text(&mut d, "Default");
        text(&mut d, "DesignView");
        d.extend(2u32.to_le_bytes());
        text(&mut d, "Default");
        d.extend(2u32.to_le_bytes());
        d.extend(vec![0u8; filler]);
        if year >= 2022 {
            stamp_bytes(&mut d, mark + n, time);
            d.extend(0x20u16.to_le_bytes());
        } else if year >= 2015 {
            for u in [0x18u16, 1, 0, 0, 1, 1, 0, 0, 0] {
                d.extend(u.to_le_bytes());
            }
            d.extend([
                0xe1, 0x81, 0x0f, 0xe6, 0xd0, 0x11, 0xb3, 0x49, 0x07, 0x7e, 0xc3, 0x93, 0, 0, 0, 6,
            ]);
            d.extend([
                0xe1, 0x81, 0x0f, 0xe6, 0xd0, 0x11, 0xb3, 0x49, 0x07, 0x7e, 0xc3, 0x93, 0, 0, 0, 6,
            ]);
            d.extend(0u32.to_le_bytes());
        } else {
            for u in [0x17u16, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0] {
                d.extend(u.to_le_bytes());
            }
        }
        d.extend((entries.len() as u32).to_le_bytes());
        text(&mut d, "");
        d.extend(0u32.to_le_bytes());
        for (i, e) in entries.iter().enumerate() {
            text(&mut d, e.path);
            d.extend(1u32.to_le_bytes());
            text(&mut d, "Workspace");
            d.extend(1u16.to_le_bytes());
            text(&mut d, "");
            d.extend([0, 0, 0, 0, 0, 0, 0, 0]);
            d.extend([e.internal; 16]);
            d.extend([0x22; 16]);
            for v in [i as u32 + 1, 1, 0, e.kind_flags] {
                d.extend(v.to_le_bytes());
            }
            if let Some(row) = e.member {
                text(&mut d, row);
                d.extend(0u32.to_le_bytes());
            }
        }
        d.extend(vec![0u8; 40]);
        d
    }

    /// A compound file holding an Inventor document of release `year` with this `UFRxDoc`.
    pub(crate) fn file(year: u32, ufr: &[u8], more: &[(&str, &[u8])]) -> Vec<u8> {
        let mut db = vec![0u8; 32];
        db[22] = (year - 1996) as u8;
        let mut streams: Vec<(&str, &[u8])> = vec![("UFRxDoc", ufr), ("RSeStorage/RSeDb", &db)];
        streams.extend_from_slice(more);
        crate::cfb::tests::build(&streams)
    }

    #[test]
    fn reads_the_list_in_each_layout() {
        for year in [2007, 2011, 2014, 2016, 2019, 2021, 2022, 2025] {
            let entries = [
                entry("C:\\Work\\Box\\Lid.ipt", 7),
                entry("C:\\Work\\Parts\\Screw.IPT", 8),
                entry("C:\\Work\\Box\\Sub\\Inner.iam", 9),
            ];
            let ufr = ufrxdoc(year, 5, "C:\\Work\\Box\\Box.iam", &entries, 0);
            let doc = read(&file(year, &ufr, &[])).unwrap_or_else(|e| panic!("{year}: {e}"));
            assert_eq!(doc.year, year);
            assert_eq!(doc.stored_path, "C:\\Work\\Box\\Box.iam");
            assert_eq!(doc.internal_name, guid_text(&[5; 16]));
            let names: Vec<_> = doc
                .references
                .iter()
                .map(|r| (r.file_name.as_str(), r.kind))
                .collect();
            assert_eq!(
                names,
                [
                    ("Lid.ipt", Kind::Part),
                    ("Screw.IPT", Kind::Part),
                    ("Inner.iam", Kind::Assembly)
                ],
                "{year}"
            );
            let rel: Vec<_> = doc
                .references
                .iter()
                .map(|r| r.relative.clone().unwrap().join("/"))
                .collect();
            assert_eq!(rel, ["Lid.ipt", "../Parts/Screw.IPT", "Sub/Inner.iam"]);
            assert_eq!(doc.references[1].internal_name, guid_text(&[8; 16]));
            assert_eq!(doc.references[2].id, 3);
        }
    }

    #[test]
    fn an_empty_list_only_where_it_stands() {
        for year in [2014, 2016, 2023] {
            let ufr = ufrxdoc(year, 5, "C:\\A\\Empty.iam", &[], 0);
            let doc = read(&file(year, &ufr, &[])).unwrap();
            assert!(doc.references.is_empty(), "{year}");
            // a zero count elsewhere is no list: with the place broken there is none
            let mut broken = ufr.clone();
            let at = broken.len() - 40 - 12;
            broken[at - 4] = 0x55; // the u32 0 or the u16 before the count
            broken[at - 1] = 0x55;
            broken[at - 2] = 0;
            broken[at - 3] = 0x55;
            let e = read(&file(year, &broken, &[])).unwrap_err().to_string();
            assert!(
                e.contains("no list of referenced files found"),
                "{year}: {e}"
            );
        }
    }

    #[test]
    fn a_list_away_from_its_place_is_found_by_its_entries() {
        let entries = [entry("C:\\A\\b.ipt", 3)];
        let ufr = ufrxdoc(2019, 5, "C:\\A\\a.iam", &entries, 300);
        let doc = read(&file(2019, &ufr, &[])).unwrap();
        assert_eq!(doc.references.len(), 1);
    }

    #[test]
    fn members_factories_and_documents_inside() {
        let mut member = entry("C:\\A\\Bolt-01.ipt", 3);
        member.kind_flags = 0x21;
        member.member = Some("Bolt-01");
        let inside = entry("**C:\\A\\a.iam*LocalDocs*xKey1*Inner.ipt", 4);
        let ufr = ufrxdoc(
            2022,
            5,
            "C:\\A\\a.iam",
            &[member, inside, entry("C:\\A\\Bolt.ipt", 6)],
            0,
        );
        let doc = read(&file(2022, &ufr, &[("LocalDocs/xKey1", b"x")])).unwrap();
        let r = &doc.references;
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].member.as_deref(), Some("Bolt-01"));
        assert_eq!(
            (
                r[1].file_name.as_str(),
                r[1].embedded.as_deref(),
                r[1].relative.is_none()
            ),
            ("Inner.ipt", Some("xKey1"), true)
        );
        assert_eq!(doc.local_docs, ["xKey1"]);
        assert_eq!(r[2].file_name, "Bolt.ipt");
    }

    #[test]
    fn named_reasons() {
        let e = read(b"not a compound file").unwrap_err().to_string();
        assert!(e.contains("compound file"), "{e}");
        let no_ufr = crate::cfb::tests::build(&[("RSeStorage/RSeDb", &[0u8; 32])]);
        assert!(read(&no_ufr)
            .unwrap_err()
            .to_string()
            .contains("no document stream (UFRxDoc)"));
        let e = read(&file(2019, &[0u8; 300], &[])).unwrap_err().to_string();
        assert!(e.contains("release 2019: no version stamps"), "{e}");
    }

    #[test]
    fn relative_paths() {
        let r = |a, b| relative(a, b).map(|v| v.join("/"));
        assert_eq!(
            r("C:\\P\\Asm\\top.iam", "c:\\p\\parts\\x.ipt").as_deref(),
            Some("../parts/x.ipt")
        );
        assert_eq!(r("C:\\P\\top.iam", "D:\\P\\x.ipt"), None);
        assert_eq!(
            r("\\\\srv\\share\\P\\top.iam", "\\\\SRV\\Share\\P\\Q\\x.ipt").as_deref(),
            Some("Q/x.ipt")
        );
        assert_eq!(r("C:\\top.iam", "C:\\x.ipt").as_deref(), Some("x.ipt"));
        assert_eq!(file_name("C:\\a\\b.ipt"), "b.ipt");
    }
}
