//! Autodesk Fusion designs (`.f3d`, `.f3z`), written from docs/fusion/FORMAT.md and
//! docs/fusion/MAPPING.md. Read so far: the archive ([`zip`]), the designs in it
//! ([`designs`]), a design's solid blobs ([`solid_blobs`]), which of them hold its bodies
//! ([`design_blobs`]) and their closed bodies ([`solid_of`]) with the reader Inventor's
//! stored solid shares (`autodesk_core::brep`). Nothing is imported yet ([`NOT_YET`]).

pub mod check;
pub mod zip;

use autodesk_core::brep::{self, Blocked, Solid};
use autodesk_core::System;

pub const SYSTEM: System = System::Fusion;

/// What the user is told when a Fusion file is given.
pub const NOT_YET: &str = "Fusion files (.f3d, .f3z) are not imported yet";

/// Why a file was not imported.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The importer does not read this yet.
    Unsupported(String),
    /// The file is not what its name says, or is damaged.
    Unreadable(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(message) | Error::Unreadable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

/// A solid blob of a design: the member's name without its folders, its first folder,
/// whether it is one with a history behind its model (`.smbh`), and its bytes.
pub struct Blob {
    pub name: String,
    pub folder: String,
    pub history: bool,
    pub data: Vec<u8>,
}

/// How deep designs are looked for inside designs.
const NESTED: usize = 4;

/// The designs in the file `data`, each with its name and bytes: the file itself when it
/// holds none (a `.f3d`), else its `.f3d` members and theirs (a `.f3z`), named by their path
/// of members.
pub fn designs(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let mut out = Vec::new();
    nested(data, "", NESTED, &mut out)?;
    if out.is_empty() {
        out.push((String::new(), data.to_vec()));
    }
    Ok(out)
}

fn nested(
    data: &[u8],
    path: &str,
    depth: usize,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Error> {
    for member in zip::members(data).map_err(Error::Unreadable)? {
        if !member.name.to_ascii_lowercase().ends_with(".f3d") {
            continue;
        }
        let name = format!("{path}{}", member.name);
        if depth == 0 {
            return Err(Error::Unreadable(format!(
                "{name}: designs nested too deep"
            )));
        }
        let inner = zip::read(data, &member).map_err(Error::Unreadable)?;
        let before = out.len();
        nested(&inner, &format!("{name}/"), depth - 1, out)?;
        if out.len() == before {
            out.push((name, inner));
        }
    }
    Ok(())
}

/// The blobs of `blobs` that hold the design's bodies: those with a history when the design
/// has any (the current model of each), else all of them (docs/fusion/FORMAT.md "The
/// solids").
pub fn design_blobs(blobs: &[Blob]) -> Vec<&Blob> {
    let history = blobs.iter().any(|b| b.history);
    blobs.iter().filter(|b| b.history == history).collect()
}

/// The solid blobs of the design in `data` (`.smb`, `.smbh`), in the archive's order.
pub fn solid_blobs(data: &[u8]) -> Result<Vec<Blob>, Error> {
    let unreadable = |why: String| Error::Unreadable(why);
    let mut out = Vec::new();
    for member in zip::members(data).map_err(unreadable)? {
        let history = member.name.ends_with(".smbh");
        if !history && !member.name.ends_with(".smb") {
            continue;
        }
        let name = member.name.rsplit('/').next().unwrap_or(&member.name);
        out.push(Blob {
            name: name.to_string(),
            folder: member
                .name
                .split('/')
                .next()
                .unwrap_or_default()
                .to_string(),
            history,
            data: zip::read(data, &member).map_err(unreadable)?,
        });
    }
    Ok(out)
}

/// The bodies of the current model of the solid blob `blob` that are solids, as one model with lengths in mm, and
/// for each body that is none its record number and why (a body that is not closed: a sketch, a
/// surface; a face the reader does not carry over). `Err` when the blob cannot be read at
/// all or none of its bodies is a solid.
pub fn solid_of(blob: &Blob) -> Result<(Solid, Vec<(usize, Blocked)>), Blocked> {
    // the integers of a blob are 8 bytes wide or, as in Inventor, 4: its first text says
    let stream = match brep::is_wide(&blob.data) {
        true => std::borrow::Cow::Owned(brep::narrowed(&blob.data)?),
        false => std::borrow::Cow::Borrowed(&blob.data[..]),
    };
    let parsed = match blob.history {
        true => brep::Parsed::of_history_blob(&stream)?,
        false => brep::Parsed::of_model(&stream)?,
    };
    let mut solids = Vec::new();
    let mut others = Vec::new();
    for body in brep::body_records(&parsed) {
        match brep::read_bodies(&parsed, &stream, &[body]) {
            Ok(_) => solids.push(body),
            Err(why) => others.push((body, why)),
        }
    }
    if solids.is_empty() {
        return Err(Blocked::one(brep::NO_SOLID));
    }
    Ok((brep::read_bodies(&parsed, &stream, &solids)?, others))
}

/// A Fusion design as read from its file. Empty until the format is decoded.
#[derive(Debug)]
pub enum Design {}

/// Reads the design in `data`.
pub fn import(_data: &[u8]) -> Result<Design, Error> {
    Err(Error::Unsupported(NOT_YET.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(name: &str) -> Blob {
        Blob {
            name: name.to_string(),
            folder: String::new(),
            history: name.ends_with(".smbh"),
            data: Vec::new(),
        }
    }

    #[test]
    fn the_blobs_with_a_history_are_the_design_when_it_has_any() {
        let names = |blobs: &[Blob]| -> Vec<String> {
            design_blobs(blobs).iter().map(|b| b.name.clone()).collect()
        };
        assert_eq!(
            names(&[blob("a.smb"), blob("b.smbh"), blob("c.smbh")]),
            ["b.smbh", "c.smbh"]
        );
        assert_eq!(names(&[blob("a.smb"), blob("b.smb")]), ["a.smb", "b.smb"]);
        assert!(names(&[]).is_empty());
    }

    #[test]
    fn a_fusion_file_is_refused_by_name() {
        assert_eq!(import(b"").unwrap_err().to_string(), NOT_YET);
        assert!(!SYSTEM.imports());
    }
}
