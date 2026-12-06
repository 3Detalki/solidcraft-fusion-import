//! Input topology looked up by source selection id in a component's history blob.
//! Historical solids are never returned as current assembly bodies.
use std::collections::BTreeMap;

use autodesk_core::brep::{self, TrackedSelection};

use crate::{structure, BlobMember};

struct Stored {
    bytes: Vec<u8>,
    parsed: brep::Parsed,
}

pub(crate) struct Inputs<'a> {
    source: &'a [u8],
    members: BTreeMap<String, BlobMember>,
    components: BTreeMap<u64, Vec<String>>,
    stored: BTreeMap<String, Result<Stored, String>>,
}

impl<'a> Inputs<'a> {
    pub fn new(source: &'a [u8]) -> Result<Self, String> {
        let structure = structure::of_design(source).map_err(|e| e.to_string())?;
        let mut members = BTreeMap::new();
        for member in crate::blob_members(source).map_err(|e| e.to_string())? {
            if member.history && member.folder == structure.folder {
                if members.insert(member.name.clone(), member).is_some() {
                    return Err("ambiguous Fusion history blob name".into());
                }
            }
        }
        let components = structure.components.iter().map(|component| {
            (component.id, component.body_blobs().filter(|b| b.history).map(|b| b.name.clone()).collect())
        }).collect();
        Ok(Self { source, members, components, stored: BTreeMap::new() })
    }

    fn load(&self, name: &str) -> Result<Stored, String> {
        let member = self.members.get(name).ok_or("source history blob not found")?;
        let blob = member.read(self.source).map_err(|e| e.to_string())?;
        let bytes = if brep::is_wide(&blob.data) {
            brep::narrowed(&blob.data).map_err(|e| e.to_string())?
        } else { blob.data };
        let parsed = brep::Parsed::of_history_blob(&bytes).map_err(|e| e.to_string())?;
        Ok(Stored { bytes, parsed })
    }

    pub fn selection(&mut self, component: u64, id: u64) -> Result<TrackedSelection, String> {
        let id = u32::try_from(id).map_err(|_| "selection id exceeds the BREP marker range")?;
        let names = self.components.get(&component).ok_or("source selection component not found")?.clone();
        let mut found = Vec::new();
        for name in names {
            if !self.stored.contains_key(&name) {
                let stored = self.load(&name);
                self.stored.insert(name.clone(), stored);
            }
            let stored = self.stored.get(&name).ok_or("source history cache unavailable")?.as_ref().map_err(Clone::clone)?;
            match brep::read_fusion_selection(&stored.parsed, &stored.bytes, id) {
                Ok(selection) => found.push(selection),
                Err(why) if why.reasons == ["Fusion input selection marker missing"] => {},
                Err(why) => return Err(why.to_string()),
            }
        }
        if found.len() == 1 { Ok(found.remove(0)) }
        else { Err("Fusion input selection marker missing or ambiguous across history blobs".into()) }
    }
}
