//! Read-only inspection of Fusion entity-tracking names in a local BREP blob.
use autodesk_core::brep;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: inspect_tracked_brep FILE.smbh")?;
    let original = std::fs::read(path)?;
    let data = if brep::is_wide(&original) { brep::narrowed(&original).map_err(|e| e.to_string())? } else { original };
    let parsed = brep::Parsed::of_history_blob(&data).map_err(|e| e.to_string())?;
    if let Some(id) = std::env::args().nth(2) {
        if id=="face" {
            let key=std::env::args().nth(3).ok_or("face requires body key and alias JSON file")?.parse()?;
            let names:serde_json::Value=serde_json::from_slice(&std::fs::read(std::env::args().nth(4).ok_or("alias JSON file missing")?)?)?;
            let names:Vec<_>=names.as_array().ok_or("aliases must be an array")?.iter().map(|n|Ok(brep::FusionFaceName {
                key:n["key"].as_str().ok_or("name key missing")?.to_string(),
                makers:n["makers"].as_array().ok_or("makers missing")?.iter().map(|v|v.as_u64().and_then(|v|u32::try_from(v).ok()).ok_or("invalid maker")).collect::<Result<_,_>>()?,
                instance:n["instance"].as_u64().and_then(|v|u32::try_from(v).ok()).ok_or("invalid instance")?,
            })).collect::<Result<_,&str>>()?;
            let face=brep::read_fusion_named_face(&parsed,&data,key,&names).map_err(|e|e.to_string())?;
            println!("{face:?}");return Ok(());
        }
        if id=="sides" {
            println!("{:?}",brep::read_fusion_edge_sides(&parsed,&data,std::env::args().nth(3).ok_or("selection id")?.parse()?).map_err(|e|e.to_string())?);return Ok(());
        }
        let selection = brep::read_fusion_selection(&parsed, &data, id.parse()?).map_err(|e| e.to_string())?;
        println!("{selection:?}");
        return Ok(());
    }
    let named = brep::named(&parsed, &data);
    let faces: Vec<_> = named.faces.iter().map(|f| json!({"names": f.names,
        "surface": format!("{:?}", f.surface), "edges": f.edges})).collect();
    println!("{}", json!({"faces": faces, "edges": named.edges.len()}));
    Ok(())
}
