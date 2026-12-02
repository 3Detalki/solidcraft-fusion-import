//! Finding the files an assembly refers to (docs/inventor/MAPPING.md "Assemblies: finding the files").
//!
//! One search, [`find`], over a [`Folder`]: what a folder can answer. Two folders exist: the
//! project on disk ([`Disk`], for the command line: it may list) and the plugin's reach
//! ([`PluginReach`] over a [`Source`]: only below the opened file's folder, only a known path,
//! the file name's case ignored, no listing).

use crate::assembly::{self, Document, Kind, Reference};
use std::collections::{HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};

/// A path below the folder's base, as names.
pub type Path = Vec<String>;

/// What a folder can answer. Paths are names below its base, never with `..`.
pub trait Folder {
    /// The file at `path` as the folder spells it, when it is there and may be read.
    fn resolve(&self, path: &[String]) -> Option<Path>;
    /// Every file called `name` (case ignored), or `None` when this folder cannot list.
    fn named(&self, name: &str) -> Option<Vec<Path>>;
    /// The bytes of the file at `path` (a path `resolve` answered).
    fn read(&self, path: &[String]) -> Option<Vec<u8>>;
    /// The size in bytes of the file at `path` (a path `resolve` answered), when it can be
    /// told without reading the file.
    fn size(&self, _path: &[String]) -> Option<u64> {
        None
    }
    /// Whether this folder may read only a part of what lies on disk (the plugin's reach
    /// ends at the opened assembly's folder), and then whether `path` lies within it.
    fn bounded(&self) -> bool {
        false
    }
    fn reaches(&self, _path: &[String]) -> bool {
        true
    }
    /// The bytes this folder may still read (the plugin's host lets one import read so
    /// much); none: no limit.
    fn left(&self) -> Option<u64> {
        None
    }
}

/// How a file was found.
#[derive(Debug, Clone, PartialEq)]
pub enum How {
    /// At the stored path taken relative to the assembly's own stored path.
    StoredPath,
    /// Beside the assembly, by name.
    Beside,
    /// The one file of that name in the project.
    ByName,
    /// Several files of that name; `matching` of them carry the stored internal name and the
    /// nearest of those is taken (more than one: copies of one document).
    InternalName { candidates: usize, matching: usize },
    /// A document kept inside the assembly (`LocalDocs`).
    Inside,
}

impl How {
    pub fn text(&self) -> String {
        match self {
            How::StoredPath => "by stored path".into(),
            How::Beside => "beside the assembly".into(),
            How::ByName => "by name".into(),
            How::InternalName { candidates, matching: 1 } => {
                format!("by internal name among {candidates} files of that name")
            }
            How::InternalName { candidates, matching } => format!(
                "by internal name: {matching} of {candidates} files of that name are copies of the document, the nearest taken"
            ),
            How::Inside => "kept inside the assembly".into(),
        }
    }
}

/// What became of one reference.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Found {
        path: Path,
        how: How,
    },
    /// Several files of that name and none carries the stored internal name (or it could not
    /// be read): the nearest is taken.
    Ambiguous {
        chosen: Path,
        candidates: Vec<Path>,
    },
    /// Not within the reach, but on disk (the wider folder found it); `below`: below the
    /// opened assembly's folder, only not at the stored path.
    NotReachable {
        path: Path,
        below: bool,
    },
    /// The assembly keeps the file at a place the folder may not read (`stored`: the stored
    /// path relative to the assembly, or as the file has it when it lies on another drive),
    /// and it is not beside the assembly; whether it exists is not known.
    Outside {
        stored: String,
    },
    Missing {
        tried: Vec<Path>,
    },
}

impl Outcome {
    pub fn name(&self) -> &'static str {
        match self {
            Outcome::Found { .. } => "found",
            Outcome::Ambiguous { .. } => "ambiguous",
            Outcome::NotReachable { .. } => "not reachable",
            Outcome::Outside { .. } => "outside",
            Outcome::Missing { .. } => "missing",
        }
    }

    /// The file that is used, if any.
    pub fn file(&self) -> Option<&Path> {
        match self {
            Outcome::Found { path, .. } => Some(path),
            Outcome::Ambiguous { chosen, .. } => Some(chosen),
            _ => None,
        }
    }
}

/// One assembly file of the tree: its document (or why it could not be read) and, per
/// reference, the outcome and the index of the listed sub-assembly it leads to.
#[derive(Debug, Clone)]
pub struct Listed {
    pub path: Path,
    pub document: Result<Document, String>,
    pub outcomes: Vec<Outcome>,
    /// Per reference: the entry of [`Report::assemblies`] a found sub-assembly is listed as,
    /// or `None`; `cycle` marks one that refers back to an assembly above it.
    pub follows: Vec<Option<usize>>,
    pub cycle: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct Report {
    /// The opened assembly first, then each sub-assembly once.
    pub assemblies: Vec<Listed>,
}

/// What the user can do about a file outside the plugin's reach.
pub const OUTSIDE_ADVICE: &str = "Open the assembly from a folder that contains its parts, or import it with the command line or the batch script";
/// Said with a file that was not found and whose name starts with a dot: the plugin's host
/// refuses such a name, so the plugin cannot tell a file that is there from one that is not.
const DOT_NAME_ADVICE: &str = ". The plugin cannot read a file whose name starts with a dot: if it is there, rename it, or use the command line";

/// The loss item for a reference that is not found for sure: code and text.
pub fn loss(reference: &Reference, outcome: &Outcome) -> Option<(&'static str, String)> {
    let what = match reference.kind {
        Kind::Assembly => "sub-assembly",
        Kind::Part => "part",
        Kind::Other => "file",
    };
    let name = &reference.file_name;
    let shown = |p: &Path| p.join("/");
    match outcome {
        Outcome::Found { .. } => None,
        Outcome::Ambiguous { chosen, candidates } => Some((
            "part-ambiguous",
            format!(
                "{what} {name}: {} files have that name and none is the document the assembly was saved with; {} was taken",
                candidates.len(),
                shown(chosen)
            ),
        )),
        Outcome::NotReachable { path, below: true } => Some((
            "part-not-reachable",
            format!(
                "{what} {name}: it is at {} below the assembly's folder, but not where the assembly says; the plugin can read a file only at the stored path or beside the assembly",
                shown(path)
            ),
        )),
        Outcome::NotReachable { path, below: false } => Some((
            "part-not-reachable",
            format!(
                "{what} {name}: it is at {}, outside the folder of the opened assembly, which is all the plugin may read. {OUTSIDE_ADVICE}",
                shown(path)
            ),
        )),
        Outcome::Outside { stored } => Some((
            "part-not-reachable",
            format!("{what} {name}: the assembly keeps it at {stored}, outside the folder of the opened assembly, which is all the plugin may read. {OUTSIDE_ADVICE}"),
        )),
        Outcome::Missing { tried } => Some((
            "part-not-found",
            match tried.as_slice() {
                [] => format!("{what} {name}: not found"),
                t => format!(
                    "{what} {name}: not found (tried {}){}",
                    t.iter().map(shown).collect::<Vec<_>>().join(", "),
                    if name.starts_with('.') { DOT_NAME_ADVICE } else { "" }
                ),
            },
        )),
    }
}

/// `folder` + `names`, with `..` going up; `None` when it climbs above the base.
fn join(folder: &[String], names: &[String]) -> Option<Path> {
    let mut out = folder.to_vec();
    for n in names {
        match n.as_str() {
            ".." => {
                out.pop()?;
            }
            "." | "" => {}
            _ => out.push(n.clone()),
        }
    }
    Some(out)
}

/// Steps from folder `from` to the folder of file `to` (up, then down).
fn distance(from: &[String], to: &[String]) -> usize {
    let folder = &to[..to.len().saturating_sub(1)];
    let common = from.iter().zip(folder).take_while(|(a, b)| a == b).count();
    (from.len() - common) + (folder.len() - common)
}

fn same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.to_lowercase() == y.to_lowercase())
}

/// The outcome of one reference of the assembly at `assembly` in `folder`.
fn locate(folder: &dyn Folder, assembly: &[String], document: &Document, r: &Reference) -> Outcome {
    let dir = &assembly[..assembly.len().saturating_sub(1)];
    if let Some(key) = &r.embedded {
        return match document.local_docs.iter().any(|k| k == key) {
            true => Outcome::Found {
                path: assembly.to_vec(),
                how: How::Inside,
            },
            false => Outcome::Missing { tried: Vec::new() },
        };
    }
    let mut tried = Vec::new();
    if let Some(at) = r.relative.as_ref().and_then(|rel| join(dir, rel)) {
        if let Some(path) = folder.resolve(&at) {
            return Outcome::Found {
                path,
                how: How::StoredPath,
            };
        }
        tried.push(at);
    }
    let beside_at = join(dir, std::slice::from_ref(&r.file_name)).unwrap_or_default();
    let beside = match tried.iter().any(|t| same(t, &beside_at)) {
        true => None,
        false => {
            let hit = folder.resolve(&beside_at);
            tried.push(beside_at);
            hit
        }
    };
    let mut candidates: Vec<Path> = match folder.named(&r.file_name) {
        Some(all) => all,
        None => beside.clone().into_iter().collect(),
    };
    if let Some(b) = &beside {
        if !candidates.contains(b) {
            candidates.push(b.clone());
        }
    }
    candidates.sort_by(|a, b| {
        distance(dir, a)
            .cmp(&distance(dir, b))
            .then_with(|| a.cmp(b))
    });
    candidates.dedup();
    match candidates.len() {
        0 => Outcome::Missing { tried },
        1 => {
            let path = candidates.remove(0);
            let how = if beside.as_ref() == Some(&path) {
                How::Beside
            } else {
                How::ByName
            };
            Outcome::Found { path, how }
        }
        n => {
            let matching: Vec<&Path> = candidates
                .iter()
                .filter(|c| {
                    folder
                        .read(c)
                        .and_then(|data| assembly::read_own(&data).ok())
                        .is_some_and(|own| own.internal_name == r.internal_name)
                })
                .collect();
            match matching.first() {
                Some(first) => Outcome::Found {
                    path: (*first).clone(),
                    how: How::InternalName {
                        candidates: n,
                        matching: matching.len(),
                    },
                },
                None => Outcome::Ambiguous {
                    chosen: candidates[0].clone(),
                    candidates,
                },
            }
        }
    }
}

/// Where the assembly at `assembly` keeps the reference `r`, when that is a place `folder`
/// may not read: the stored path climbs above the folder's base, lies outside its reach or
/// on another drive.
fn outside(folder: &dyn Folder, assembly: &[String], r: &Reference) -> Option<String> {
    if r.embedded.is_some() || !folder.bounded() {
        return None;
    }
    let dir = &assembly[..assembly.len().saturating_sub(1)];
    match &r.relative {
        None => (!r.stored_path.is_empty() && r.stored_path != r.file_name)
            .then(|| r.stored_path.clone()),
        Some(rel) => match join(dir, rel) {
            Some(at) if folder.reaches(&at) => None,
            _ => Some(rel.join("/")),
        },
    }
}

/// Finds the files of the assembly at `assembly` (a path `folder` answers) and of its
/// sub-assemblies, each sub-assembly once, with a guard against cycles. A reference `folder`
/// cannot find is looked for in `wider` too: found there, it is not reachable, else missing.
pub fn find(assembly: &[String], folder: &dyn Folder, wider: Option<&dyn Folder>) -> Report {
    find_with(assembly, folder, wider, &mut |_| {})
}

/// As [`find`]. `on_read` is given the bytes of each assembly file when it is read (`None`:
/// it cannot be read), once for each entry of [`Report::assemblies`] and in their order, so
/// that whoever needs more of the file than its list of references reads it only once.
pub fn find_with(
    assembly: &[String],
    folder: &dyn Folder,
    wider: Option<&dyn Folder>,
    on_read: &mut dyn FnMut(Option<&[u8]>),
) -> Report {
    let top_dir = &assembly[..assembly.len().saturating_sub(1)];
    let mut report = Report {
        assemblies: Vec::new(),
    };
    let mut listed: HashMap<String, usize> = HashMap::new();
    let key = |p: &[String]| p.join("/").to_lowercase();
    // (path, the keys of the assemblies above it)
    let mut todo: Vec<(Path, HashSet<String>, Option<(usize, usize)>)> =
        vec![(assembly.to_vec(), HashSet::new(), None)];
    while let Some((path, above, from)) = todo.pop() {
        let k = key(&path);
        if let Some(&i) = listed.get(&k) {
            if let Some((a, r)) = from {
                report.assemblies[a].follows[r] = Some(i);
            }
            continue;
        }
        let data = folder.read(&path);
        on_read(data.as_deref());
        let document = match &data {
            Some(data) => assembly::read(data).map_err(|e| e.to_string()),
            None => Err("the file cannot be read".to_string()),
        };
        drop(data);
        let mut outcomes = Vec::new();
        if let Ok(doc) = &document {
            for r in &doc.references {
                let mut o = locate(folder, &path, doc, r);
                if let (Outcome::Missing { .. }, Some(w)) = (&o, wider) {
                    if let Some(found) = locate(w, &path, doc, r).file() {
                        let below = found.starts_with(top_dir);
                        o = Outcome::NotReachable {
                            path: found.clone(),
                            below,
                        };
                    }
                }
                if let (Outcome::Missing { .. }, Some(stored)) = (&o, outside(folder, &path, r)) {
                    o = Outcome::Outside { stored };
                }
                outcomes.push(o);
            }
        }
        let n = outcomes.len();
        let index = report.assemblies.len();
        listed.insert(k.clone(), index);
        if let Some((a, r)) = from {
            report.assemblies[a].follows[r] = Some(index);
        }
        let mut cycle = vec![false; n];
        let mut next = Vec::new();
        if let Ok(doc) = &document {
            let mut above = above.clone();
            above.insert(k);
            for (i, (r, o)) in doc.references.iter().zip(&outcomes).enumerate() {
                let Some(file) = o.file() else { continue };
                if r.kind != Kind::Assembly || r.embedded.is_some() {
                    continue;
                }
                if above.contains(&key(file)) {
                    cycle[i] = true;
                    continue;
                }
                next.push((file.clone(), above.clone(), Some((index, i))));
            }
        }
        report.assemblies.push(Listed {
            path,
            document,
            outcomes,
            follows: vec![None; n],
            cycle,
        });
        // depth first, in list order
        todo.extend(next.into_iter().rev());
    }
    report
}

/// The counts of a report.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Totals {
    pub assemblies: usize,
    pub unread: usize,
    pub references: usize,
    pub found: usize,
    pub by_stored_path: usize,
    pub copies: usize,
    pub ambiguous: usize,
    pub not_reachable: usize,
    pub not_reachable_below: usize,
    /// Nowhere in the folder (and the wider one). `outside` of them: the assembly keeps the
    /// file at a place the folder may not read.
    pub missing: usize,
    pub outside: usize,
    pub cycles: usize,
}

impl Totals {
    /// Every file of the tree found for sure and every assembly read.
    pub fn complete(&self) -> bool {
        self.unread == 0 && self.found == self.references
    }
}

pub fn totals(report: &Report) -> Totals {
    let mut t = Totals {
        assemblies: report.assemblies.len(),
        ..Totals::default()
    };
    for a in &report.assemblies {
        if a.document.is_err() {
            t.unread += 1;
        }
        t.cycles += a.cycle.iter().filter(|c| **c).count();
        for o in &a.outcomes {
            t.references += 1;
            match o {
                Outcome::Found { how, .. } => {
                    t.found += 1;
                    match how {
                        How::StoredPath => t.by_stored_path += 1,
                        How::InternalName { matching, .. } if *matching > 1 => t.copies += 1,
                        _ => {}
                    }
                }
                Outcome::Ambiguous { .. } => t.ambiguous += 1,
                Outcome::NotReachable { below, .. } => {
                    t.not_reachable += 1;
                    if *below {
                        t.not_reachable_below += 1;
                    }
                }
                Outcome::Outside { .. } => {
                    t.missing += 1;
                    t.outside += 1;
                }
                Outcome::Missing { .. } => t.missing += 1,
            }
        }
    }
    t
}

fn lower(s: &std::ffi::OsStr) -> String {
    s.to_string_lossy().to_lowercase()
}

/// The project on disk below `root`: names are matched ignoring case (the files come from
/// Windows), and it may list (an index of every file by name, made on first use).
pub struct Disk {
    root: PathBuf,
    index: std::cell::OnceCell<HashMap<String, Vec<Path>>>,
}

impl Disk {
    pub fn new(root: impl Into<PathBuf>) -> Disk {
        Disk {
            root: root.into(),
            index: std::cell::OnceCell::new(),
        }
    }

    fn index(&self) -> &HashMap<String, Vec<Path>> {
        self.index.get_or_init(|| {
            let mut index: HashMap<String, Vec<Path>> = HashMap::new();
            let mut stack: Vec<Path> = vec![Vec::new()];
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(self.on_disk(&dir)) else {
                    continue;
                };
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let Ok(kind) = e.file_type() else { continue };
                    let mut path = dir.clone();
                    path.push(name.clone());
                    if kind.is_dir() {
                        if name != ".git" {
                            stack.push(path);
                        }
                    } else if kind.is_file() {
                        index.entry(name.to_lowercase()).or_default().push(path);
                    }
                }
            }
            index
        })
    }

    pub fn on_disk(&self, path: &[String]) -> PathBuf {
        let mut p = self.root.clone();
        p.extend(path);
        p
    }
}

impl Folder for Disk {
    fn resolve(&self, path: &[String]) -> Option<Path> {
        let mut out: Path = Vec::new();
        for (i, name) in path.iter().enumerate() {
            let last = i + 1 == path.len();
            let here = self.on_disk(&out);
            let exact = here.join(name);
            let ok = |p: &FsPath| if last { p.is_file() } else { p.is_dir() };
            if ok(&exact) {
                out.push(name.clone());
                continue;
            }
            let want = name.to_lowercase();
            let mut hits: Vec<String> = std::fs::read_dir(&here)
                .ok()?
                .flatten()
                .filter(|e| lower(&e.file_name()) == want && ok(&e.path()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            hits.sort();
            out.push(hits.into_iter().next()?);
        }
        (!out.is_empty()).then_some(out)
    }

    fn named(&self, name: &str) -> Option<Vec<Path>> {
        Some(
            self.index()
                .get(&name.to_lowercase())
                .cloned()
                .unwrap_or_default(),
        )
    }

    fn read(&self, path: &[String]) -> Option<Vec<u8>> {
        std::fs::read(self.on_disk(path)).ok()
    }

    fn size(&self, path: &[String]) -> Option<u64> {
        std::fs::metadata(self.on_disk(path)).ok().map(|m| m.len())
    }
}

/// What the plugin's host offers below the opened file's folder (WORKING-NOTES
/// "Assemblies"): paths with `/`, relative to that folder, no `..`.
pub trait Source {
    /// The path as the folder spells it: itself when it exists, else the one file of that
    /// folder whose name matches ignoring case; folder names must match exactly.
    fn resolve(&self, path: &str) -> Option<String>;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// The size in bytes of the file at `path`, as the folder spells it.
    fn size(&self, path: &str) -> Option<u64>;
    /// The bytes that may still be read ([`Folder::left`]).
    fn left(&self) -> Option<u64> {
        None
    }
}

/// The plugin's reach: only below `top` (the opened assembly's folder, a path of the same
/// base as the other folders), only a known path, no listing.
pub struct PluginReach<S: Source> {
    pub source: S,
    pub top: Path,
}

impl<S: Source> PluginReach<S> {
    fn inside<'a>(&self, path: &'a [String]) -> Option<&'a [String]> {
        let rest = path.strip_prefix(self.top.as_slice())?;
        (!rest.is_empty() && rest.iter().all(|n| !n.is_empty() && n != ".." && n != "."))
            .then_some(rest)
    }
}

impl<S: Source> Folder for PluginReach<S> {
    fn resolve(&self, path: &[String]) -> Option<Path> {
        let rest = self.inside(path)?;
        let spelled = self.source.resolve(&rest.join("/"))?;
        let mut out = self.top.clone();
        out.extend(spelled.split('/').map(str::to_string));
        Some(out)
    }

    fn named(&self, _: &str) -> Option<Vec<Path>> {
        None
    }

    fn read(&self, path: &[String]) -> Option<Vec<u8>> {
        self.source.read(&self.inside(path)?.join("/"))
    }

    fn size(&self, path: &[String]) -> Option<u64> {
        self.source.size(&self.inside(path)?.join("/"))
    }

    fn bounded(&self) -> bool {
        true
    }

    fn reaches(&self, path: &[String]) -> bool {
        self.inside(path).is_some()
    }

    fn left(&self) -> Option<u64> {
        self.source.left()
    }
}

/// The host's rule over a folder on disk, for the command line's `--reach plugin`: folder
/// names exact, the file name's case ignored when one file of that folder matches, no links.
pub struct DiskSource {
    pub dir: PathBuf,
}

impl Source for DiskSource {
    fn resolve(&self, path: &str) -> Option<String> {
        // As the host: a path it would refuse is never found (see `plain_path`).
        if !plain_path(path) {
            return None;
        }
        let names: Vec<&str> = path.split('/').collect();
        let (file, folders) = names.split_last()?;
        let mut here = self.dir.clone();
        for f in folders {
            here.push(f);
            let meta = std::fs::symlink_metadata(&here).ok()?;
            if !meta.is_dir() {
                return None;
            }
        }
        let plain = |p: &FsPath| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
        if plain(&here.join(file)) {
            return Some(path.to_string());
        }
        let want = file.to_lowercase();
        let hits: Vec<String> = std::fs::read_dir(&here)
            .ok()?
            .flatten()
            .filter(|e| lower(&e.file_name()) == want && plain(&e.path()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        match hits.as_slice() {
            [one] => {
                let mut out: Vec<&str> = folders.to_vec();
                out.push(one);
                Some(out.join("/"))
            }
            _ => None,
        }
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.resolve(path).filter(|p| p == path)?;
        std::fs::read(self.dir.join(path)).ok()
    }

    fn size(&self, path: &str) -> Option<u64> {
        self.resolve(path).filter(|p| p == path)?;
        std::fs::metadata(self.dir.join(path)).ok().map(|m| m.len())
    }
}

/// The calls the plugin's host offers for the files below the opened file's folder (its
/// `source` interface; WORKING-NOTES "Assemblies"). A call the host refuses (a path with
/// `..`, an absolute one, a link) and a `read` of a file that is not there end the whole
/// import, whatever the plugin does with the error: [`HostSource`] never makes one.
pub trait HostFiles {
    /// The path as the folder spells it, none when there is no such file. `""`: the opened file.
    fn resolve(&self, path: &str) -> Result<Option<String>, String>;
    /// The size of the file, none when there is no such file.
    fn size(&self, path: &str) -> Result<Option<u64>, String>;
    /// At most `len` bytes (1 to [`HOST_CHUNK`]) at `offset`; empty at the end of the file.
    fn read(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String>;
}

/// The most bytes one `read` of the host gives.
pub const HOST_CHUNK: u32 = 1 << 20;
/// The most bytes the host lets one import read from all files together (1 GiB; a read
/// past it ends the import), less a margin.
pub const HOST_READ_LIMIT: u64 = (1 << 30) - (16 << 20);

/// Whether `path` is one the host takes: names with `/` between them, none empty, `.` or
/// `..`, none that starts with a dot (the host refuses `.5 inch bearing.ipt` as "not a plain
/// path inside the folder", and that ends the import), none with a character a Windows file
/// name cannot have (Inventor's files come from there; `\` and `:` would make another path
/// of it on Windows).
pub fn plain_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('/').all(|name| {
            !name.is_empty()
                && !name.starts_with('.')
                && !name.chars().any(|c| {
                    c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
        })
}

/// The plugin's [`Source`] over its host's calls: a path that is not plain is never asked,
/// a file is read only after the host has told its size (so it is there), the opened file
/// is read as `""`, and nothing is read past the host's limit for one import. What could
/// not be asked or read is kept in words ([`HostSource::trouble`]).
pub struct HostSource<H: HostFiles> {
    pub host: H,
    /// The opened file's name and size.
    opened: String,
    opened_size: u64,
    limit: u64,
    read: std::cell::Cell<u64>,
    trouble: std::cell::RefCell<Vec<String>>,
}

impl<H: HostFiles> HostSource<H> {
    pub fn new(host: H, opened: &str, opened_size: u64) -> HostSource<H> {
        HostSource {
            host,
            opened: opened.to_string(),
            opened_size,
            limit: HOST_READ_LIMIT,
            read: std::cell::Cell::new(0),
            trouble: Default::default(),
        }
    }

    /// As [`HostSource::new`] with another limit for all files together (tests).
    pub fn with_limit(mut self, limit: u64) -> HostSource<H> {
        self.limit = limit;
        self
    }

    /// The bytes read so far.
    pub fn bytes_read(&self) -> u64 {
        self.read.get()
    }

    /// What the host refused or could not give, each once.
    pub fn trouble(&self) -> Vec<String> {
        self.trouble.borrow().clone()
    }

    fn said(&self, what: String) {
        let mut all = self.trouble.borrow_mut();
        if !all.contains(&what) && all.len() < 20 {
            all.push(what);
        }
    }
}

impl<H: HostFiles> Source for HostSource<H> {
    fn resolve(&self, path: &str) -> Option<String> {
        if path == self.opened {
            return Some(path.to_string());
        }
        if !plain_path(path) {
            return None;
        }
        match self.host.resolve(path) {
            Ok(spelled) => spelled.filter(|p| plain_path(p)),
            Err(e) => {
                self.said(format!("{path}: {e}"));
                None
            }
        }
    }

    fn size(&self, path: &str) -> Option<u64> {
        if path == self.opened {
            return Some(self.opened_size);
        }
        if !plain_path(path) {
            return None;
        }
        match self.host.size(path) {
            Ok(size) => size,
            Err(e) => {
                self.said(format!("{path}: {e}"));
                None
            }
        }
    }

    fn left(&self) -> Option<u64> {
        Some(self.limit.saturating_sub(self.read.get()))
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        // the size first: the host answers none for a file that is not there, and reading
        // one would end the import
        let size = self.size(path)?;
        if self.read.get().saturating_add(size) > self.limit {
            self.said(format!("{path}: not read, the import would read more than the {} MB SolidCraft lets a plugin read", self.limit >> 20));
            return None;
        }
        let at = if path == self.opened { "" } else { path };
        let mut data = Vec::with_capacity(size.min(256 << 20) as usize);
        while (data.len() as u64) < size {
            let want = (size - data.len() as u64).min(HOST_CHUNK as u64) as u32;
            match self.host.read(at, data.len() as u64, want) {
                Ok(chunk) if chunk.is_empty() => break,
                Ok(chunk) => data.extend_from_slice(&chunk),
                Err(e) => {
                    self.read.set(self.read.get() + data.len() as u64);
                    self.said(format!("{path}: {e}"));
                    return None;
                }
            }
        }
        self.read.set(self.read.get() + data.len() as u64);
        Some(data)
    }
}

/// The project root for an assembly at `file` on disk (docs/inventor/MAPPING.md "Assemblies: finding
/// the files"): `top` when given (the folder the user names); else the nearest folder at or
/// above the assembly's that holds a project file (`.ipj`); else the assembly's own folder.
/// `top` wins over a project file below it: on the corpus a project file's folder leaves out
/// 102 references that lie beside it in the same set (libraries, Content Center folders).
pub fn project_root(file: &FsPath, top: Option<&FsPath>) -> PathBuf {
    if let Some(t) = top {
        return t.to_path_buf();
    }
    let folder = file.parent().map(FsPath::to_path_buf).unwrap_or_default();
    let mut dir = Some(folder.as_path());
    while let Some(d) = dir {
        let has_ipj = std::fs::read_dir(d)
            .map(|es| {
                es.flatten()
                    .any(|e| lower(&e.file_name()).ends_with(".ipj") && e.path().is_file())
            })
            .unwrap_or(false);
        if has_ipj {
            return d.to_path_buf();
        }
        dir = d.parent();
    }
    folder
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::tests::{entry, file, ufrxdoc};
    use std::collections::BTreeMap;

    /// A stand-in folder: files by path (`a/b.ipt`), spelled as given.
    #[derive(Default)]
    struct Files(BTreeMap<String, Vec<u8>>);

    fn names(p: &str) -> Path {
        p.split('/').map(str::to_string).collect()
    }

    impl Files {
        fn add(&mut self, path: &str, data: Vec<u8>) {
            self.0.insert(path.to_string(), data);
        }
    }

    /// The project reach over the stand-in: case ignored everywhere, may list.
    impl Folder for Files {
        fn resolve(&self, path: &[String]) -> Option<Path> {
            let want = path.join("/").to_lowercase();
            self.0
                .keys()
                .find(|k| k.to_lowercase() == want)
                .map(|k| names(k))
        }
        fn named(&self, name: &str) -> Option<Vec<Path>> {
            let want = name.to_lowercase();
            Some(
                self.0
                    .keys()
                    .filter(|k| k.rsplit('/').next().unwrap().to_lowercase() == want)
                    .map(|k| names(k))
                    .collect(),
            )
        }
        fn read(&self, path: &[String]) -> Option<Vec<u8>> {
            self.0.get(&path.join("/")).cloned()
        }
    }

    /// The host's rule over the stand-in, below `dir`.
    struct Host<'a>(&'a Files, String);

    impl Source for Host<'_> {
        fn resolve(&self, path: &str) -> Option<String> {
            assert!(
                !path.split('/').any(|n| n == ".."),
                "the host refuses {path}"
            );
            let full = format!("{}{path}", self.1);
            if self.0 .0.contains_key(&full) {
                return Some(path.to_string());
            }
            let (folder, file) = full.rsplit_once('/').unwrap_or(("", &full));
            let hits: Vec<&String> = self
                .0
                 .0
                .keys()
                .filter(|k| {
                    k.rsplit_once('/').map_or("", |(f, _)| f) == folder
                        && k.rsplit('/').next().unwrap().to_lowercase() == file.to_lowercase()
                })
                .collect();
            match hits.as_slice() {
                [one] => Some(one[self.1.len()..].to_string()),
                _ => None,
            }
        }
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            self.0 .0.get(&format!("{}{path}", self.1)).cloned()
        }
        fn size(&self, path: &str) -> Option<u64> {
            self.0
                 .0
                .get(&format!("{}{path}", self.1))
                .map(|d| d.len() as u64)
        }
    }

    fn part(internal: u8) -> Vec<u8> {
        file(2022, &ufrxdoc(2022, internal, "C:\\W\\p.ipt", &[], 0), &[])
    }

    /// A project: `proj/asm/top.iam` refers to `asm/lid.ipt` (beside), `parts/screw.ipt`
    /// (a sibling folder), `asm/sub/inner.iam` (below; it refers to `asm/lid.ipt` and back
    /// to `top.iam`), `gone.ipt` (nowhere), `nut.ipt` (moved below), `pin.ipt` (two files,
    /// one the document), `washer.ipt` (two files, neither the document).
    fn project() -> Files {
        let mut f = Files::default();
        let top = ufrxdoc(
            2022,
            1,
            "C:\\W\\proj\\asm\\top.iam",
            &[
                entry("C:\\W\\proj\\asm\\Lid.ipt", 10),
                entry("C:\\W\\proj\\parts\\screw.ipt", 11),
                entry("C:\\W\\proj\\asm\\sub\\inner.iam", 12),
                entry("C:\\W\\proj\\asm\\gone.ipt", 13),
                entry("C:\\W\\proj\\asm\\nut.ipt", 14),
                entry("D:\\lib\\pin.ipt", 15),
                entry("D:\\lib\\washer.ipt", 16),
            ],
            0,
        );
        f.add("proj/asm/top.iam", file(2022, &top, &[]));
        f.add("proj/asm/lid.ipt", part(10));
        f.add("proj/parts/screw.ipt", part(11));
        let inner = ufrxdoc(
            2022,
            12,
            "C:\\W\\proj\\asm\\sub\\inner.iam",
            &[
                entry("C:\\W\\proj\\asm\\lid.ipt", 10),
                entry("C:\\W\\proj\\asm\\top.iam", 1),
            ],
            0,
        );
        f.add("proj/asm/sub/inner.iam", file(2022, &inner, &[]));
        f.add("proj/asm/moved/nut.ipt", part(14));
        f.add("proj/asm/a/pin.ipt", part(99));
        f.add("proj/lib/pin.ipt", part(15));
        f.add("proj/asm/a/washer.ipt", part(98));
        f.add("proj/lib/washer.ipt", part(97));
        f
    }

    fn outcomes(r: &Report) -> Vec<(String, String)> {
        r.assemblies[0]
            .outcomes
            .iter()
            .map(|o| {
                let at = match o {
                    Outcome::Found { path, how } => format!("{} {}", path.join("/"), how.text()),
                    Outcome::Ambiguous { chosen, .. } => chosen.join("/"),
                    Outcome::NotReachable { path, below } => {
                        format!("{} below={below}", path.join("/"))
                    }
                    Outcome::Outside { stored } => format!("stored {stored}"),
                    Outcome::Missing { tried } => format!(
                        "tried {}",
                        tried
                            .iter()
                            .map(|t| t.join("/"))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                };
                (o.name().to_string(), at)
            })
            .collect()
    }

    #[test]
    fn project_reach() {
        let f = project();
        let r = find(&names("proj/asm/top.iam"), &f, None);
        let got = outcomes(&r);
        let want = [
            ("found", "proj/asm/lid.ipt by stored path"),
            ("found", "proj/parts/screw.ipt by stored path"),
            ("found", "proj/asm/sub/inner.iam by stored path"),
            ("missing", "tried proj/asm/gone.ipt"),
            ("found", "proj/asm/moved/nut.ipt by name"),
            (
                "found",
                "proj/lib/pin.ipt by internal name among 2 files of that name",
            ),
            ("ambiguous", "proj/asm/a/washer.ipt"),
        ];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        // the sub-assembly is listed once, its reference back to the top is a cycle
        assert_eq!(r.assemblies.len(), 2);
        assert_eq!(r.assemblies[0].follows[2], Some(1));
        assert_eq!(r.assemblies[1].cycle, [false, true]);
        let t = totals(&r);
        assert_eq!(
            (t.references, t.found, t.ambiguous, t.missing, t.cycles),
            (9, 7, 1, 1, 1)
        );
        assert!(!t.complete());
        let doc = r.assemblies[0].document.as_ref().unwrap();
        let (code, text) = loss(&doc.references[3], &r.assemblies[0].outcomes[3]).unwrap();
        assert_eq!(code, "part-not-found");
        assert!(text.contains("gone.ipt"), "{text}");
        assert_eq!(
            loss(&doc.references[6], &r.assemblies[0].outcomes[6])
                .unwrap()
                .0,
            "part-ambiguous"
        );
    }

    #[test]
    fn plugin_reach_against_a_stand_in() {
        let f = project();
        let reach = PluginReach {
            source: Host(&f, "proj/asm/".into()),
            top: names("proj/asm"),
        };
        let r = find(&names("proj/asm/top.iam"), &reach, Some(&f));
        let got = outcomes(&r);
        let want = [
            ("found", "proj/asm/lid.ipt by stored path"),
            ("not reachable", "proj/parts/screw.ipt below=false"),
            ("found", "proj/asm/sub/inner.iam by stored path"),
            ("missing", "tried proj/asm/gone.ipt"),
            ("not reachable", "proj/asm/moved/nut.ipt below=true"),
            ("not reachable", "proj/lib/pin.ipt below=false"),
            ("not reachable", "proj/asm/a/washer.ipt below=true"),
        ];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        // the sub-assembly's reference up to asm/lid.ipt stays below the folder: found
        assert_eq!(
            r.assemblies[1].outcomes[0],
            Outcome::Found {
                path: names("proj/asm/lid.ipt"),
                how: How::StoredPath
            }
        );
        let doc = r.assemblies[0].document.as_ref().unwrap();
        assert_eq!(
            loss(&doc.references[1], &r.assemblies[0].outcomes[1])
                .unwrap()
                .0,
            "part-not-reachable"
        );
        // a file not found says nothing of dots; one whose name starts with a dot says the
        // plugin cannot read such a file (the host refuses the name, so it is never asked)
        let (code, text) = loss(&doc.references[3], &r.assemblies[0].outcomes[3]).unwrap();
        assert_eq!(code, "part-not-found");
        assert!(!text.contains("starts with a dot"), "{text}");
        let mut dotted = doc.references[3].clone();
        dotted.file_name = ".5 inch bearing.ipt".into();
        let (code, text) = loss(&dotted, &r.assemblies[0].outcomes[3]).unwrap();
        assert_eq!(code, "part-not-found");
        assert!(
            text.contains("cannot read a file whose name starts with a dot"),
            "{text}"
        );
    }

    #[test]
    fn plugin_reach_folders_exact_file_names_any_case() {
        let mut f = Files::default();
        let top = ufrxdoc(
            2022,
            1,
            "C:\\W\\top.iam",
            &[
                entry("C:\\W\\Sub\\A.IPT", 2),
                entry("C:\\W\\sub\\b.ipt", 3),
                entry("C:\\Other\\c.ipt", 4),
            ],
            0,
        );
        f.add("top.iam", file(2022, &top, &[]));
        f.add("sub/a.ipt", part(2));
        f.add("sub/b.ipt", part(3));
        f.add("c.ipt", part(4));
        let reach = PluginReach {
            source: Host(&f, String::new()),
            top: Vec::new(),
        };
        let r = find(&names("top.iam"), &reach, None);
        let got: Vec<_> = outcomes(&r).into_iter().map(|(a, _)| a).collect();
        // `Sub` is not `sub`: not found; `b.ipt` found; `c.ipt` lies above its stored folder, but beside
        assert_eq!(got, ["missing", "found", "found"]);
        assert_eq!(
            r.assemblies[0].outcomes[2],
            Outcome::Found {
                path: names("c.ipt"),
                how: How::Beside
            }
        );
    }

    #[test]
    fn documents_inside_and_unreadable_sub_assemblies() {
        let mut f = Files::default();
        let top = ufrxdoc(
            2022,
            1,
            "C:\\W\\top.iam",
            &[
                entry("**C:\\W\\top.iam*LocalDocs*xK*in.ipt", 2),
                entry("**C:\\W\\top.iam*LocalDocs*xGone*out.ipt", 3),
                entry("C:\\W\\bad.iam", 4),
            ],
            0,
        );
        f.add("top.iam", file(2022, &top, &[("LocalDocs/xK", b"x")]));
        f.add("bad.iam", b"not an assembly".to_vec());
        let r = find(&names("top.iam"), &f, None);
        let got: Vec<_> = outcomes(&r).into_iter().map(|(a, _)| a).collect();
        assert_eq!(got, ["found", "missing", "found"]);
        assert!(r.assemblies[1]
            .document
            .as_ref()
            .unwrap_err()
            .contains("compound file"));
        let t = totals(&r);
        assert_eq!((t.unread, t.complete()), (1, false));
    }

    /// The plugin's host as SolidCraft behaves (WORKING-NOTES "Assemblies"), over the
    /// stand-in files below `dir`: a call it would refuse, and a read of a file that is not
    /// there, would end the import, so they panic here. It remembers what it was asked.
    struct StrictHost<'a> {
        files: &'a Files,
        dir: String,
        asked: std::cell::RefCell<Vec<String>>,
    }

    impl<'a> StrictHost<'a> {
        fn new(files: &'a Files, dir: &str) -> Self {
            StrictHost {
                files,
                dir: dir.to_string(),
                asked: Default::default(),
            }
        }

        fn at(&self, call: &str, path: &str) -> String {
            self.asked.borrow_mut().push(format!("{call} {path}"));
            assert!(
                path.is_empty()
                    || !path.starts_with('/')
                        && path
                            .split('/')
                            .all(|n| !n.is_empty() && n != ".." && n != "." && !n.contains('\\')),
                "the host refuses {path:?} and ends the import"
            );
            format!(
                "{}{}",
                self.dir,
                if path.is_empty() { "top.iam" } else { path }
            )
        }
    }

    impl HostFiles for StrictHost<'_> {
        fn resolve(&self, path: &str) -> Result<Option<String>, String> {
            let full = self.at("resolve", path);
            Ok(Host(self.files, String::new())
                .resolve(&full)
                .map(|p| p[self.dir.len()..].to_string()))
        }
        fn size(&self, path: &str) -> Result<Option<u64>, String> {
            let full = self.at("size", path);
            Ok(self.files.0.get(&full).map(|d| d.len() as u64))
        }
        fn read(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
            let full = self.at("read", path);
            assert!(
                (1..=HOST_CHUNK).contains(&len),
                "a chunk is 1 byte to 1 MiB"
            );
            let data =
                self.files.0.get(&full).unwrap_or_else(|| {
                    panic!("reading {path:?}, which is not there, ends the import")
                });
            let from = (offset as usize).min(data.len());
            Ok(data[from..(from + len as usize).min(data.len())].to_vec())
        }
    }

    #[test]
    fn the_plugins_source_asks_the_host_only_what_it_answers() {
        let f = project();
        let host = StrictHost::new(&f, "proj/asm/");
        let source = HostSource::new(host, "top.iam", f.0["proj/asm/top.iam"].len() as u64);
        // a path that leaves the folder, an absolute one, one with a backslash or a drive: never asked
        for bad in [
            "../parts/screw.ipt",
            "sub/../lid.ipt",
            "/etc/passwd",
            "./lid.ipt",
            "sub//inner.iam",
            "C:/W/lid.ipt",
            "sub\\inner.iam",
            "",
            ".5 inch bearing.ipt",
            "sub/.188Spacer.ipt",
            ".hidden/lid.ipt",
        ] {
            assert_eq!(source.resolve(bad), None, "{bad}");
            assert_eq!(source.size(bad), None, "{bad}");
            assert_eq!(source.read(bad), None, "{bad}");
        }
        assert!(
            source.host.asked.borrow().is_empty(),
            "{:?}",
            source.host.asked.borrow()
        );
        // a file that is not there: its size is asked, it is never read
        assert_eq!(source.read("gone.ipt"), None);
        assert_eq!(*source.host.asked.borrow(), ["size gone.ipt"]);
        // the case rule: the file's name in any case, as the folder spells it; folders exact
        assert_eq!(source.resolve("LID.IPT"), Some("lid.ipt".to_string()));
        assert_eq!(source.resolve("Sub/inner.iam"), None);
        assert_eq!(
            source.resolve("sub/INNER.iam"),
            Some("sub/inner.iam".to_string())
        );
        // read under the spelling the folder does not have: not there for `size`, not read
        assert_eq!(source.read("LID.IPT"), None);
        assert_eq!(
            source.read("lid.ipt").as_deref(),
            f.0.get("proj/asm/lid.ipt").map(Vec::as_slice)
        );
        // the opened file is read as "", without a question
        source.host.asked.borrow_mut().clear();
        assert_eq!(source.resolve("top.iam"), Some("top.iam".to_string()));
        assert_eq!(
            source.read("top.iam").as_deref(),
            f.0.get("proj/asm/top.iam").map(Vec::as_slice)
        );
        assert!(
            source
                .host
                .asked
                .borrow()
                .iter()
                .all(|call| call == "read "),
            "{:?}",
            source.host.asked.borrow()
        );
        assert!(source.trouble().is_empty());
    }

    #[test]
    fn the_plugin_finds_and_reads_each_file_once() {
        let f = project();
        let top = f.0["proj/asm/top.iam"].len() as u64;
        let reach = PluginReach {
            source: HostSource::new(StrictHost::new(&f, "proj/asm/"), "top.iam", top),
            top: Vec::new(),
        };
        let mut read = Vec::new();
        let r = find_with(&names("top.iam"), &reach, None, &mut |data| {
            read.push(data.map(<[u8]>::len))
        });
        let got = outcomes(&r);
        let want = [
            ("found", "lid.ipt by stored path"),
            ("outside", "stored ../parts/screw.ipt"),
            ("found", "sub/inner.iam by stored path"),
            ("missing", "tried gone.ipt"),
            ("missing", "tried nut.ipt"),
            ("outside", "stored D:\\lib\\pin.ipt"),
            ("outside", "stored D:\\lib\\washer.ipt"),
        ];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        // both assemblies were handed to the reader of the occurrences, in the report's order
        assert_eq!(
            read,
            [
                Some(top as usize),
                Some(f.0["proj/asm/sub/inner.iam"].len())
            ]
        );
        // no file is read twice, none that is not there, and no path above the folder is asked
        let asked = reach.source.host.asked.borrow().clone();
        let reads: Vec<&String> = asked.iter().filter(|c| c.starts_with("read ")).collect();
        assert_eq!(reads, ["read ", "read sub/inner.iam"]);
        assert!(asked.iter().all(|c| !c.contains("..")), "{asked:?}");
        let doc = r.assemblies[0].document.as_ref().unwrap();
        let (code, text) = loss(&doc.references[1], &r.assemblies[0].outcomes[1]).unwrap();
        assert_eq!(code, "part-not-reachable");
        assert_eq!(text, "part screw.ipt: the assembly keeps it at ../parts/screw.ipt, outside the folder of the opened assembly, which is all the plugin may read. Open the assembly from a folder that contains its parts, or import it with the command line or the batch script");
        let t = totals(&r);
        assert_eq!((t.found, t.missing, t.outside), (4, 5, 3));
    }

    #[test]
    fn the_plugins_source_stops_before_the_hosts_read_limit() {
        let mut f = Files::default();
        f.add("top.iam", vec![1; 100]);
        f.add("a.ipt", vec![2; 300]);
        f.add("b.ipt", vec![3; 700]);
        let source = HostSource::new(StrictHost::new(&f, ""), "top.iam", 100).with_limit(1000);
        assert_eq!(source.read("top.iam").map(|d| d.len()), Some(100));
        assert_eq!(source.read("b.ipt").map(|d| d.len()), Some(700));
        // 300 more would pass the limit: not read, and said
        assert_eq!(source.read("a.ipt"), None);
        assert_eq!(source.bytes_read(), 800);
        assert!(
            source.trouble()[0].starts_with("a.ipt: not read, the import would read more than"),
            "{:?}",
            source.trouble()
        );
        assert!(!source.host.asked.borrow().iter().any(|c| c == "read a.ipt"));
    }

    #[test]
    fn joining_and_distance() {
        let n = |s: &str| names(s);
        assert_eq!(join(&n("a/b"), &n("../c/d.ipt")), Some(n("a/c/d.ipt")));
        assert_eq!(join(&n("a"), &n("../../d.ipt")), None);
        assert_eq!(distance(&n("a/b"), &n("a/b/x.ipt")), 0);
        assert_eq!(distance(&n("a/b"), &n("a/c/x.ipt")), 2);
    }
}
