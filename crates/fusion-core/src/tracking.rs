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
    bodies:BTreeMap<(u64,u64),(String,u64)>,
    stored: BTreeMap<String, Result<Stored, String>>,
    final_bodies:BTreeMap<(u64,u64),Result<brep::Solid,String>>,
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
        let mut bodies=BTreeMap::new();
        for component in &structure.components {
            for blob in component.body_blobs().filter(|b|b.history) {
                for &(key,object) in &blob.bodies {
                    if bodies.insert((component.id,object),(blob.name.clone(),key)).is_some() {
                        return Err("ambiguous source body identity in history blobs".into());
                    }
                }
            }
        }
        Ok(Self { source, members, components,bodies, stored: BTreeMap::new(),final_bodies:BTreeMap::new() })
    }

    pub fn final_body(&mut self,component:u64,body:u64)->Result<brep::Solid,String> {
        if let Some(solid)=self.final_bodies.get(&(component,body)){return solid.clone();}
        let (name,key)=self.bodies.get(&(component,body)).cloned().ok_or("source body is not in the current catalogue")?;
        if !self.stored.contains_key(&name){let stored=self.load(&name);self.stored.insert(name.clone(),stored);}
        let stored=self.stored.get(&name).unwrap().as_ref().map_err(Clone::clone)?;
        let records:Vec<_>=brep::body_identifiers(&stored.parsed,&stored.bytes).into_iter()
            .filter_map(|(record,id)|id.filter(|&id|i64::from(id)==key as i64).map(|_|record)).collect();
        let solid=if records.len()==1 {brep::read_bodies(&stored.parsed,&stored.bytes,&records).map_err(|e|e.to_string())}
            else {Err("source final body is missing or ambiguous".into())};
        self.final_bodies.insert((component,body),solid.clone());solid
    }

    pub fn named_face(&mut self,component:u64,body:u64,names:&[brep::FusionFaceName])->Result<brep::Solid,String> {
        let (name,key)=self.bodies.get(&(component,body)).cloned().ok_or("selected face's source body is not in the current catalogue")?;
        if !self.stored.contains_key(&name) {
            let stored=self.load(&name);self.stored.insert(name.clone(),stored);
        }
        let stored=self.stored.get(&name).ok_or("source history cache unavailable")?.as_ref().map_err(Clone::clone)?;
        brep::read_fusion_named_face(&stored.parsed,&stored.bytes,key,names).map_err(|e|e.to_string())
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

    pub fn edge_sides(&mut self,component:u64,id:u64)->Result<[brep::FusionEdgeSide;2],String> {
        let id=u32::try_from(id).map_err(|_|"selection id exceeds BREP marker range")?;
        let names=self.components.get(&component).ok_or("source selection component not found")?.clone();
        let mut found=Vec::new();
        for name in names {
            if !self.stored.contains_key(&name) {let stored=self.load(&name);self.stored.insert(name.clone(),stored);}
            let stored=self.stored.get(&name).unwrap().as_ref().map_err(Clone::clone)?;
            match brep::read_fusion_edge_sides(&stored.parsed,&stored.bytes,id) {
                Ok(sides)=>found.push(sides),
                Err(why) if why.reasons==["Fusion input selection marker missing"]=>{},
                Err(why)=>return Err(why.to_string()),
            }
        }
        match found.len() {1=>Ok(found.remove(0)),0=>Err("Fusion input selection marker missing".into()),
            _=>Err("Fusion input selection marker ambiguous across history blobs".into())}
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
        match found.len() {
            0 => Err("Fusion input selection marker missing".into()),
            1 => Ok(found.remove(0)),
            _ => Err("Fusion input selection marker ambiguous across history blobs".into()),
        }
    }
}
