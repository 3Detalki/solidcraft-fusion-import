//! Read-only inspection of Fusion entity-tracking names in a local BREP blob.
use autodesk_core::brep;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: inspect_tracked_brep FILE.smbh")?;
    let original = std::fs::read(path)?;
    let data = if brep::is_wide(&original) { brep::narrowed(&original).map_err(|e| e.to_string())? } else { original };
    let parsed = brep::Parsed::of_history_blob(&data).map_err(|e| e.to_string())?;
    if let Some(id) = std::env::args().nth(2) {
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
