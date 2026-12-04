//! `autodesk2sc ASSEMBLY.iam --features [--check]`: the features made in an assembly as JSON
//! (docs/inventor/MAPPING.md "Assemblies: features of the assembly"). A reader's output: nothing is
//! written into a design. With `--check` every body the assembly stores in its solid segment
//! is written as STEP into the output folder, for measuring.

use inventor_core::assembly_features::{self, Features};
use serde_json::{json, Value};

use crate::{pretty, Args};

/// What the reader gives, as JSON.
pub fn listed(f: &Features) -> Value {
    let features: Vec<Value> = f
        .features
        .iter()
        .map(|x| {
            json!({ "name": x.name(), "kind": x.kind.word(), "number": x.number, "renamed": x.renamed.is_some(), "group": x.group.word(),
                    "effect": x.kind.effect(), "flags": format!("{:#x}", x.flags), "sketches": x.sketches, "participants": x.participants })
        })
        .collect();
    let reference: Vec<Value> = f
        .reference
        .iter()
        .map(|r| {
            let mut v = json!({ "what": r.what, "name": r.name });
            match &r.work {
                Some(Ok(w)) => {
                    use assembly_features::WorkGeometry as G;
                    v["geometry_mm"] = match w.geometry {
                        G::Plane {
                            origin,
                            x_dir,
                            y_dir,
                        } => json!({ "origin": origin, "x_dir": x_dir, "y_dir": y_dir }),
                        G::Axis { point, direction } => {
                            json!({ "point": point, "direction": direction })
                        }
                        G::Point(p) => json!({ "point": p }),
                    };
                    v["shown"] = json!(w.shown);
                    if w.by_kind {
                        v["hidden_by"] = json!("object visibility of its kind");
                    }
                }
                Some(Err(why)) => v["not_read"] = json!(why),
                None => {}
            }
            v
        })
        .collect();
    let changed: Vec<Value> = f
        .changed
        .iter()
        .map(|c| json!({ "path": c.path, "body_index": c.index }))
        .collect();
    let unread: Vec<Value> = f
        .unread
        .iter()
        .map(|(n, t, why)| json!({ "node": n, "type": t, "why": why }))
        .collect();
    json!({ "weldment": f.weldment, "features": features, "reference": reference, "changed": changed, "unread": unread })
}

pub fn features(args: &Args) -> Result<u8, String> {
    let name = args
        .part
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let data = std::fs::read(&args.part).map_err(|e| format!("{}: {e}", args.part.display()))?;
    let read = assembly_features::read(&data)?;
    let mut out = listed(&read);
    out["assembly"] = json!(args
        .part
        .file_name()
        .map(|s| s.to_string_lossy().into_owned()));
    let stored = assembly_features::stored(&data)?;
    if args.check {
        std::fs::create_dir_all(&args.outdir)
            .map_err(|e| format!("{}: {e}", args.outdir.display()))?;
    }
    let mut bodies = Vec::new();
    for b in &stored {
        let of = read.changed.iter().find(|c| c.index == b.index);
        let mut v =
            json!({ "body_index": b.index, "kind": b.kind, "occurrence": of.map(|c| &c.path) });
        match &b.solid {
            Ok(solid) => {
                v["solids"] = json!(solid.solids.len());
                v["faces"] = json!(solid.solids.iter().map(Vec::len).sum::<usize>());
                v["vertex_box_mm"] = json!(solid.vertex_box());
                if args.check {
                    let file = format!("{name}.stored-{}.step", b.index);
                    std::fs::write(
                        args.outdir.join(&file),
                        inventor_core::step::write(solid, &format!("stored-{}", b.index)),
                    )
                    .map_err(|e| format!("{file}: {e}"))?;
                    v["step"] = json!(file);
                }
            }
            Err(why) => v["blocked"] = json!(why),
        }
        bodies.push(v);
    }
    out["stored"] = Value::Array(bodies);
    println!("{}", String::from_utf8_lossy(&pretty(&out)));
    Ok(0)
}
