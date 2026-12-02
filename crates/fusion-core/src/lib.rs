//! Autodesk Fusion designs (`.f3d`, `.f3z`). Nothing of the format is decoded yet: the facts
//! go into docs/fusion/FORMAT.md first, from sample files, and the code here is written from
//! that file and docs/fusion/MAPPING.md.

use autodesk_core::System;

pub const SYSTEM: System = System::Fusion;

/// What the user is told when a Fusion file is given.
pub const NOT_YET: &str = "Fusion files (.f3d, .f3z) are not imported yet";

/// Why a file was not imported.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The importer does not read this yet.
    Unsupported(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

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
