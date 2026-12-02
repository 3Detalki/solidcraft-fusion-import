//! The part file: its compound-file streams, the release that saved it, and the raw nodes of
//! its segments (docs/inventor/FORMAT.md sections 1 and 2).

use std::collections::BTreeMap;
use std::io::Read;

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

use crate::layouts::Layout;
use crate::{cfb, Error};

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// No stream of a part comes near this; it keeps a damaged file from asking for all memory.
const MAX_INFLATED: usize = 512 << 20;

fn err<T>(message: String) -> Result<T, Error> {
    Err(Error::Format(message))
}

/// Unpacks a zlib or Zstandard stream.
pub fn inflate(data: &[u8]) -> Result<Vec<u8>, Error> {
    match inflate_within(data, MAX_INFLATED)? {
        Some(out) => Ok(out),
        None if data.len() >= 4 && data[..4] == ZSTD_MAGIC => {
            err("a stream unpacks to more than is plausible".into())
        }
        None => Err(zlib_error(TINFLStatus::HasMoreOutput)),
    }
}

fn zlib_error(status: TINFLStatus) -> Error {
    let e = miniz_oxide::inflate::DecompressError {
        status,
        output: Vec::new(),
    };
    Error::Format(format!("zlib stream: {e}"))
}

/// As [`inflate`]; `None` when the stream unpacks to more than `limit` bytes. The result
/// holds no memory beyond its bytes.
pub fn inflate_within(data: &[u8], limit: usize) -> Result<Option<Vec<u8>>, Error> {
    if data.len() >= 4 && data[..4] == ZSTD_MAGIC {
        let mut decoder = ruzstd::decoding::StreamingDecoder::new(data)
            .map_err(|e| Error::Format(format!("Zstandard stream: {e}")))?;
        // the frame tells its size: one too large is not decoded at all (decoding up to the
        // limit took the limit's memory twice and more beside the packed data)
        if decoder.decoder.content_size() as usize > limit {
            return Ok(None);
        }
        let mut out = Vec::new();
        decoder
            .by_ref()
            .take(limit as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|e| Error::Format(format!("Zstandard stream: {e}")))?;
        if out.len() > limit {
            return Ok(None);
        }
        out.shrink_to_fit();
        return Ok(Some(out));
    }
    // As miniz_oxide's own decompress-to-a-vector, but for the memory: the decompressor's
    // state is made first, so that the output is the newest block and can grow where it
    // lies, and it grows by half, not to twice its size (a solid of 37 MB once needed a
    // block of 24 MB and one of 48 MB at the same time).
    let flags = inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER
        | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut decoder = Box::<DecompressorOxide>::default();
    let mut input = data;
    let mut out: Vec<u8> = vec![0; input.len().saturating_mul(2).min(limit)];
    let mut at = 0;
    loop {
        let (status, read, written) = decompress(&mut decoder, input, &mut out, at, flags);
        at += written;
        match status {
            TINFLStatus::Done => {
                out.truncate(at);
                out.shrink_to_fit();
                return Ok(Some(out));
            }
            TINFLStatus::HasMoreOutput => {
                if read > input.len() {
                    return Err(zlib_error(status));
                }
                input = &input[read..];
                if out.len() >= limit {
                    return Ok(None);
                }
                let more = (out.len() / 2).max(1 << 16);
                out.resize(out.len().saturating_add(more).min(limit), 0);
            }
            _ => return Err(zlib_error(status)),
        }
    }
}

/// Bounds-checked little-endian reader over a byte slice.
#[derive(Clone)]
pub struct Cursor<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Cursor { data, pos: 0 }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        match self.pos.checked_add(n) {
            Some(end) if end <= self.data.len() => {
                let b = &self.data[self.pos..end];
                self.pos = end;
                Ok(b)
            }
            _ => err(format!(
                "read of {n} bytes at {} passes the end ({})",
                self.pos,
                self.data.len()
            )),
        }
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Error> {
        self.take(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, Error> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn f64(&mut self) -> Result<f64, Error> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Text with a length in bytes, one byte per character.
    pub fn text8(&mut self) -> Result<String, Error> {
        let n = self.u32()? as usize;
        Ok(self.take(n)?.iter().map(|&b| b as char).collect())
    }

    /// Text with a length in characters, two bytes per character.
    pub fn text16(&mut self) -> Result<String, Error> {
        let n = self.u32()? as usize;
        if n > 0x10000 {
            return err(format!("implausible text length {n}"));
        }
        let units: Vec<u16> = self
            .take(2 * n)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }

    /// The first eight hex digits of a type identifier (its first four bytes, little-endian).
    pub fn type_id(&mut self) -> Result<String, Error> {
        let b = self.take(16)?;
        Ok(format!(
            "{:08x}",
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        ))
    }
}

/// One node of a segment as it lies in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct RawNode {
    /// 1-based position in the stream.
    pub number: u32,
    /// First eight hex digits of the type identifier.
    pub type_id: String,
    pub data: Vec<u8>,
}

struct Meta {
    ident: String,
    /// (is a node, length)
    blocks: Vec<(bool, usize)>,
    types: Vec<String>,
}

/// Segment name, its blocks as (is a node, length) and the type names of its nodes.
type MetaParts = (String, Vec<(bool, usize)>, Vec<String>);

fn read_meta(raw: &[u8]) -> Result<MetaParts, Error> {
    let mut c = Cursor::new(raw);
    c.text8()?;
    c.u16()?;
    c.skip(16)?;
    let name = c.text16()?;
    c.skip(16 + 12)?;
    c.text8()?;
    c.text8()?;
    c.skip(1)?;
    let inflated = inflate(&raw[c.pos..])?;
    let mut body = Cursor::new(&inflated);
    body.skip(14)?;
    let count = body.u32()? as usize;
    if count > inflated.len() {
        return err(format!(
            "{count} blocks in a table of {} bytes",
            inflated.len()
        ));
    }
    let mut blocks = Vec::with_capacity(count);
    for _ in 0..count {
        let v = body.u32()?;
        blocks.push((v & 0x8000_0000 != 0, (v & 0x7FFF_FFFF) as usize));
    }
    body.u32()?;
    let n = body.u32()? as usize;
    body.skip(n.saturating_mul(10))?;
    body.u32()?;
    let n = body.u32()? as usize;
    body.skip(n.saturating_mul(28))?;
    body.u32()?;
    let count = body.u32()? as usize;
    if count > inflated.len() {
        return err(format!(
            "{count} types in a table of {} bytes",
            inflated.len()
        ));
    }
    let mut types = Vec::with_capacity(count);
    for _ in 0..count {
        types.push(body.type_id()?);
        body.skip(12)?;
    }
    Ok((name, blocks, types))
}

fn skip_tail(c: &mut Cursor) -> Result<(), Error> {
    if c.u8()? == 0 {
        return Ok(());
    }
    let n = c.u32()?;
    if n & 0x8000_0000 != 0 {
        return Ok(());
    }
    for _ in 0..n {
        c.text8()?;
        match c.u32()? {
            1 => c.skip(3)?,
            3 | 7 => c.skip(4)?,
            8 | 10 => c.skip(6)?,
            11 => c.skip(10)?,
            14 => {
                c.skip(2)?;
                let len = c.u32()? as usize;
                c.skip(len)?;
            }
            kind => return err(format!("node tail property of kind {kind}")),
        }
    }
    c.skip(4)?;
    let count = c.u32()?;
    if count > 0 {
        c.skip(8)?;
        for _ in 0..count {
            c.text8()?;
            c.skip(4)?;
        }
    }
    Ok(())
}

fn read_nodes(raw: &[u8], meta: &Meta, layout: &Layout) -> Result<Vec<RawNode>, Error> {
    let inflated = inflate(
        raw.get(18..)
            .ok_or_else(|| Error::Format("segment data stream is too short".into()))?,
    )?;
    split_nodes(inflated, meta, layout)
}

/// The nodes in the inflated data stream of a segment. The largest node keeps the stream's
/// own memory (the solid node is nearly all of its segment: a copy of it was the most
/// memory an import took).
fn split_nodes(mut inflated: Vec<u8>, meta: &Meta, layout: &Layout) -> Result<Vec<RawNode>, Error> {
    let mut c = Cursor::new(&inflated);
    // type and place of each node's data
    let mut found: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
    for &(is_node, length) in &meta.blocks {
        if !is_node {
            continue;
        }
        let t = (c.u32()? & 0xFF) as usize;
        let start = c.pos;
        c.take(length)?;
        found.push((t, start..c.pos));
        c.u32()?;
        if layout.node_tail {
            skip_tail(&mut c)?;
        }
    }
    let largest = (0..found.len()).max_by_key(|&i| found[i].1.len());
    let mut nodes = Vec::with_capacity(found.len());
    for (i, (t, place)) in found.iter().enumerate() {
        let type_id = meta
            .types
            .get(*t)
            .cloned()
            .unwrap_or_else(|| format!("?{t}"));
        let data = if Some(i) == largest {
            Vec::new()
        } else {
            inflated[place.clone()].to_vec()
        };
        nodes.push(RawNode {
            number: i as u32 + 1,
            type_id,
            data,
        });
    }
    if let Some(i) = largest {
        let place = found[i].1.clone();
        inflated.truncate(place.end);
        inflated.drain(..place.start);
        inflated.shrink_to_fit();
        nodes[i].data = inflated;
    }
    Ok(nodes)
}

/// The release that saved a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub major: u32,
    pub year: u32,
    pub schema: u32,
}

/// The inflated data stream of a segment ([`PartFile::inflated_within`]).
pub enum Unpacked {
    /// The part has no such segment.
    None,
    /// It unpacks to more than the limit given.
    TooLarge,
    Data(Vec<u8>),
}

/// An opened part: release, layout and segments by name.
pub struct PartFile {
    pub release: Release,
    pub layout: Layout,
    streams: BTreeMap<String, Vec<u8>>,
    meta: BTreeMap<String, Meta>,
    /// The property-set streams of the root storage (names starting with 0x05), which hold
    /// the iProperties (docs/inventor/FORMAT.md section 7).
    property_streams: Vec<Vec<u8>>,
}

impl PartFile {
    /// Opens the part held in `data`. `year` overrides the release the layout is chosen for.
    pub fn open(data: &[u8], year: Option<u32>) -> Result<PartFile, Error> {
        PartFile::open_with(data, year, None)
    }

    /// As [`PartFile::open`], taking the data of the named segments only: every other
    /// segment is then as if the file had none of that name. For a file of which little is
    /// needed (a part of an assembly: its stored solid; an assembly: its occurrences), so
    /// that the rest of it is not held a second time.
    pub fn open_segments(
        data: &[u8],
        year: Option<u32>,
        segments: &[&str],
    ) -> Result<PartFile, Error> {
        PartFile::open_with(data, year, Some(segments))
    }

    fn open_with(
        data: &[u8],
        year: Option<u32>,
        segments: Option<&[&str]>,
    ) -> Result<PartFile, Error> {
        // the streams of the storage `RSeStorage`: the database header, and per segment a
        // small stream `M…` (its name and tables) and its data `B…`
        let mut storage = false;
        let in_storage = |path: &str| -> Option<(bool, bool)> {
            let rest = path.strip_prefix("RSeStorage/")?;
            let db = rest == "RSeDb" || rest.ends_with("/RSeDb");
            let top = !rest.contains('/');
            Some((
                db || top && rest.starts_with('M'),
                top && rest.starts_with('B'),
            ))
        };
        let mut all = cfb::streams_where(data, &mut |path| {
            if path.starts_with('\u{5}') {
                return true;
            }
            match in_storage(path) {
                Some((small, data)) => {
                    storage = true;
                    small || data && segments.is_none()
                }
                None => false,
            }
        })?;
        if let Some(wanted) = segments {
            // which data streams the wanted segments have, then those alone
            let idents: Vec<String> = all
                .iter()
                .filter_map(|s| {
                    let ident = s.path.strip_prefix("RSeStorage/M")?;
                    let (name, _, _) = read_meta(&s.data).ok()?;
                    wanted
                        .contains(&name.as_str())
                        .then(|| format!("RSeStorage/B{ident}"))
                })
                .collect();
            if !idents.is_empty() {
                all.extend(cfb::streams_where(data, &mut |path| {
                    idents.iter().any(|i| i == path)
                })?);
            }
        }
        let mut db = None;
        let mut streams = BTreeMap::new();
        let mut property_streams = Vec::new();
        for s in all {
            if s.path.starts_with('\u{5}') {
                property_streams.push(s.data);
                continue;
            }
            let Some(rest) = s.path.strip_prefix("RSeStorage/") else {
                continue;
            };
            if rest == "RSeDb" || rest.ends_with("/RSeDb") {
                db = Some(s.data);
            } else if !rest.contains('/') && (rest.starts_with('M') || rest.starts_with('B')) {
                streams.insert(rest.to_string(), s.data);
            }
        }
        if !storage {
            return err("not an Inventor compound file: no RSeStorage".into());
        }
        let db = db
            .filter(|d| d.len() >= 23)
            .ok_or_else(|| Error::Format("no database header (RSeDb)".into()))?;
        let major = db[22] as u32;
        let release = Release {
            major,
            year: major + 1996,
            schema: u32::from_le_bytes([db[16], db[17], db[18], db[19]]),
        };
        let layout = Layout::for_year(year.unwrap_or(release.year));
        let mut meta = BTreeMap::new();
        for (key, raw) in &streams {
            let Some(ident) = key.strip_prefix('M') else {
                continue;
            };
            if !streams.contains_key(&format!("B{ident}")) {
                continue;
            }
            if let Ok((name, blocks, types)) = read_meta(raw) {
                meta.insert(
                    name,
                    Meta {
                        ident: ident.to_string(),
                        blocks,
                        types,
                    },
                );
            }
        }
        Ok(PartFile {
            release,
            layout,
            streams,
            meta,
            property_streams,
        })
    }

    /// The property-set streams of the root storage, handed over once: the file keeps none.
    pub fn take_property_streams(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.property_streams)
    }

    pub fn segment_names(&self) -> Vec<&str> {
        self.meta.keys().map(String::as_str).collect()
    }

    /// The nodes of the named segment, or `None` when the part has no such segment.
    pub fn segment(&self, name: &str) -> Result<Option<Vec<RawNode>>, Error> {
        let Some(meta) = self.meta.get(name) else {
            return Ok(None);
        };
        read_nodes(
            &self.streams[&format!("B{}", meta.ident)],
            meta,
            &self.layout,
        )
        .map(Some)
    }

    /// The nodes of the named segment from its inflated data stream ([`PartFile::inflated`]):
    /// what [`PartFile::segment`] gives, without unpacking the stream again.
    pub fn segment_of(&self, name: &str, inflated: Vec<u8>) -> Result<Option<Vec<RawNode>>, Error> {
        let Some(meta) = self.meta.get(name) else {
            return Ok(None);
        };
        split_nodes(inflated, meta, &self.layout).map(Some)
    }

    /// As [`PartFile::inflated`], unless the stream unpacks to more than `limit` bytes.
    pub fn inflated_within(&self, name: &str, limit: usize) -> Result<Unpacked, Error> {
        let Some(meta) = self.meta.get(name) else {
            return Ok(Unpacked::None);
        };
        let raw = &self.streams[&format!("B{}", meta.ident)];
        let raw = raw
            .get(18..)
            .ok_or_else(|| Error::Format("segment data stream is too short".into()))?;
        if limit >= MAX_INFLATED {
            return inflate(raw).map(Unpacked::Data);
        }
        Ok(inflate_within(raw, limit)?.map_or(Unpacked::TooLarge, Unpacked::Data))
    }

    /// The inflated data stream of a segment (no node splitting).
    pub fn inflated(&self, name: &str) -> Result<Option<Vec<u8>>, Error> {
        let Some(meta) = self.meta.get(name) else {
            return Ok(None);
        };
        let raw = &self.streams[&format!("B{}", meta.ident)];
        inflate(
            raw.get(18..)
                .ok_or_else(|| Error::Format("segment data stream is too short".into()))?,
        )
        .map(Some)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn zlib(data: &[u8]) -> Vec<u8> {
        miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
    }

    #[test]
    fn a_zstandard_stream_too_large_is_not_decoded() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let packed = ruzstd::encoding::compress_to_vec(
            &data[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        assert_eq!(inflate_within(&packed, 100_000).unwrap(), Some(data));
        assert_eq!(inflate_within(&packed, 99_999).unwrap(), None);
    }

    fn text8(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    /// The M and B streams of a segment holding `nodes` (type index, bytes), without node tails.
    pub(crate) fn segment(
        name: &str,
        types: &[&str],
        nodes: &[(u8, Vec<u8>)],
        tail: bool,
    ) -> (Vec<u8>, Vec<u8>) {
        let mut m = Vec::new();
        text8(&mut m, "seg");
        m.extend_from_slice(&[0; 18]);
        m.extend_from_slice(&(name.encode_utf16().count() as u32).to_le_bytes());
        for u in name.encode_utf16() {
            m.extend_from_slice(&u.to_le_bytes());
        }
        m.extend_from_slice(&[0; 28]);
        text8(&mut m, "a");
        text8(&mut m, "b");
        m.push(0);
        let mut body = vec![0u8; 14];
        body.extend_from_slice(&(nodes.len() as u32 + 1).to_le_bytes());
        body.extend_from_slice(&7u32.to_le_bytes()); // a block that is not a node
        for (_, data) in nodes {
            body.extend_from_slice(&(0x8000_0000 | data.len() as u32).to_le_bytes());
        }
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&[0; 10]);
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&[0; 28]);
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&(types.len() as u32).to_le_bytes());
        for t in types {
            let v = u32::from_str_radix(t, 16).unwrap();
            body.extend_from_slice(&v.to_le_bytes());
            body.extend_from_slice(&[0; 24]);
        }
        m.extend_from_slice(&zlib(&body));

        let mut data = Vec::new();
        for (t, bytes) in nodes {
            data.extend_from_slice(&(*t as u32).to_le_bytes());
            data.extend_from_slice(bytes);
            data.extend_from_slice(&0u32.to_le_bytes());
            if tail {
                data.push(0);
            }
        }
        let mut b = vec![0u8; 18];
        b.extend_from_slice(&zlib(&data));
        (m, b)
    }

    /// A part file of the given major release with one segment.
    pub(crate) fn part(major: u8, name: &str, types: &[&str], nodes: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let tail = Layout::for_year(major as u32 + 1996).node_tail;
        let (m, b) = segment(name, types, nodes, tail);
        let mut db = vec![0u8; 32];
        db[16..20].copy_from_slice(&77u32.to_le_bytes());
        db[22] = major;
        cfb::tests::build(&[
            ("RSeStorage/RSeDb", &db),
            ("RSeStorage/M0001", &m),
            ("RSeStorage/B0001", &b),
        ])
    }

    #[test]
    fn release_and_nodes() {
        let file = part(
            28,
            "PmDCSegment",
            &["90874d26", "ce52df35"],
            &[(1, vec![1, 2, 3]), (0, vec![9; 40]), (5, vec![])],
        );
        let p = PartFile::open(&file, None).unwrap();
        assert_eq!(
            p.release,
            Release {
                major: 28,
                year: 2024,
                schema: 77
            }
        );
        assert_eq!(p.layout.status, "verified");
        assert_eq!(p.segment_names(), vec!["PmDCSegment"]);
        let nodes = p.segment("PmDCSegment").unwrap().unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(
            (
                nodes[0].number,
                nodes[0].type_id.as_str(),
                nodes[0].data.as_slice()
            ),
            (1, "ce52df35", &[1u8, 2, 3][..])
        );
        assert_eq!(
            (
                nodes[1].number,
                nodes[1].type_id.as_str(),
                nodes[1].data.len()
            ),
            (2, "90874d26", 40)
        );
        assert_eq!(nodes[2].type_id, "?5");
        assert!(p.segment("Other").unwrap().is_none());
    }

    #[test]
    fn only_the_wanted_segments_are_taken_out_of_the_file() {
        let tail = Layout::for_year(2024).node_tail;
        let (m1, b1) = segment("AmDcSegment", &["90874d26"], &[(0, vec![1, 2, 3])], tail);
        let (m2, b2) = segment("AmBREPSegment", &["90874d26"], &[(0, vec![7; 5000])], tail);
        let mut db = vec![0u8; 32];
        db[22] = 28;
        let file = cfb::tests::build(&[
            ("RSeStorage/RSeDb", &db),
            ("RSeStorage/M0001", &m1),
            ("RSeStorage/B0001", &b1),
            ("RSeStorage/M0002", &m2),
            ("RSeStorage/B0002", &b2),
            ("\u{5}SummaryInformation", &[9; 40]),
        ]);
        let all = PartFile::open(&file, None).unwrap();
        assert_eq!(all.segment_names(), vec!["AmBREPSegment", "AmDcSegment"]);
        // the wanted one is read as before; the other is as if the file had none of that name
        let mut lean =
            PartFile::open_segments(&file, None, &["AmDcSegment", "AmRxSegment"]).unwrap();
        assert_eq!(lean.release, all.release);
        assert_eq!(lean.segment_names(), vec!["AmDcSegment"]);
        assert_eq!(
            lean.segment("AmDcSegment").unwrap().unwrap()[0].data,
            vec![1, 2, 3]
        );
        assert!(lean.segment("AmBREPSegment").unwrap().is_none());
        assert!(matches!(
            lean.inflated_within("AmBREPSegment", 1 << 20),
            Ok(Unpacked::None)
        ));
        assert!(!lean.streams.contains_key("B0002"));
        // the properties are taken either way
        assert_eq!(lean.take_property_streams(), vec![vec![9u8; 40]]);
        // no segment wanted, or none of that name in the file: the file opens without any
        assert!(PartFile::open_segments(&file, None, &[])
            .unwrap()
            .segment_names()
            .is_empty());
        assert!(PartFile::open_segments(&file, None, &["PmBRepSegment"])
            .unwrap()
            .segment_names()
            .is_empty());
    }

    #[test]
    fn old_release_has_no_node_tail_and_year_can_be_forced() {
        let file = part(18, "S", &["90874d26"], &[(0, vec![4; 8]), (0, vec![5; 8])]);
        let p = PartFile::open(&file, None).unwrap();
        assert_eq!(p.release.year, 2014);
        assert_eq!(p.segment("S").unwrap().unwrap().len(), 2);
        let forced = PartFile::open(&file, Some(2024)).unwrap();
        assert_eq!(
            (
                forced.release.year,
                forced.layout.file_year,
                forced.layout.content_pad
            ),
            (2014, 2024, 4)
        );
    }

    #[test]
    fn zstandard_and_zlib_streams_inflate() {
        assert_eq!(inflate(&zlib(b"abcabcabc")).unwrap(), b"abcabcabc");
        // a Zstandard frame holding "hi" as one raw block
        let frame = [
            0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x02, 0x11, 0x00, 0x00, b'h', b'i',
        ];
        assert_eq!(inflate(&frame).unwrap(), b"hi");
        assert!(inflate(b"nonsense").is_err());
    }

    #[test]
    fn not_a_part() {
        let file = cfb::tests::build(&[("Other/x", b"1")]);
        assert!(
            matches!(PartFile::open(&file, None), Err(Error::Format(m)) if m.contains("RSeStorage"))
        );
    }
}
