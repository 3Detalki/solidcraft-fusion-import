//! Inspect candidate component histories without rebuilding a large assembly.
use fusion_core::{history, structure};
use serde_json::json;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: history_inventory FILE.f3d [OUT]")?;
    let out = PathBuf::from(std::env::args().nth(2).unwrap_or_else(|| "out/history-candidates".into()));
    std::fs::create_dir_all(&out)?;
    let data = std::fs::read(path)?;
    std::fs::write(out.join("source-history.json"), serde_json::to_vec(&history::source_archive(&data).map_err(|e| e.message)?)?)?;
    let structure = structure::of_design(&data)?;
    let ids: Vec<u64> = structure.components.iter().map(|c| c.id).collect();
    let histories = history::of_components(&data, &ids);
    let rows: Vec<_> = structure.components.iter().map(|c| {
        match histories.get(&c.id) {
            Some(Ok(h)) => {
                let written = autodesk_core::design::write(autodesk_core::design::Tree {
                    components: vec![autodesk_core::design::Component {
                        name: c.name.clone().unwrap_or_default(), solids: Vec::new(),
                    }], occurrences: Vec::new(),
                });
                let component = written.component_ids.first().copied().flatten().unwrap_or(1);
                let mut document = written.json;
                document["params"] = json!(h.params);
                document["features"] = json!(h.written(100, component));
                let file = out.join(format!("{}.document.json", c.id));
                let result = std::fs::write(&file, document.to_string());
                json!({"id": c.id, "name": c.name, "status": "candidate",
                    "features": h.features.len(), "sketches": h.sketches(), "params": h.params.len(),
                    "stored_body_motions": c.body_blobs().flat_map(|b| b.bodies.iter()).filter_map(|(_, id)| {
                        let box_ = structure.boxes.get(id)?;
                        Some(json!({"body": id, "motion": box_.motion}))
                    }).collect::<Vec<_>>(),
                    "document": file, "write_error": result.err().map(|e| e.to_string())})
            }
            Some(Err(why)) => json!({"id": c.id, "name": c.name, "status": "unsupported", "code": why.code, "reason": why.message}),
            None => json!({"id": c.id, "name": c.name, "status": "unread"}),
        }
    }).collect();
    let report = json!({"components": rows});
    std::fs::write(out.join("inventory.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("{} candidate histories; inventory in {}", report["components"].as_array().into_iter().flatten().filter(|r| r["status"] == "candidate").count(), out.display());
    Ok(())
}
