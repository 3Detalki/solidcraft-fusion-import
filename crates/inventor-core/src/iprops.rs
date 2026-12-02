//! The file properties (iProperties): the property-set streams of the compound file
//! (docs/inventor/FORMAT.md section 7) and what the design gets of them, SolidCraft's design
//! properties and everything under `com.autodesk.inventor` (docs/inventor/MAPPING.md "File
//! properties").

use serde_json::{json, Map, Value};

use crate::model::Loss;

/// The reverse-DNS key the iProperties are kept under in the design's metadata.
pub const KEY: &str = "com.autodesk.inventor";
/// What SolidCraft takes under one tool's key (compact JSON), and as one of its own design
/// properties (docs/WORKING-NOTES.md).
pub const MAX_TOOL_BYTES: usize = 65536;
pub const MAX_TEXT_BYTES: usize = 4096;

/// The ids every set uses for itself, not properties: the dictionary, the codepage, the set's
/// name and the locale.
const OWN_IDS: [u32; 4] = [0, 1, 255, 0x8000_0000];

/// One of the four sets that hold the iProperties: its FMTID, the name Inventor stores in it
/// (the key it is kept under) and the ids whose meaning is established (FORMAT.md section 7).
struct Known {
    fmtid: &'static str,
    name: &'static str,
    ids: &'static [(u32, &'static str)],
}

const SUMMARY: &str = "3d38de39-0588-4c14-bb37-18f4d5dd31c7";
const DOCUMENT_SUMMARY: &str = "8cf58000-da66-4ae6-8ff0-7b58406fb049";
const DESIGN_TRACKING: &str = "32853f0f-3444-11d1-9e93-0060b03c1ca6";
const CUSTOM: &str = "9929adb8-6407-413e-b3dc-cb9ad2f564b7";

const SETS: [Known; 4] = [
    Known {
        fmtid: SUMMARY,
        name: "Inventor Summary Information",
        ids: &[
            (2, "Title"),
            (3, "Subject"),
            (4, "Author"),
            (5, "Keywords"),
            (6, "Comments"),
            (9, "Revision Number"),
        ],
    },
    Known {
        fmtid: DOCUMENT_SUMMARY,
        name: "Inventor Document Summary Information",
        ids: &[(2, "Category"), (14, "Manager"), (15, "Company")],
    },
    Known {
        fmtid: DESIGN_TRACKING,
        name: "Design Tracking Properties",
        ids: &[
            (4, "Creation Date"),
            (5, "Part Number"),
            (7, "Project"),
            (20, "Material"),
            (23, "Web Link"),
            (29, "Description"),
            (30, "Vendor"),
            (32, "File Subtype"),
            (36, "Estimated Cost"),
            (41, "Designer"),
            (61, "Density"),
            (67, "Saved With"),
            (72, "Appearance"),
        ],
    },
    Known {
        fmtid: CUSTOM,
        name: "Inventor User Defined Properties",
        ids: &[],
    },
];

/// An iProperty the user can choose for a target (MAPPING.md "The user's mapping"): its
/// title (the name Inventor shows, the value in the mapping file), the set and the id.
#[derive(Debug, PartialEq)]
pub struct Pick {
    pub title: &'static str,
    fmtid: &'static str,
    id: u32,
}

/// The names of the sets the iProperties are kept under (the `set` of a mapping file's
/// `{"set", "name"}`).
pub fn set_names() -> impl Iterator<Item = &'static str> {
    SETS.iter().map(|k| k.name)
}

/// The value in the mapping file of "no iProperty" (besides `null`).
pub const NO_PICK: &str = "None";

/// The standard iProperties that hold text and that a target may take, by title.
pub const PICKS: [Pick; 16] = [
    Pick {
        title: "Author",
        fmtid: SUMMARY,
        id: 4,
    },
    Pick {
        title: "Category",
        fmtid: DOCUMENT_SUMMARY,
        id: 2,
    },
    Pick {
        title: "Comments",
        fmtid: SUMMARY,
        id: 6,
    },
    Pick {
        title: "Company",
        fmtid: DOCUMENT_SUMMARY,
        id: 15,
    },
    Pick {
        title: "Description",
        fmtid: DESIGN_TRACKING,
        id: 29,
    },
    Pick {
        title: "Designer",
        fmtid: DESIGN_TRACKING,
        id: 41,
    },
    Pick {
        title: "Keywords",
        fmtid: SUMMARY,
        id: 5,
    },
    Pick {
        title: "Manager",
        fmtid: DOCUMENT_SUMMARY,
        id: 14,
    },
    Pick {
        title: "Material",
        fmtid: DESIGN_TRACKING,
        id: 20,
    },
    Pick {
        title: "Part Number",
        fmtid: DESIGN_TRACKING,
        id: 5,
    },
    Pick {
        title: "Project",
        fmtid: DESIGN_TRACKING,
        id: 7,
    },
    Pick {
        title: "Revision Number",
        fmtid: SUMMARY,
        id: 9,
    },
    Pick {
        title: "Subject",
        fmtid: SUMMARY,
        id: 3,
    },
    Pick {
        title: "Title",
        fmtid: SUMMARY,
        id: 2,
    },
    Pick {
        title: "Vendor",
        fmtid: DESIGN_TRACKING,
        id: 30,
    },
    Pick {
        title: "Web Link",
        fmtid: DESIGN_TRACKING,
        id: 23,
    },
];

/// A field of SolidCraft an iProperty fills: its key in the mapping file, its title (the
/// editor's label), the design property and the component's field it fills, the default
/// (a [`Pick`]'s title, or [`NO_PICK`]).
#[derive(Debug, PartialEq)]
pub struct Target {
    pub key: &'static str,
    pub title: &'static str,
    pub design: Option<&'static str>,
    pub field: Option<&'static str>,
    pub default: &'static str,
}

/// The targets in the editor's order; the defaults are the mapping of MAPPING.md "File
/// properties".
pub const TARGETS: [Target; 8] = [
    Target {
        key: "part_number",
        title: "Part number",
        design: Some("part_number"),
        field: Some("part_number"),
        default: "Part Number",
    },
    Target {
        key: "description",
        title: "Description",
        design: Some("description"),
        field: Some("description"),
        default: "Description",
    },
    Target {
        key: "revision",
        title: "Revision",
        design: Some("revision"),
        field: Some("revision"),
        default: "Revision Number",
    },
    Target {
        key: "project",
        title: "Project",
        design: Some("project"),
        field: None,
        default: "Project",
    },
    Target {
        key: "author",
        title: "Author",
        design: Some("author"),
        field: None,
        default: "Author",
    },
    Target {
        key: "organization",
        title: "Organization",
        design: Some("organization"),
        field: None,
        default: "Company",
    },
    Target {
        key: "license",
        title: "License",
        design: Some("license"),
        field: None,
        default: NO_PICK,
    },
    Target {
        key: "material",
        title: "Material",
        design: None,
        field: Some("material"),
        default: "Material",
    },
];

/// The mapping file: its name in the folder of the part, the `format` it holds, the most
/// bytes read of it (MAPPING.md "The user's mapping").
pub const MAPPING_FILE: &str = "inventor-import.json";
pub const MAPPING_FORMAT: &str = "inventor-import-mapping/1";
pub const MAX_MAPPING_BYTES: u64 = 65536;

/// What a target takes.
#[derive(Debug, Clone, PartialEq)]
pub enum Take {
    /// Nothing: the target stays empty.
    Nothing,
    /// A standard iProperty.
    Standard(&'static Pick),
    /// The iProperty of the key `name` in the set named `set`, both as kept under
    /// [`KEY`] (MAPPING.md "The user's mapping").
    InSet { set: String, name: String },
}

impl Take {
    /// The standard choice of the title `title` (ASCII case ignored), or nothing.
    fn of(title: &str) -> Option<Take> {
        if title.eq_ignore_ascii_case(NO_PICK) {
            return Some(Take::Nothing);
        }
        PICKS
            .iter()
            .find(|p| p.title.eq_ignore_ascii_case(title))
            .map(Take::Standard)
    }

    /// The value in the mapping file.
    pub fn to_json(&self) -> Value {
        match self {
            Take::Nothing => Value::Null,
            Take::Standard(p) => json!(p.title),
            Take::InSet { set, name } => json!({ "set": set, "name": name }),
        }
    }
}

/// What each of [`TARGETS`] takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapping(pub [Take; 8]);

impl Default for Mapping {
    fn default() -> Mapping {
        Mapping(TARGETS.map(|t| Take::of(t.default).expect("a default is a choice")))
    }
}

impl Mapping {
    /// The mapping in the bytes of a mapping file, or the first problem with it.
    pub fn read(bytes: &[u8]) -> Result<Mapping, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string())?;
        let file: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let file = file.as_object().ok_or("not a JSON object")?;
        if let Some(key) = file.keys().find(|k| *k != "format" && *k != "iproperties") {
            return Err(format!(
                "unknown key \"{key}\" (known: format, iproperties)"
            ));
        }
        match file.get("format") {
            Some(Value::String(f)) if f == MAPPING_FORMAT => {}
            Some(other) => return Err(format!("format is {other}, not \"{MAPPING_FORMAT}\"")),
            None => return Err(format!("no format (\"format\": \"{MAPPING_FORMAT}\")")),
        }
        let mut out = Mapping::default();
        let Some(given) = file.get("iproperties") else {
            return Ok(out);
        };
        let given = given
            .as_object()
            .ok_or("iproperties is not a JSON object")?;
        for (key, value) in given {
            let Some(i) = TARGETS.iter().position(|t| t.key == key) else {
                let keys: Vec<&str> = TARGETS.iter().map(|t| t.key).collect();
                return Err(format!(
                    "iproperties: unknown target \"{key}\" (known: {})",
                    keys.join(", ")
                ));
            };
            let bad = || {
                let names: Vec<&str> = PICKS.iter().map(|p| p.title).collect();
                format!("iproperties.{key}: {value} is not null, \"{NO_PICK}\", an iProperty name ({}) or {{\"set\": SET, \"name\": NAME}}", names.join(", "))
            };
            out.0[i] = match value {
                Value::Null => Take::Nothing,
                Value::String(title) => Take::of(title).ok_or_else(bad)?,
                Value::Object(o) => match (o.len(), o.get("set"), o.get("name")) {
                    (2, Some(Value::String(set)), Some(Value::String(name)))
                        if !set.is_empty() && !name.is_empty() =>
                    {
                        Take::InSet {
                            set: set.clone(),
                            name: name.clone(),
                        }
                    }
                    _ => return Err(bad()),
                },
                _ => return Err(bad()),
            };
        }
        Ok(out)
    }

    /// The mapping file that gives this mapping (every target written out).
    pub fn to_json(&self) -> Value {
        let mut targets = Map::new();
        for (t, take) in TARGETS.iter().zip(&self.0) {
            targets.insert(t.key.to_string(), take.to_json());
        }
        json!({ "format": MAPPING_FORMAT, "iproperties": targets })
    }
}

/// Where the mapping came from: no file (the default), a file that was used, a file that was
/// set aside and why (MAPPING.md "The user's mapping").
#[derive(Debug, Clone, PartialEq, Default)]
pub enum MappingFile {
    #[default]
    None,
    Used(String),
    Invalid(String, String),
}

/// What the user chose for the file properties: the plugin's option `file_properties` and the
/// mapping file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    pub mode: Mode,
    pub mapping: Mapping,
    pub file: MappingFile,
}

impl Options {
    /// The choice in the options object `options` (a missing or null `file_properties` is the
    /// default), or the option that is refused and why.
    pub fn of(options: &Value) -> Result<Options, (String, String)> {
        let mut out = Options::default();
        if let Some(v) = options.get("file_properties").filter(|v| !v.is_null()) {
            let choices: Vec<&str> = Mode::CHOICES.iter().map(|c| c.0).collect();
            out.mode = v.as_str().and_then(Mode::of).ok_or_else(|| {
                (
                    "options.file_properties".to_string(),
                    format!("must be one of {}", choices.join(", ")),
                )
            })?;
        }
        Ok(out)
    }

    /// Whether the mapping file is looked for: only when the mapping is used.
    pub fn reads_mapping(&self) -> bool {
        self.mode == Mode::Mapped
    }

    /// The mapping file `name` as read (its bytes, or why it cannot be read): its mapping, or
    /// the default one when it is set aside.
    pub fn with_file(mut self, name: &str, read: Result<Vec<u8>, String>) -> Options {
        match read.and_then(|bytes| Mapping::read(&bytes)) {
            Ok(mapping) => {
                self.mapping = mapping;
                self.file = MappingFile::Used(name.to_string());
            }
            Err(why) => {
                self.mapping = Mapping::default();
                self.file = MappingFile::Invalid(name.to_string(), why);
            }
        }
        self
    }
}

/// What SolidCraft takes as a free property of a component (docs/WORKING-NOTES.md): the
/// name's bytes and how many.
pub const MAX_NAME_BYTES: usize = 128;
pub const MAX_FREE_PROPERTIES: usize = 256;

/// A value as the set stores it.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Text; `exact` is false when its UTF-16 was not valid and was read with replacements.
    Text {
        text: String,
        exact: bool,
    },
    Integer(i64),
    Number(f64),
    Boolean(bool),
    /// FILETIME: 100 ns since 1601-01-01 UTC.
    Date(u64),
    /// Currency: the value times 10000.
    Currency(i64),
    Guid([u8; 16]),
    /// Clipboard data (a picture: the thumbnail and one more): never carried over.
    Picture,
    /// A type this reader does not take.
    Unsupported(u16),
}

/// One section of a property-set stream.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Set {
    /// In the canonical text form, lower case.
    pub fmtid: String,
    /// The dictionary: names by id.
    pub names: Vec<(u32, String)>,
    /// In the order of the stream's table.
    pub items: Vec<(u32, Item)>,
}

/// The iProperty sets of a part, and what of them could not be read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Properties {
    pub sets: Vec<Set>,
    /// One line per property-set stream that holds iProperties (or may: its FMTID could not
    /// be read) and cannot be read.
    pub unreadable: Vec<String>,
}

fn u16_at(d: &[u8], at: usize) -> Result<u16, String> {
    d.get(at..at.saturating_add(2))
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("ends before byte {at}"))
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, String> {
    d.get(at..at.saturating_add(4))
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("ends before byte {at}"))
}

fn u64_at(d: &[u8], at: usize) -> Result<u64, String> {
    Ok(u32_at(d, at)? as u64 | (u32_at(d, at.saturating_add(4))? as u64) << 32)
}

fn guid_at(d: &[u8], at: usize) -> Result<[u8; 16], String> {
    d.get(at..at.saturating_add(16))
        .map(|b| b.try_into().unwrap())
        .ok_or_else(|| format!("ends before byte {at}"))
}

/// The canonical text form of a GUID in Microsoft layout, lower case without braces.
fn guid_text(g: &[u8; 16]) -> String {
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

/// Text of `units` UTF-16 units, up to the first 0.
fn utf16(d: &[u8], at: usize, units: usize) -> Result<(String, bool), String> {
    let end = units.checked_mul(2).and_then(|n| n.checked_add(at));
    let bytes = end
        .and_then(|end| d.get(at..end))
        .ok_or_else(|| format!("text at byte {at} runs past the end"))?;
    let mut code: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    if let Some(end) = code.iter().position(|&c| c == 0) {
        code.truncate(end);
    }
    Ok(match String::from_utf16(&code) {
        Ok(text) => (text, true),
        Err(_) => (String::from_utf16_lossy(&code), false),
    })
}

/// 8-bit text in `codepage`, up to the first 0: UTF-8 and Latin-1 (1252 read as Latin-1);
/// anything else is read as Latin-1 and is not exact.
fn text8(bytes: &[u8], codepage: u16) -> (String, bool) {
    let bytes = &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())];
    match codepage {
        65001 => match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_string(), true),
            Err(_) => (String::from_utf8_lossy(bytes).into_owned(), false),
        },
        1252 => (
            bytes.iter().map(|&b| b as char).collect(),
            !bytes.iter().any(|&b| (0x80..0xA0).contains(&b)),
        ),
        _ => (bytes.iter().map(|&b| b as char).collect(), bytes.is_ascii()),
    }
}

/// The value at `at` (its type field first).
fn item(d: &[u8], at: usize, codepage: u16) -> Result<Item, String> {
    let kind = u16_at(d, at)?;
    let at = at.saturating_add(4);
    Ok(match kind {
        2 => Item::Integer(u16_at(d, at)? as i16 as i64),
        3 => Item::Integer(u32_at(d, at)? as i32 as i64),
        18 => Item::Integer(u16_at(d, at)? as i64),
        19 => Item::Integer(u32_at(d, at)? as i64),
        4 => Item::Number(f32::from_bits(u32_at(d, at)?) as f64),
        5 => Item::Number(f64::from_bits(u64_at(d, at)?)),
        6 => Item::Currency(u64_at(d, at)? as i64),
        11 => Item::Boolean(u16_at(d, at)? != 0),
        64 => Item::Date(u64_at(d, at)?),
        71 => Item::Picture,
        72 => Item::Guid(guid_at(d, at)?),
        31 => {
            let units = u32_at(d, at)? as usize;
            let (text, exact) = utf16(d, at + 4, units)?;
            Item::Text { text, exact }
        }
        30 | 8 => {
            let n = u32_at(d, at)? as usize;
            if codepage == 1200 {
                let (text, exact) = utf16(d, at + 4, n / 2)?;
                Item::Text { text, exact }
            } else {
                let bytes = (at + 4).checked_add(n).and_then(|end| d.get(at + 4..end));
                let bytes = bytes.ok_or_else(|| format!("text at byte {at} runs past the end"))?;
                let (text, exact) = text8(bytes, codepage);
                Item::Text { text, exact }
            }
        }
        other => Item::Unsupported(other),
    })
}

/// The dictionary at `at`.
fn dictionary(d: &[u8], mut at: usize, codepage: u16) -> Result<Vec<(u32, String)>, String> {
    let count = u32_at(d, at)? as usize;
    at += 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let id = u32_at(d, at)?;
        let n = u32_at(d, at + 4)? as usize;
        at += 8;
        if codepage == 1200 {
            out.push((id, utf16(d, at, n)?.0));
            at += 2 * n; // utf16 checked that the name lies in `d`
            at += (4 - at % 4) % 4;
        } else {
            let bytes = at.checked_add(n).and_then(|end| d.get(at..end));
            let bytes = bytes.ok_or_else(|| "a dictionary name runs past the end".to_string())?;
            out.push((id, text8(bytes, codepage).0));
            at += n;
        }
        if out.len() > d.len() {
            return Err("the dictionary is longer than the stream".into());
        }
    }
    Ok(out)
}

/// The FMTID of each section of a property-set stream, as far as the header can be read.
fn fmtids(stream: &[u8]) -> Vec<String> {
    let count = u32_at(stream, 24).unwrap_or(0).min(16) as usize;
    (0..count)
        .map_while(|i| guid_at(stream, 28 + 20 * i).ok())
        .map(|g| guid_text(&g))
        .collect()
}

/// The sections of one property-set stream (FORMAT.md section 7).
pub fn read_stream(stream: &[u8]) -> Result<Vec<Set>, String> {
    if u16_at(stream, 0)? != 0xFFFE {
        return Err("no property-set byte order mark".into());
    }
    let count = u32_at(stream, 24)? as usize;
    if count > 16 {
        return Err(format!("{count} sections"));
    }
    let mut sets = Vec::new();
    for i in 0..count {
        let fmtid = guid_text(&guid_at(stream, 28 + 20 * i)?);
        let start = u32_at(stream, 44 + 20 * i)? as usize;
        let size = u32_at(stream, start)? as usize;
        // the size can count padding the stream does not hold (FORMAT.md section 7); every
        // value is checked against the end on its own
        let end = start.saturating_add(size).min(stream.len());
        let section = &stream[start..end];
        let n = u32_at(section, 4)? as usize;
        if n > section.len() / 8 {
            return Err(format!("section {fmtid} lists {n} properties"));
        }
        let table: Vec<(u32, usize)> = (0..n)
            .map(|k| {
                Ok((
                    u32_at(section, 8 + 8 * k)?,
                    u32_at(section, 12 + 8 * k)? as usize,
                ))
            })
            .collect::<Result<_, String>>()?;
        let codepage = match table.iter().find(|(id, _)| *id == 1) {
            Some(&(_, at)) => match item(section, at, 0)? {
                Item::Integer(c) => c as u16,
                _ => 1252,
            },
            None => 1252,
        };
        let mut set = Set {
            fmtid,
            ..Set::default()
        };
        for (id, at) in table {
            if id == 0 {
                set.names = dictionary(section, at, codepage)?;
            } else {
                set.items.push((id, item(section, at, codepage)?));
            }
        }
        sets.push(set);
    }
    Ok(sets)
}

impl Properties {
    /// The iProperty sets of the property-set streams `streams` (the root streams whose
    /// names start with 0x05); every other set is left alone.
    pub fn of(streams: &[Vec<u8>]) -> Properties {
        let mut out = Properties::default();
        let ours = |f: &str| SETS.iter().any(|k| k.fmtid == f);
        for stream in streams {
            match read_stream(stream) {
                Ok(sets) => out.sets.extend(sets.into_iter().filter(|s| ours(&s.fmtid))),
                Err(why) => {
                    let ids = fmtids(stream);
                    if let Some(known) = SETS.iter().find(|k| ids.iter().any(|f| f == k.fmtid)) {
                        out.unreadable.push(format!("{}: {why}", known.name));
                    } else if ids.is_empty() {
                        out.unreadable.push(format!("a property set: {why}"));
                    }
                }
            }
        }
        out
    }

    /// How many properties the sets hold (their own ids and pictures not counted).
    pub fn count(&self) -> usize {
        self.sets
            .iter()
            .flat_map(|s| &s.items)
            .filter(|(id, v)| !OWN_IDS.contains(id) && *v != Item::Picture)
            .count()
    }
}

/// What the user chose for the file properties (the plugin's option `file_properties`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// SolidCraft's design properties of the same meaning filled in, and every iProperty
    /// kept under `com.autodesk.inventor`.
    #[default]
    Mapped,
    /// Every iProperty under `com.autodesk.inventor`, none of SolidCraft's filled in.
    InventorOnly,
    /// No file properties.
    None,
}

impl Mode {
    /// The option's values: (value, title as the user sees it).
    pub const CHOICES: [(&'static str, &'static str, Mode); 3] = [
        ("default", "Map to design properties", Mode::Mapped),
        ("inventor", "Inventor names only", Mode::InventorOnly),
        ("none", "Don't import", Mode::None),
    ];

    /// The mode of the option value `value`.
    pub fn of(value: &str) -> Option<Mode> {
        Mode::CHOICES.iter().find(|c| c.0 == value).map(|c| c.2)
    }
}

/// `t` (FILETIME) as an ISO 8601 UTC time to the second.
pub fn date_text(t: u64) -> String {
    let secs = t / 10_000_000;
    // days from 1601-01-01 to 1970-01-01
    let days = (secs / 86400) as i64 - 134_774;
    let rest = secs % 86400;
    // civil date from days since 1970-01-01 (proleptic Gregorian)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The key of property `id` of set `known`: its name where the meaning is established (for
/// the custom set, the name in the dictionary), else `id N`.
fn key_of(known: &Known, set: &Set, id: u32) -> String {
    if known.fmtid == CUSTOM {
        if let Some((_, name)) = set.names.iter().find(|(i, _)| *i == id) {
            return name.clone();
        }
    } else if let Some((_, name)) = known.ids.iter().find(|(i, _)| *i == id) {
        return name.to_string();
    }
    format!("id {id}")
}

fn loss(severity: &'static str, subject: String, message: String, code: &'static str) -> Loss {
    Loss {
        severity,
        subject,
        message,
        code,
    }
}

/// Why SolidCraft would refuse `text` as one of its text fields (at most 4096 bytes, no
/// control character but tab, line feed and carriage return), or None.
fn refused_text(text: &str) -> Option<&'static str> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        Some("it holds a control character")
    } else if text.len() > MAX_TEXT_BYTES {
        Some("it is longer than the 4096 bytes SolidCraft takes")
    } else {
        None
    }
}

/// Why SolidCraft would refuse `name` as the name of a free property of a component, or None.
fn refused_name(name: &str) -> Option<&'static str> {
    if name.chars().any(char::is_control) {
        Some("its name holds a control character")
    } else if name.len() > MAX_NAME_BYTES {
        Some("its name is longer than the 128 bytes SolidCraft takes")
    } else if name.trim().is_empty() {
        Some("its name is white space only")
    } else {
        None
    }
}

/// A value as the text of a free property: text as it is, numbers as JSON writes them,
/// booleans as `true` and `false`.
fn as_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The design's metadata and the component's properties for the part's file properties in
/// `options`, and what could not be carried over (MAPPING.md "File properties"). Each is empty
/// when there is nothing to write.
pub fn metadata(
    props: &Properties,
    options: &Options,
) -> (Map<String, Value>, Map<String, Value>, Vec<Loss>) {
    let (mode, mapping) = (options.mode, &options.mapping);
    let mut out = Map::new();
    let mut component = Map::new();
    let mut losses = Vec::new();
    for why in &props.unreadable {
        losses.push(loss(
            "dropped",
            "File properties".into(),
            format!("cannot be read: {why}"),
            "properties-unreadable",
        ));
    }
    if mode == Mode::None {
        let n = props.count();
        if n > 0 {
            losses.push(loss(
                "info",
                "File properties".into(),
                format!("{n} iProperties of the file are not imported (option \"Don't import\")"),
                "properties-not-imported",
            ));
        }
        return (out, component, losses);
    }
    // the sets in a fixed order; a second section of the same FMTID adds to the first
    let mut inventor = Map::new();
    let mut texts: Vec<(&str, u32, &str)> = Vec::new();
    // every value carried: (set, id, key, value, whether the key is the iProperty's name)
    let mut carried: Vec<(&Known, u32, String, Value, bool)> = Vec::new();
    for known in &SETS {
        let mut values = Map::new();
        for set in props.sets.iter().filter(|s| s.fmtid == known.fmtid) {
            for (id, item) in &set.items {
                if OWN_IDS.contains(id) {
                    continue;
                }
                let mut key = key_of(known, set, *id);
                let named = if known.fmtid == CUSTOM {
                    set.names.iter().any(|(i, _)| i == id)
                } else {
                    known.ids.iter().any(|(i, _)| i == id)
                };
                if values.contains_key(&key) {
                    key = format!("{key} (id {id})");
                }
                let subject = format!("{}: {key}", known.name);
                let value = match item {
                    Item::Picture => continue,
                    Item::Text { text, exact } => {
                        if !exact {
                            losses.push(loss(
                                "degraded",
                                subject,
                                "its text is not valid UTF-16; read with replacement characters"
                                    .into(),
                                "property-text",
                            ));
                        }
                        if known.fmtid != CUSTOM {
                            texts.push((known.fmtid, *id, text));
                        }
                        json!(text)
                    }
                    Item::Integer(i) => json!(i),
                    Item::Boolean(b) => json!(b),
                    Item::Date(t) => json!(date_text(*t)),
                    Item::Currency(c) => json!(*c as f64 / 10000.0),
                    Item::Guid(g) => json!(format!("{{{}}}", guid_text(g).to_uppercase())),
                    Item::Number(x) if x.is_finite() => json!(x),
                    Item::Number(x) => {
                        losses.push(loss(
                            "dropped",
                            subject,
                            format!("the number {x} cannot be written"),
                            "property-type",
                        ));
                        continue;
                    }
                    Item::Unsupported(kind) => {
                        losses.push(loss(
                            "dropped",
                            subject,
                            format!("a value of type {kind}, which is not read"),
                            "property-type",
                        ));
                        continue;
                    }
                };
                carried.push((known, *id, key.clone(), value.clone(), named));
                values.insert(key, value);
            }
        }
        if !values.is_empty() {
            inventor.insert(known.name.to_string(), Value::Object(values));
        }
    }
    if inventor.is_empty() {
        return (out, component, losses);
    }
    // SolidCraft takes so much under one key: the largest values go first
    let mut tool = json!({ "iproperties": inventor });
    while serde_json::to_vec(&tool).map_or(0, |b| b.len()) > MAX_TOOL_BYTES {
        let sets = tool["iproperties"].as_object_mut().unwrap();
        let largest = sets
            .iter()
            .flat_map(|(s, v)| {
                v.as_object()
                    .unwrap()
                    .iter()
                    .map(move |(k, v)| (s.clone(), k.clone(), v.to_string().len()))
            })
            .max_by_key(|e| e.2);
        let Some((set, key, size)) = largest else {
            break;
        };
        let values = sets[&set].as_object_mut().unwrap();
        values.remove(&key);
        if values.is_empty() {
            sets.remove(&set);
        }
        losses.push(loss(
            "dropped",
            format!("{set}: {key}"),
            format!("{size} bytes; the file properties together are larger than the {MAX_TOOL_BYTES} bytes a design keeps for them"),
            "property-too-large",
        ));
    }
    if mode == Mode::Mapped {
        // where the mapping came from (MAPPING.md "The user's mapping")
        match &options.file {
            MappingFile::None => {}
            MappingFile::Used(name) => losses.push(loss(
                "info",
                name.clone(),
                format!("the iProperties were mapped as {name} says"),
                "mapping-file-used",
            )),
            MappingFile::Invalid(name, why) => losses.push(loss(
                "degraded",
                name.clone(),
                format!("not used, the iProperties were mapped as by default: {why}"),
                "mapping-file-invalid",
            )),
        }
        // the iProperty of a set and a key, both exactly as under the tool key: an established
        // name, a custom property's dictionary name (the first of a name: the second is
        // `NAME (id N)`), or `id N`
        let in_set =
            |set: &str, name: &str| carried.iter().find(|c| c.0.name == set && c.2 == name);
        // each target from the iProperty the user chose for it, in the targets' order
        for (target, take) in TARGETS.iter().zip(&mapping.0) {
            let (design, field) = (target.design, target.field);
            let targets = match (design, field) {
                (Some(d), Some(f)) => format!("the design property {d} and the component's {f}"),
                (Some(d), None) => format!("the design property {d}"),
                (None, Some(f)) => format!("the component's {f}"),
                (None, None) => unreachable!(),
            };
            // the iProperty's set and key, and its text
            let (known, key, text): (&Known, String, String) = match take {
                Take::Nothing => continue,
                Take::Standard(pick) => {
                    let Some(&(_, _, text)) =
                        texts.iter().find(|t| t.0 == pick.fmtid && t.1 == pick.id)
                    else {
                        continue;
                    };
                    let known = SETS.iter().find(|k| k.fmtid == pick.fmtid).unwrap();
                    (
                        known,
                        key_of(known, &Set::default(), pick.id),
                        text.to_string(),
                    )
                }
                Take::InSet { set, name } => match in_set(set, name) {
                    Some((known, _, key, value, _)) => (*known, key.clone(), as_text(value)),
                    None => {
                        let why = if carried.iter().any(|c| c.0.name == set) {
                            format!("the part has no iProperty \"{name}\" in {set}")
                        } else {
                            format!("the part has no set {set}")
                        };
                        losses.push(loss(
                            "info",
                            format!("{set}: {name}"),
                            format!("{targets} left empty: {why}"),
                            "property-not-found",
                        ));
                        continue;
                    }
                },
            };
            let text = text.as_str();
            // white space only: SolidCraft would remove a design property, and a part has no
            // value there
            if text.trim().is_empty() {
                continue;
            }
            if let Some(why) = refused_text(text) {
                losses.push(loss(
                    "degraded",
                    format!("{}: {key}", known.name),
                    format!("not made {targets}: {why}; kept under {KEY}"),
                    "property-not-mapped",
                ));
                continue;
            }
            if let Some(d) = design {
                out.insert(d.to_string(), json!(text));
            }
            if let Some(f) = field {
                component.insert(f.to_string(), json!(text));
            }
        }
        // every other iProperty with a name and a value, under that name: all but those the
        // user chose for a field of the component
        let fills_field = |fmtid: &str, id: u32| {
            TARGETS.iter().zip(&mapping.0).any(|(t, take)| {
                t.field.is_some()
                    && match take {
                        Take::Nothing => false,
                        Take::Standard(p) => p.fmtid == fmtid && p.id == id,
                        Take::InSet { set, name } => {
                            in_set(set, name).is_some_and(|c| c.0.fmtid == fmtid && c.1 == id)
                        }
                    }
            })
        };
        let mut free = Map::new();
        for (known, id, key, value, named) in &carried {
            if !named || fills_field(known.fmtid, *id) {
                continue;
            }
            let text = as_text(value);
            if text.trim().is_empty() {
                continue;
            }
            // a custom property of the name of one already given
            let name = if free.contains_key(key) {
                format!("{key} (custom)")
            } else {
                key.clone()
            };
            let refused = refused_name(&name)
                .or_else(|| refused_text(&text))
                .or_else(|| {
                    (free.len() >= MAX_FREE_PROPERTIES)
                        .then_some("a component takes at most 256 free properties")
                });
            if let Some(why) = refused {
                losses.push(loss(
                    "degraded",
                    format!("{}: {key}", known.name),
                    format!("not made a property of the component: {why}; kept under {KEY}"),
                    "property-not-mapped",
                ));
                continue;
            }
            free.insert(name, json!(text));
        }
        if !free.is_empty() {
            component.insert("properties".into(), Value::Object(free));
        }
    }
    if !tool["iproperties"].as_object().unwrap().is_empty() {
        out.insert(KEY.to_string(), tool);
    }
    (out, component, losses)
}

#[cfg(test)]
/// The options of `mode` with the default mapping.
fn with(mode: Mode) -> Options {
    Options {
        mode,
        ..Options::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A property-set stream of one section holding `items` (id, type, data) and a
    /// dictionary of `names`, codepage 1200.
    pub fn stream(fmtid: &str, names: &[(u32, &str)], items: &[(u32, u16, Vec<u8>)]) -> Vec<u8> {
        let mut values: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut dict = (names.len() as u32).to_le_bytes().to_vec();
        for (id, name) in names {
            dict.extend(id.to_le_bytes());
            let units: Vec<u16> = name.encode_utf16().chain([0]).collect();
            dict.extend((units.len() as u32).to_le_bytes());
            dict.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            while dict.len() % 4 != 0 {
                dict.push(0);
            }
        }
        values.push((0, dict));
        let mut cp = 2u32.to_le_bytes().to_vec();
        cp.extend(1200u16.to_le_bytes());
        cp.extend([0, 0]);
        values.push((1, cp));
        for (id, kind, data) in items {
            let mut v = (*kind as u32).to_le_bytes().to_vec();
            v.extend(data);
            while v.len() % 4 != 0 {
                v.push(0);
            }
            values.push((*id, v));
        }
        let table = 8 + 8 * values.len();
        let mut section = Vec::new();
        let mut offsets = Vec::new();
        let mut at = table;
        for (id, v) in &values {
            offsets.push((*id, at as u32));
            at += v.len();
        }
        section.extend((at as u32).to_le_bytes());
        section.extend((values.len() as u32).to_le_bytes());
        for (id, off) in offsets {
            section.extend(id.to_le_bytes());
            section.extend(off.to_le_bytes());
        }
        for (_, v) in values {
            section.extend(v);
        }
        let mut out = vec![0xFE, 0xFF, 0, 0, 0x0A, 0, 2, 0];
        out.extend([0u8; 16]);
        out.extend(1u32.to_le_bytes());
        let hex: String = fmtid.chars().filter(|c| *c != '-').collect();
        let b: Vec<u8> = (0..16)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let mut g: Vec<u8> = Vec::new();
        g.extend(b[0..4].iter().rev());
        g.extend(b[4..6].iter().rev());
        g.extend(b[6..8].iter().rev());
        g.extend(&b[8..16]);
        out.extend(g);
        out.extend(48u32.to_le_bytes());
        out.extend(section);
        out
    }

    pub fn text(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let mut v = (units.len() as u32).to_le_bytes().to_vec();
        v.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        v
    }

    #[test]
    fn a_built_stream_reads_back() {
        let s = stream(
            CUSTOM,
            &[(255, "Property Set Name"), (3, "Odd"), (4, "Even1")],
            &[
                (255, 31, text("Inventor User Defined Properties")),
                (3, 31, text("x")),
                (4, 5, 2.5f64.to_le_bytes().to_vec()),
            ],
        );
        let sets = read_stream(&s).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].fmtid, CUSTOM);
        assert_eq!(
            sets[0].names,
            [
                (255, "Property Set Name".to_string()),
                (3, "Odd".into()),
                (4, "Even1".into())
            ]
        );
        assert_eq!(
            sets[0].items[1..],
            [
                (
                    255,
                    Item::Text {
                        text: "Inventor User Defined Properties".into(),
                        exact: true
                    }
                ),
                (
                    3,
                    Item::Text {
                        text: "x".into(),
                        exact: true
                    }
                ),
                (4, Item::Number(2.5))
            ]
        );
    }

    #[test]
    fn dates_are_utc_text() {
        // the creation date of bar.ipt, the zero of an OLE date and the Unix epoch
        assert_eq!(date_text(133291872000000000), "2023-05-22T00:00:00Z");
        assert_eq!(date_text(94353120000000000), "1899-12-30T00:00:00Z");
        assert_eq!(date_text(116444736000000000), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn a_broken_stream_of_an_iproperty_set_is_a_loss() {
        let mut s = stream(DESIGN_TRACKING, &[], &[(5, 31, text("P-1"))]);
        s.truncate(70);
        let props = Properties::of(&[s]);
        assert_eq!(props.unreadable.len(), 1);
        let (meta, component, losses) = metadata(&props, &with(Mode::Mapped));
        assert!(meta.is_empty() && component.is_empty());
        assert_eq!(losses[0].code, "properties-unreadable");
        // a broken set of another kind is not ours
        let mut other = stream(
            "bb586990-af3e-11d3-95a9-00a0c9b6e37a",
            &[],
            &[(5, 31, text("x"))],
        );
        other.truncate(70);
        assert!(Properties::of(&[other]).unreadable.is_empty());
    }

    #[test]
    fn the_mapping_and_the_modes() {
        let streams = [
            stream(
                SUMMARY,
                &[],
                &[
                    (4, 31, text("Ann")),
                    (9, 31, text("  ")),
                    (17, 71, vec![8, 0, 0, 0, 0, 0, 0, 0]),
                ],
            ),
            stream(DOCUMENT_SUMMARY, &[], &[(15, 31, text("Firm"))]),
            stream(
                DESIGN_TRACKING,
                &[],
                &[
                    (5, 31, text("P-1")),
                    (29, 31, text("bad\u{1}")),
                    (36, 6, 25000i64.to_le_bytes().to_vec()),
                    (58, 5, 1.5f64.to_le_bytes().to_vec()),
                    (90, 13, vec![0; 4]),
                ],
            ),
            stream(
                CUSTOM,
                &[(3, "Colour")],
                &[(3, 31, text("red")), (4, 3, 7i32.to_le_bytes().to_vec())],
            ),
            stream(
                "bb586990-af3e-11d3-95a9-00a0c9b6e37a",
                &[],
                &[(16, 31, text("not ours"))],
            ),
        ];
        let props = Properties::of(&streams);
        assert_eq!(props.sets.len(), 4);
        let (meta, component, losses) = metadata(&props, &with(Mode::Mapped));
        assert_eq!(meta["part_number"], "P-1");
        assert_eq!(meta["author"], "Ann");
        assert_eq!(meta["organization"], "Firm");
        assert!(
            !meta.contains_key("revision"),
            "white space only is not mapped"
        );
        assert!(
            !meta.contains_key("description"),
            "a control character is not mapped"
        );
        let ip = &meta[KEY]["iproperties"];
        assert_eq!(
            ip["Inventor Summary Information"],
            json!({ "Author": "Ann", "Revision Number": "  " })
        );
        assert_eq!(
            ip["Design Tracking Properties"]["Estimated Cost"],
            json!(2.5)
        );
        assert_eq!(ip["Design Tracking Properties"]["id 58"], json!(1.5));
        assert_eq!(
            ip["Design Tracking Properties"]["Description"],
            json!("bad\u{1}")
        );
        assert_eq!(
            ip["Inventor User Defined Properties"],
            json!({ "Colour": "red", "id 4": 7 })
        );
        assert!(ip.get("_Private Model Information").is_none());
        let codes: Vec<&str> = losses.iter().map(|l| l.code).collect();
        assert_eq!(codes, ["property-type", "property-not-mapped"]);
        assert_eq!(
            losses[1].message,
            "not made the design property description and the component's description: it holds a control character; kept under com.autodesk.inventor"
        );
        // the component: its own fields, and every other iProperty with a name and a value as
        // text (not the ones known by their id only)
        assert_eq!(
            Value::Object(component),
            json!({ "part_number": "P-1", "properties": { "Author": "Ann", "Company": "Firm", "Estimated Cost": "2.5", "Colour": "red" } })
        );
        let (only, component, losses) = metadata(&props, &with(Mode::InventorOnly));
        assert_eq!(only.keys().collect::<Vec<_>>(), [KEY]);
        assert_eq!(only[KEY], meta[KEY]);
        assert!(component.is_empty());
        assert_eq!(losses.len(), 1);
        let (none, component, losses) = metadata(&props, &with(Mode::None));
        assert!(none.is_empty() && component.is_empty());
        assert_eq!(
            losses.iter().map(|l| l.code).collect::<Vec<_>>(),
            ["properties-not-imported"]
        );
        assert!(
            losses[0].message.starts_with("10 iProperties"),
            "{}",
            losses[0].message
        );
    }

    /// What SolidCraft would refuse as a free property of a component is a loss and stays
    /// under the tool's key; values of other types are text.
    #[test]
    fn the_component_s_free_properties() {
        let long = "N".repeat(129);
        let mut names = vec![
            (2, "Designer"),
            (3, long.as_str()),
            (4, "Odd"),
            (5, "Flag"),
            (6, "When"),
            (7, "Count"),
            (8, "Blank"),
        ];
        let many: Vec<String> = (0..260).map(|i| format!("P{i:03}")).collect();
        names.extend(
            many.iter()
                .enumerate()
                .map(|(i, n)| (300 + i as u32, n.as_str())),
        );
        let mut items = vec![
            (2, 31, text("custom")),
            (3, 31, text("x")),
            (4, 31, text("a\u{1}b")),
            (5, 11, vec![0xFF, 0xFF, 0, 0]),
            (6, 64, 133291872000000000u64.to_le_bytes().to_vec()),
            (7, 3, 7i32.to_le_bytes().to_vec()),
            (8, 31, text(" ")),
        ];
        items.extend((0..260).map(|i| (300 + i as u32, 31, text("v"))));
        let streams = [
            stream(
                DESIGN_TRACKING,
                &[],
                &[(41, 31, text("Ann")), (20, 31, text("Steel"))],
            ),
            stream(CUSTOM, &names, &items),
        ];
        let (meta, component, losses) = metadata(&Properties::of(&streams), &with(Mode::Mapped));
        assert!(
            !meta.contains_key("material"),
            "material is the component's"
        );
        assert_eq!(component["material"], "Steel");
        let free = component["properties"].as_object().unwrap();
        assert_eq!(free.len(), MAX_FREE_PROPERTIES);
        assert_eq!(
            (&free["Designer"], &free["Designer (custom)"]),
            (&json!("Ann"), &json!("custom"))
        );
        assert_eq!(
            (&free["Flag"], &free["When"], &free["Count"]),
            (&json!("true"), &json!("2023-05-22T00:00:00Z"), &json!("7"))
        );
        assert!(
            !free.contains_key("Odd") && !free.contains_key(&long) && !free.contains_key("Blank")
        );
        let said: Vec<(&str, &str)> = losses
            .iter()
            .map(|l| (l.code, l.message.as_str()))
            .collect();
        // two refused, and nine past the 256 a component takes (five before the 260 numbered ones)
        assert_eq!(said.len(), 2 + (5 + 260 - MAX_FREE_PROPERTIES), "{said:?}");
        assert!(said.iter().all(|(code, _)| *code == "property-not-mapped"));
        assert!(
            said[0].1.contains("its name is longer than the 128 bytes"),
            "{}",
            said[0].1
        );
        assert!(
            said[1].1.contains("it holds a control character"),
            "{}",
            said[1].1
        );
        assert!(
            said[2].1.contains("at most 256 free properties"),
            "{}",
            said[2].1
        );
        // all of it stays under the tool's key
        assert_eq!(
            meta[KEY]["iproperties"]["Inventor User Defined Properties"]
                .as_object()
                .unwrap()
                .len(),
            7 + 260
        );
    }

    #[test]
    fn too_much_drops_the_largest_value() {
        let big = "x".repeat(70_000);
        let streams = [stream(
            DESIGN_TRACKING,
            &[],
            &[(5, 31, text("P-1")), (56, 31, text(&big))],
        )];
        let (meta, _, losses) = metadata(&Properties::of(&streams), &with(Mode::Mapped));
        assert_eq!(
            meta[KEY]["iproperties"]["Design Tracking Properties"],
            json!({ "Part Number": "P-1" })
        );
        assert_eq!(
            losses.iter().map(|l| l.code).collect::<Vec<_>>(),
            ["property-too-large"]
        );
        assert_eq!(losses[0].subject, "Design Tracking Properties: id 56");
    }

    #[test]
    fn the_choices() {
        assert_eq!(Mode::of("default"), Some(Mode::Mapped));
        assert_eq!(Mode::of("inventor"), Some(Mode::InventorOnly));
        assert_eq!(Mode::of("none"), Some(Mode::None));
        assert_eq!(Mode::of("x"), None);
    }

    /// A mapping file's bytes for the targets `targets`.
    fn file(targets: Value) -> Vec<u8> {
        json!({ "format": MAPPING_FORMAT, "iproperties": targets })
            .to_string()
            .into_bytes()
    }

    /// The default options with the mapping file `targets`.
    fn mapped(targets: Value) -> Options {
        Options::default().with_file(MAPPING_FILE, Ok(file(targets)))
    }

    /// The user's mapping (MAPPING.md "The user's mapping"): the defaults are the fixed
    /// mapping, a choice fills its target, none leaves it empty, the free properties follow
    /// the component's fields, the file is named in the report, `inventor` ignores it.
    #[test]
    fn the_user_s_mapping() {
        let streams = [
            stream(
                SUMMARY,
                &[],
                &[(2, 31, text("Bracket")), (4, 31, text("Ann"))],
            ),
            stream(DOCUMENT_SUMMARY, &[], &[(15, 31, text("Firm"))]),
            stream(
                DESIGN_TRACKING,
                &[],
                &[(5, 31, text("P-1")), (20, 31, text("Steel"))],
            ),
        ];
        let props = Properties::of(&streams);
        assert_eq!(Options::of(&json!({})), Ok(Options::default()));
        assert_eq!(
            Options::of(&json!({ "file_properties": null })),
            Ok(Options::default())
        );
        assert_eq!(
            Options::of(&json!({ "file_properties": "x" }))
                .unwrap_err()
                .0,
            "options.file_properties"
        );
        let defaults: Vec<Value> = Mapping::default().0.iter().map(Take::to_json).collect();
        assert_eq!(
            defaults,
            [
                json!("Part Number"),
                json!("Description"),
                json!("Revision Number"),
                json!("Project"),
                json!("Author"),
                json!("Company"),
                Value::Null,
                json!("Material")
            ]
        );
        // a file of the defaults written out gives the default output, but for the report's item
        let all = Options::default().with_file(
            MAPPING_FILE,
            Ok(Mapping::default().to_json().to_string().into_bytes()),
        );
        assert_eq!(all.mapping, Mapping::default());
        let (meta, component, losses) = metadata(&props, &all);
        let (dmeta, dcomponent, dlosses) = metadata(&props, &Options::default());
        assert_eq!((&meta, &component), (&dmeta, &dcomponent));
        assert!(dlosses.is_empty());
        assert_eq!(
            losses
                .iter()
                .map(|l| (l.severity, l.code, l.subject.as_str(), l.message.as_str()))
                .collect::<Vec<_>>(),
            [(
                "info",
                "mapping-file-used",
                MAPPING_FILE,
                "the iProperties were mapped as inventor-import.json says"
            )]
        );
        // names ignore ASCII case; a target left out keeps its default
        let chosen = mapped(
            json!({ "part_number": "title", "author": null, "license": "Company", "organization": "COMPANY" }),
        );
        let (meta, component, losses) = metadata(&props, &chosen);
        assert_eq!(
            losses.iter().map(|l| l.code).collect::<Vec<_>>(),
            ["mapping-file-used"]
        );
        assert_eq!(
            meta.keys().collect::<Vec<_>>(),
            ["part_number", "organization", "license", KEY]
        );
        assert_eq!(
            (
                &meta["part_number"],
                &meta["organization"],
                &meta["license"]
            ),
            (&json!("Bracket"), &json!("Firm"), &json!("Firm"))
        );
        // Title fills a field of the component, so it is not a free property; Part Number is
        assert_eq!(
            Value::Object(component),
            json!({ "part_number": "Bracket", "material": "Steel", "properties": { "Author": "Ann", "Company": "Firm", "Part Number": "P-1" } })
        );
        assert_eq!(
            meta[KEY], dmeta[KEY],
            "everything is kept whatever the mapping"
        );
        // the component's material from none: Material is a free property
        let (_, component, _) = metadata(&props, &mapped(json!({ "material": "None" })));
        assert!(component.get("material").is_none());
        assert_eq!(component["properties"]["Material"], "Steel");
        // not looked for, and ignored, unless the mapping is used
        let inventor = Options::of(&json!({ "file_properties": "inventor" })).unwrap();
        assert!(!inventor.reads_mapping() && Options::default().reads_mapping());
        let with_file = inventor
            .clone()
            .with_file(MAPPING_FILE, Ok(file(json!({ "part_number": "Title" }))));
        assert_eq!(metadata(&props, &with_file), metadata(&props, &inventor));
        let none = Options::of(&json!({ "file_properties": "none" })).unwrap();
        assert_eq!(
            metadata(
                &props,
                &none.clone().with_file(MAPPING_FILE, Err("x".into()))
            ),
            metadata(&props, &none)
        );
    }

    /// A file that cannot be read or does not say a mapping exactly is set aside whole: the
    /// default mapping and one item naming the file and the first problem.
    #[test]
    fn an_invalid_mapping_file() {
        let streams = [stream(
            DESIGN_TRACKING,
            &[],
            &[(5, 31, text("P-1")), (7, 31, text("Pro"))],
        )];
        let props = Properties::of(&streams);
        let (dmeta, dcomponent, _) = metadata(&props, &Options::default());
        let why = |read: Result<Vec<u8>, String>| {
            let options = Options::default().with_file("there/inventor-import.json", read);
            assert_eq!(options.mapping, Mapping::default());
            let (meta, component, losses) = metadata(&props, &options);
            assert_eq!(
                (&meta, &component),
                (&dmeta, &dcomponent),
                "the default mapping"
            );
            assert_eq!(losses.len(), 1);
            let l = &losses[0];
            assert_eq!(
                (l.severity, l.code, l.subject.as_str()),
                (
                    "degraded",
                    "mapping-file-invalid",
                    "there/inventor-import.json"
                )
            );
            let head = "not used, the iProperties were mapped as by default: ";
            assert!(l.message.starts_with(head), "{}", l.message);
            l.message[head.len()..].to_string()
        };
        let raw = |s: &str| Ok(s.as_bytes().to_vec());
        assert_eq!(why(Err("permission denied".into())), "permission denied");
        assert_eq!(why(Ok(vec![0xff, 0xfe])), "not UTF-8 text");
        assert!(why(raw("{\"format\": ")).starts_with("not JSON: "));
        assert_eq!(why(raw("[]")), "not a JSON object");
        assert_eq!(
            why(raw("{}")),
            "no format (\"format\": \"inventor-import-mapping/1\")"
        );
        assert_eq!(
            why(raw("{\"format\": \"inventor-import-mapping/2\"}")),
            "format is \"inventor-import-mapping/2\", not \"inventor-import-mapping/1\""
        );
        assert_eq!(
            why(raw(
                "{\"format\": \"inventor-import-mapping/1\", \"mapping\": {}}"
            )),
            "unknown key \"mapping\" (known: format, iproperties)"
        );
        assert_eq!(
            why(raw(
                "{\"format\": \"inventor-import-mapping/1\", \"iproperties\": []}"
            )),
            "iproperties is not a JSON object"
        );
        assert_eq!(why(Ok(file(json!({ "Part Number": "Title" })))), "iproperties: unknown target \"Part Number\" (known: part_number, description, revision, project, author, organization, license, material)");
        let bad = why(Ok(file(
            json!({ "part_number": "Title", "material": "Steel" }),
        )));
        assert!(bad.starts_with("iproperties.material: \"Steel\" is not null, \"None\", an iProperty name (Author, Category,"), "{bad}");
        assert!(
            bad.ends_with("Web Link) or {\"set\": SET, \"name\": NAME}"),
            "{bad}"
        );
        for v in [
            json!(3),
            json!({ "custom": "A" }),
            json!({ "set": "S" }),
            json!({ "set": "", "name": "A" }),
            json!({ "set": "S", "name": "" }),
            json!({ "set": "S", "name": 3 }),
            json!({ "set": "S", "name": "A", "x": 1 }),
            json!("Creation Date"),
            json!(""),
        ] {
            assert!(why(Ok(file(json!({ "project": v })))).starts_with("iproperties.project: "));
        }
        // an empty object, and a file without iproperties: the defaults, used
        assert_eq!(
            Options::default()
                .with_file("f", raw("{\"format\": \"inventor-import-mapping/1\"}"))
                .file,
            MappingFile::Used("f".into())
        );
        assert_eq!(mapped(json!({})).mapping, Mapping::default());
        // the file as written reads back
        let m = mapped(json!({ "project": { "set": "Inventor User Defined Properties", "name": "Order" }, "license": "Web Link" })).mapping;
        assert_eq!(Mapping::read(m.to_json().to_string().as_bytes()), Ok(m));
    }

    /// A target given as `{"set", "name"}` takes the iProperty of that key in that set, as
    /// kept under the tool key: a custom property (the first of a name), a standard one, one
    /// known by id only, a value that is not text; each target its own; a set or a name the
    /// part does not have leaves the target empty and says so.
    #[test]
    fn an_iproperty_by_set_and_name() {
        let streams = [
            stream(
                DESIGN_TRACKING,
                &[],
                &[
                    (5, 31, text("P-1")),
                    (20, 31, text("Steel")),
                    (99, 31, text("by id")),
                ],
            ),
            stream(
                CUSTOM,
                &[(2, "Order"), (3, "Weight"), (4, "Order"), (5, "Odd")],
                &[
                    (2, 31, text("A-7")),
                    (3, 5, 2.5f64.to_le_bytes().to_vec()),
                    (4, 31, text("second")),
                    (5, 31, text("a\u{1}")),
                ],
            ),
        ];
        let props = Properties::of(&streams);
        let user = |name: &str| json!({ "set": "Inventor User Defined Properties", "name": name });
        let tracking = |name: &str| json!({ "set": "Design Tracking Properties", "name": name });
        // a custom property on two targets, one of them a field of the component; another on a
        // third; one known by id only; a standard one through its set
        let chosen = mapped(
            json!({ "part_number": user("Order"), "license": user("Order"), "project": user("Weight"), "author": tracking("id 99"), "organization": tracking("Material") }),
        );
        let (meta, component, losses) = metadata(&props, &chosen);
        // (Odd is refused as a free property, whatever the mapping)
        assert_eq!(
            losses
                .iter()
                .map(|l| (l.code, l.subject.as_str()))
                .collect::<Vec<_>>(),
            [
                ("mapping-file-used", MAPPING_FILE),
                (
                    "property-not-mapped",
                    "Inventor User Defined Properties: Odd"
                )
            ]
        );
        assert_eq!(
            (&meta["part_number"], &meta["license"]),
            (&json!("A-7"), &json!("A-7"))
        );
        // a number as text, as a free property is
        assert_eq!(
            (&meta["project"], &meta["author"], &meta["organization"]),
            (&json!("2.5"), &json!("by id"), &json!("Steel"))
        );
        assert_eq!(component["part_number"], "A-7");
        // Order fills the component's part number: not a free property; the second Order (its
        // key under the tool key), Weight (a design property only) and Part Number are
        let free = component["properties"].as_object().unwrap();
        assert_eq!(
            free.keys().collect::<Vec<_>>(),
            ["Part Number", "Weight", "Order (id 4)"]
        );
        assert_eq!(
            (&free["Order (id 4)"], &free["Weight"]),
            (&json!("second"), &json!("2.5"))
        );
        // the second of a name by its key; the shorthand and its set give the same
        let (meta, _, _) = metadata(&props, &mapped(json!({ "project": user("Order (id 4)") })));
        assert_eq!(meta["project"], "second");
        assert_eq!(
            metadata(&props, &mapped(json!({ "material": tracking("Material") }))),
            metadata(&props, &mapped(json!({ "material": "Material" })))
        );
        // the material through its set fills the component's field: not a free property
        let (_, component, _) =
            metadata(&props, &mapped(json!({ "material": tracking("Material") })));
        assert!(
            component["properties"].get("Material").is_none() && component["material"] == "Steel"
        );
        // not found: the exact name only, a set the part does not have, a set no part has
        let (meta, component, losses) = metadata(
            &props,
            &mapped(json!({
                "project": user("order"), "material": user("order"),
                "author": json!({ "set": "Inventor Summary Information", "name": "Author" }),
                "license": json!({ "set": "Some Add-in", "name": "Code" }),
            })),
        );
        assert!(
            !meta.contains_key("project")
                && !meta.contains_key("author")
                && !meta.contains_key("license")
                && component.get("material").is_none()
        );
        let said: Vec<(&str, &str, &str, &str)> = losses
            .iter()
            .filter(|l| l.code == "property-not-found")
            .map(|l| (l.severity, l.code, l.subject.as_str(), l.message.as_str()))
            .collect();
        assert_eq!(said, [
            ("info", "property-not-found", "Inventor User Defined Properties: order", "the design property project left empty: the part has no iProperty \"order\" in Inventor User Defined Properties"),
            ("info", "property-not-found", "Inventor Summary Information: Author", "the design property author left empty: the part has no set Inventor Summary Information"),
            ("info", "property-not-found", "Some Add-in: Code", "the design property license left empty: the part has no set Some Add-in"),
            ("info", "property-not-found", "Inventor User Defined Properties: order", "the component's material left empty: the part has no iProperty \"order\" in Inventor User Defined Properties"),
        ]);
        // what SolidCraft would refuse
        let (meta, _, losses) = metadata(&props, &mapped(json!({ "author": user("Odd") })));
        assert!(!meta.contains_key("author"));
        assert_eq!(
            (losses[1].code, losses[1].subject.as_str()),
            (
                "property-not-mapped",
                "Inventor User Defined Properties: Odd"
            )
        );
        // ignored unless the mapping is used
        let inventor = Options::of(&json!({ "file_properties": "inventor" })).unwrap();
        let with_file = inventor
            .clone()
            .with_file(MAPPING_FILE, Ok(file(json!({ "material": user("Order") }))));
        assert_eq!(
            metadata(&props, &with_file),
            metadata(&props, &with(Mode::InventorOnly))
        );
    }

    /// Every target's default is a choice; the names are those of the sets (FORMAT.md
    /// section 7) and differ in more than ASCII case.
    #[test]
    fn the_targets_and_the_names() {
        assert!(TARGETS.iter().all(|t| Take::of(t.default).is_some()));
        for p in &PICKS {
            let known = SETS.iter().find(|k| k.fmtid == p.fmtid).unwrap();
            assert_eq!(
                known.ids.iter().find(|i| i.0 == p.id).map(|i| i.1),
                Some(p.title)
            );
        }
        let mut lower: Vec<String> = PICKS
            .iter()
            .map(|p| p.title.to_ascii_lowercase())
            .chain([NO_PICK.to_ascii_lowercase()])
            .collect();
        lower.sort();
        lower.dedup();
        assert_eq!(lower.len(), PICKS.len() + 1);
    }

    /// The editor (`mapping/inventor-import-mapping.html`) offers the targets and the names
    /// of this module: its `<script id="model">` holds them, and they cannot drift apart.
    #[test]
    fn the_editor_s_lists_are_these() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../mapping/inventor-import-mapping.html"
        );
        let html = std::fs::read_to_string(path).unwrap();
        let start = html
            .find("<script type=\"application/json\" id=\"model\">")
            .expect("the model block")
            + "<script type=\"application/json\" id=\"model\">".len();
        let end = start + html[start..].find("</script>").unwrap();
        let model: Value = serde_json::from_str(&html[start..end]).unwrap();
        let targets: Vec<Value> = TARGETS.iter().map(|t| json!({ "key": t.key, "title": t.title, "default": Take::of(t.default).unwrap().to_json() })).collect();
        let names: Vec<&str> = PICKS.iter().map(|p| p.title).collect();
        let sets: Vec<&str> = set_names().collect();
        assert_eq!(
            model,
            json!({ "format": MAPPING_FORMAT, "file": MAPPING_FILE, "targets": targets, "names": names, "sets": sets })
        );
    }
}

#[cfg(test)]
mod fixtures {
    use super::*;

    fn properties(name: &str) -> Properties {
        let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        let data = std::fs::read(path).unwrap();
        let mut file = crate::container::PartFile::open(&data, None).unwrap();
        Properties::of(&file.take_property_streams())
    }

    /// The bytes of the project's own fixture `bar.ipt` (Inventor 2024): eight property-set
    /// streams, four of them iProperties, one custom property; the thumbnail is left out.
    #[test]
    fn bar() {
        let p = properties("bar.ipt");
        assert_eq!(p.sets.len(), 4);
        assert!(p.unreadable.is_empty());
        let (m, component, losses) = metadata(&p, &with(Mode::Mapped));
        assert!(losses.is_empty());
        assert_eq!(m.keys().collect::<Vec<_>>(), ["part_number", "author", KEY]);
        assert_eq!(
            (&m["part_number"], &m["author"]),
            (&json!("bar"), &json!("Patrick"))
        );
        let ip = &m[KEY]["iproperties"];
        assert_eq!(
            ip["Inventor Summary Information"],
            json!({ "Author": "Patrick" })
        );
        assert!(
            ip.get("Inventor Document Summary Information").is_none(),
            "it holds only its own ids"
        );
        assert_eq!(
            ip["Inventor User Defined Properties"],
            json!({ "Biacromia_Breadth": "40,0 cm" })
        );
        let dt = &ip["Design Tracking Properties"];
        assert_eq!(dt["Creation Date"], "2023-05-22T00:00:00Z");
        assert_eq!(dt["Material"], "Wood (Cherry)");
        assert_eq!(dt["Density"], json!(0.63));
        assert_eq!(dt["Saved With"], "2024 (Build 280153020, 153B)");
        assert_eq!(dt["Appearance"], "Cherry - Natural Low Gloss");
        assert_eq!(dt["id 21"], "{AE3D3588-3BD2-4BD4-A87C-36135B473CA1}");
        assert_eq!(dt["id 40"], json!(1));
        assert_eq!(dt.as_object().unwrap().len(), 14);
        // the component: part number and material, and the named iProperties as text
        assert_eq!(
            Value::Object(component),
            json!({ "part_number": "bar", "material": "Wood (Cherry)", "properties": {
                "Author": "Patrick", "Creation Date": "2023-05-22T00:00:00Z", "File Subtype": "Modeling",
                "Designer": "Patrick", "Density": "0.63", "Saved With": "2024 (Build 280153020, 153B)",
                "Appearance": "Cherry - Natural Low Gloss", "Biacromia_Breadth": "40,0 cm" } })
        );
        // the user's other choices
        assert_eq!(
            metadata(&p, &with(Mode::InventorOnly))
                .0
                .keys()
                .collect::<Vec<_>>(),
            [KEY]
        );
        let (none, _, losses) = metadata(&p, &with(Mode::None));
        assert!(none.is_empty());
        assert_eq!(
            losses[0].message,
            "16 iProperties of the file are not imported (option \"Don't import\")"
        );
    }
}
