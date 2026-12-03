//! A Fusion file written as a SolidCraft design of its exact solids
//! (`fusion_core::import`, docs/fusion/MAPPING.md "Writing a design"): `autodesk2sc FILE.f3d
//! -o DIR [--no-run | --check-only]`.

use std::time::Instant;

use fusion_core::import;
use inventor_core::oracle::{self, Measure};
use serde_json::{json, Value};

use crate::{asked, eval_once, pretty, rebuild_once, Args, Emit};

/// The file a body's STEP is measured from.
const ALONE: &str = "body.alone.step";

/// What SolidCraft measures of the STEP text `step` alone: its reply as text and the seconds
/// it took, or its error, kept with `--cache`.
fn alone(args: &Args, step: &str) -> Result<(Value, f64), String> {
    let folder = &args.outdir;
    let answer = asked(args.cache.as_deref(), folder, "eval timed", step.as_bytes(), || {
        if let Err(e) = std::fs::write(folder.join(ALONE), step) {
            return (json!({ "error": format!("{ALONE}: {e}") }), false);
        }
        let started = Instant::now();
        let (reply, ran) = eval_once(folder, ALONE);
        let seconds = started.elapsed().as_secs_f64();
        let _ = std::fs::remove_file(folder.join(ALONE));
        match reply {
            Ok(reply) => (json!({ "reply": reply, "seconds": seconds }), ran),
            Err(e) => (json!({ "error": e.replace(ALONE, "the body's STEP") }), ran),
        }
    });
    match answer["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => {
            let reply = serde_json::from_str(answer["reply"].as_str().unwrap_or(""))
                .map_err(|e| e.to_string())?;
            Ok((reply, answer["seconds"].as_f64().unwrap_or(0.0)))
        }
    }
}

/// Whether SolidCraft reads the body as it was written (`reply`: its measure of the STEP
/// alone): what the check compares of each of its bodies (the report's `alone`), or why not
/// (`measure::unusable`, and a body it gives no volume for).
fn confirmed(reply: &Value, solids: usize, faces: usize, seconds: f64) -> Result<Value, String> {
    let Some(measure) = Measure::from_reply(reply) else {
        return Err("SolidCraft finds no body in the stored solid".into());
    };
    let why = oracle::unusable(&measure, solids, faces);
    if !why.is_empty() {
        return Err(why.join("; "));
    }
    let mut bodies = Vec::new();
    for b in reply["bodies"].as_array().into_iter().flatten() {
        if !b["volume_mm3"].is_number() {
            let error = b["error"].as_str().unwrap_or("not closed or not consistently oriented");
            return Err(format!("SolidCraft measures no volume of the stored solid: {error}"));
        }
        bodies.push(json!({
            "name": b["name"], "volume": b["volume_mm3"], "area": b["area_mm2"],
            "center": b["center_of_mass"],
            "bbox": match b["bbox"].is_object() {
                true => json!([b["bbox"]["min"], b["bbox"]["max"]]),
                false => Value::Null,
            },
            "error": b["error"],
        }));
    }
    Ok(json!({ "bodies": bodies, "seconds": (seconds * 100.0).round() / 100.0 }))
}

/// Writes the design of the Fusion file: `NAME.document.json`, each body's STEP beside it
/// and `NAME.report.json`. Unless `--no-run`, SolidCraft measures each body's STEP alone
/// first and a body it does not read as written is left out and named; unless `--no-run` or
/// `--check-only` the design is then opened and saved as `NAME.sc`.
pub fn design(args: &Args) -> Result<u8, String> {
    let shown = args.part.display();
    let name = args
        .part
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let data = std::fs::read(&args.part).map_err(|e| format!("{shown}: cannot be read ({e})"))?;
    let started = Instant::now();
    let mut read = import::read(&data, &name).map_err(|e| format!("{shown}: {e}"))?;
    drop(data);
    let read_s = started.elapsed().as_secs_f64();
    std::fs::create_dir_all(&args.outdir).map_err(|e| format!("{}: {e}", args.outdir.display()))?;
    let started = Instant::now();
    if !args.no_run {
        for k in 0..read.bodies.len() {
            let body = &read.bodies[k];
            let answer = alone(args, &body.step)
                .map_err(|e| format!("SolidCraft cannot measure the stored solid: {e}"))
                .and_then(|(reply, seconds)| confirmed(&reply, body.solids, body.faces, seconds));
            match answer {
                Ok(alone) => read.bodies[k].alone = Some(alone),
                Err(why) => read.leave_out(k, &why),
            }
        }
    }
    let confirm_s = started.elapsed().as_secs_f64();
    let import::Imported { json, mut report } = read.write();
    let input = format!("{name}.document.json");
    for feature in json["features"].as_array().into_iter().flatten() {
        if let (Some(file), Some(step)) = (feature["file"].as_str(), feature["step"].as_str()) {
            std::fs::write(args.outdir.join(file), step).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    let bytes = pretty(&json);
    drop(json);
    std::fs::write(args.outdir.join(&input), &bytes).map_err(|e| format!("{input}: {e}"))?;
    report["route"] = json!("command line");
    report["document"] = json!({ "file": input, "bytes": bytes.len() });
    if let (Some(over), Some(losses)) = (import::over_open_limit(bytes.len()), report["loss"].as_array_mut()) {
        losses.push(over.json());
    }
    report["read_s"] = json!(read_s);
    report["check"] = match args.no_run {
        true => json!({ "outcome": "not asked", "why": "--no-run: SolidCraft was not asked whether it reads each body as written" }),
        false => json!({ "outcome": "bodies measured alone", "seconds": confirm_s }),
    };
    drop(bytes);
    let totals = report["totals"].clone();
    if !(args.no_run || args.check_only) && totals["bodies"].as_u64().unwrap_or(0) > 0 {
        let design = format!("{name}.sc");
        let (answer, _) = rebuild_once(&args.outdir, &input, &design, Emit::Document);
        let bodies = answer["reply"]
            .as_str()
            .and_then(|r| serde_json::from_str::<Value>(r).ok())
            .and_then(|r| Measure::from_reply(&r))
            .map(|m| m.bodies);
        report["rebuild"] = json!({ "ok": answer["ok"], "message": answer["message"], "design": design, "bodies": bodies });
    }
    let file = args.outdir.join(format!("{name}.report.json"));
    std::fs::write(&file, pretty(&report)).map_err(|e| format!("{}: {e}", file.display()))?;
    println!(
        "{name}: {} components, {} of {} occurrences placed, {} bodies in {} places, {} bodies that are no solids left out",
        totals["components"], totals["placed"], totals["occurrences"], totals["bodies"],
        totals["bodies_placed"], totals["not_solids"],
    );
    for loss in report["loss"].as_array().into_iter().flatten() {
        println!(
            "{} {}: {} ({})",
            loss["severity"].as_str().unwrap_or_default(),
            loss["code"].as_str().unwrap_or_default(),
            loss["count"],
            loss["message"].as_str().unwrap_or_default()
        );
    }
    for (why, count) in ["bodies_refused", "bodies_not_confirmed"]
        .iter()
        .flat_map(|k| totals[k].as_object().into_iter().flatten())
    {
        println!("{count} bodies left out: {why}");
    }
    if let Some(rebuild) = report.get("rebuild") {
        match rebuild["ok"] == true {
            true => println!("{name}.sc: {} bodies", rebuild["bodies"]),
            false => return Err(format!("{name}: SolidCraft did not open the design ({})", rebuild["message"].as_str().unwrap_or_default())),
        }
    }
    Ok(0)
}
