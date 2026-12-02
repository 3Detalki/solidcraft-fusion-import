//! Autodesk Fusion designs (`.f3d`, `.f3z`), written from docs/fusion/FORMAT.md and
//! docs/fusion/MAPPING.md. Read so far: the archive ([`zip`]) and the solid blobs in it
//! ([`solid_blobs`], [`solid_of`]) with the reader Inventor's stored solid shares
//! (`autodesk_core::brep`). Which of a blob's bodies are the design is not known, so nothing
//! is imported yet ([`NOT_YET`]).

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

/// A solid blob of a design: the member's name without its folders, whether it is one with
/// a history behind its model (`.smbh`), and its bytes.
pub struct Blob {
    pub name: String,
    pub history: bool,
    pub data: Vec<u8>,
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
            history,
            data: zip::read(data, &member).map_err(unreadable)?,
        });
    }
    Ok(out)
}

/// The bodies of the solid blob `blob` that are solids, as one model with lengths in mm, and
/// for each body that is none its record number and why (a body that is not closed: a sketch, a
/// surface; a face the reader does not carry over). `Err` when the blob cannot be read at
/// all or none of its bodies is a solid.
pub fn solid_of(blob: &[u8]) -> Result<(Solid, Vec<(usize, Blocked)>), Blocked> {
    // the integers of a blob are 8 bytes wide or, as in Inventor, 4: its first text says
    let stream = match brep::is_wide(blob) {
        true => std::borrow::Cow::Owned(brep::narrowed(blob)?),
        false => std::borrow::Cow::Borrowed(blob),
    };
    let parsed = brep::Parsed::of_model(&stream)?;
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

    #[test]
    fn a_fusion_file_is_refused_by_name() {
        assert_eq!(import(b"").unwrap_err().to_string(), NOT_YET);
        assert!(!SYSTEM.imports());
    }
}
