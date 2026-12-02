//! The solid stored in an Inventor part: the shared reader of the stream
//! (`autodesk_core::brep`) with what only Inventor has, the nodes of `PmBRepSegment` that
//! hold the stream and say which of its bodies are the part's solids.

pub use autodesk_core::brep::*;

use crate::layouts;

/// Type of the node of `PmBRepSegment` that holds the solid.
pub const SOLID_NODE: &str = "f645595c";
/// Type of the nodes of `PmBRepSegment` that say what each body is.
pub const BODY_NODE: &str = "cc0f7521";

/// The identifier in the stored solid of the solid body that the design segment knows by
/// `index` (the `index` of its body node there), from the nodes of type [`BODY_NODE`] given
/// as their bytes; `None` when the part has no such solid body.
pub fn solid_id_of<'a>(descriptors: impl Iterator<Item = &'a [u8]>, index: u32) -> Option<i32> {
    descriptors
        .filter_map(layouts::body_descriptor)
        .find(|&(i, kind, id)| i == index && kind == layouts::BODY_KIND_SOLID && id != -1)
        .map(|(_, _, id)| id)
}

/// The identifiers of the part's solid bodies, from the nodes of type [`BODY_NODE`] given as
/// their bytes.
pub fn solid_ids<'a>(descriptors: impl Iterator<Item = &'a [u8]>) -> Result<Vec<i32>, Blocked> {
    let mut ids = Vec::new();
    for d in descriptors {
        let Some((_, kind, id)) = layouts::body_descriptor(d) else {
            return Err(Blocked::one("malformed body descriptor"));
        };
        if kind == layouts::BODY_KIND_SOLID && id != -1 {
            ids.push(id);
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod descriptor_tests {
    use super::*;

    #[test]
    fn solid_ids_come_from_kind_zero() {
        let node = |kind: u8, id: i32| {
            let mut d = vec![0u8; 23];
            d[10] = kind;
            d[15..19].copy_from_slice(&id.to_le_bytes());
            d
        };
        let all = [node(0, 463), node(3, 464), node(0, -1)];
        assert_eq!(solid_ids(all.iter().map(Vec::as_slice)).unwrap(), [463]);
        assert!(solid_ids([&[0u8; 5][..]].into_iter()).is_err());
        // releases 2008 to 2010: 27 bytes, everything from the index on four bytes later
        let old = |index: u32, kind: u8, id: i32| {
            let mut d = vec![0u8; 27];
            d[10..14].copy_from_slice(&index.to_le_bytes());
            d[14] = kind;
            d[19..23].copy_from_slice(&id.to_le_bytes());
            d
        };
        let all = [old(2, 0, 1993), old(295, 3, 6980)];
        assert_eq!(solid_ids(all.iter().map(Vec::as_slice)).unwrap(), [1993]);
        assert_eq!(solid_id_of(all.iter().map(Vec::as_slice), 2), Some(1993));
        assert_eq!(solid_id_of(all.iter().map(Vec::as_slice), 295), None);
    }
}
