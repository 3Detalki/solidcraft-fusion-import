//! A Fusion file written as a SolidCraft design of its exact solids
//! (`fusion_core::import`, docs/fusion/MAPPING.md "Writing a design"): `autodesk2sc FILE.f3d
//! -o DIR [--no-run | --check-only]`; and as the plugin does it (`--as-plugin`,
//! `fusion_core::selfcheck`, "The plugin's loop").

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use fusion_core::import;
use fusion_core::selfcheck::{self, Route};
use inventor_core::oracle::Measure;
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

/// Whether SolidCraft reads the body as it was written (`selfcheck::confirmed`), with the
/// seconds its measure took.
fn confirmed(reply: &Value, solids: usize, faces: usize, seconds: f64) -> Result<Value, String> {
    let mut alone = selfcheck::confirmed(reply, solids, faces)?;
    alone["seconds"] = json!((seconds * 100.0).round() / 100.0);
    Ok(alone)
}

/// `solidcraft-cli` as the check's host on the command line, in place of the plugin's
/// `evaluate`: the design of the bodies is written into `folder` and opened once.
struct CliHost<'a> {
    folder: &'a Path,
    cache: Option<&'a Path>,
    seconds: f64,
}

/// The file the bodies' design is staged in.
const STAGED: &str = "bodies.check.json";

/// The features and the bodies of the design `input` in `folder`, as the plugin asks them.
fn look_once(folder: &Path, input: &str) -> (Value, bool) {
    let (script, out) = (format!("{input}.look.json"), format!("{input}.look.out.json"));
    let commands = json!([
        { "command": "document.inspect", "params": { "bodies": false, "sketches": false } },
        { "command": "inspect.measure", "params": {} },
    ]);
    if let Err(e) = std::fs::write(folder.join(&script), commands.to_string()) {
        return (json!({ "error": format!("{script}: {e}") }), false);
    }
    let _ = std::fs::remove_file(folder.join(&out));
    let run = crate::output(Command::new(crate::CLI).current_dir(folder).args([
        "run",
        &script,
        "--in",
        input,
        "--results",
        "--json-out",
        &out,
        "--quiet",
    ]));
    let replies = std::fs::read(folder.join(&out))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let _ = std::fs::remove_file(folder.join(&script));
    let _ = std::fs::remove_file(folder.join(&out));
    let run = match run {
        Ok(run) => run,
        Err(e) => return (json!({ "error": format!("{}: {e}", crate::CLI) }), false),
    };
    let ran = run.status.code().is_some();
    match replies {
        Some(Value::Array(mut r)) if r.len() == 2 && r[0].get("timeline").is_some() => (
            json!({ "reply": selfcheck::inspection_reply(r[0].take(), r[1].take()) }),
            ran,
        ),
        _ => (json!({ "error": crate::failure(&run.stderr, &run.stdout) }), ran),
    }
}

impl selfcheck::Host for CliHost<'_> {
    fn edges(&mut self,document:&Value,body:&str)->Result<Value,String> {
        let input=self.folder.join("fusion-edge-prefix.document.json");
        let script=self.folder.join("fusion-edge-query.json");
        let output=self.folder.join("fusion-edge-query.out.json");
        std::fs::write(&input,document.to_string()).map_err(|e|e.to_string())?;
        std::fs::write(&script,json!([
            {"command":"document.inspect","params":{"bodies":false,"sketches":false}},
            {"command":"model.edges","params":{"body":body}},
            {"command":"model.faces","params":{"body":body}}
        ]).to_string()).map_err(|e|e.to_string())?;
        let started=Instant::now();let _=std::fs::remove_file(&output);
        let result=crate::output(Command::new(crate::CLI).arg("run").arg(&script).arg("--in").arg(&input)
            .arg("--results").arg("--quiet").arg("--json-out").arg(&output));
        self.seconds+=started.elapsed().as_secs_f64();
        let reply=std::fs::read(&output).ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok());
        for file in [&input,&script,&output] {let _=std::fs::remove_file(file);}
        let run=result.map_err(|e|e.to_string())?;
        let reply=reply.filter(|r|r[1]["edges"].is_array()).ok_or_else(||crate::failure(&run.stderr,&run.stdout))?;
        Ok(json!({"edges":reply[1]["edges"],"faces":reply[2]["faces"],"timeline":reply[0]["timeline"],"parameters":reply[0]["params"]}))
    }

    fn look(
        &mut self,
        design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
    ) -> Result<Value, String> {
        let mut bytes = Vec::new();
        design(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(self.folder.join(STAGED), &bytes).map_err(|e| format!("{STAGED}: {e}"))?;
        let folder = self.folder;
        let started = Instant::now();
        let mut answer = asked(self.cache, folder, "fusion bodies look", &bytes, || {
            look_once(folder, STAGED)
        });
        self.seconds += started.elapsed().as_secs_f64();
        let _ = std::fs::remove_file(folder.join(STAGED));
        match answer["error"].as_str() {
            Some(e) => Err(e.to_string()),
            None => Ok(answer["reply"].take()),
        }
    }
}

/// `--as-plugin`: the file imported as the plugin does it (`fusion_core::selfcheck::import`
/// with `solidcraft-cli` in place of `evaluate`). Written: `NAME.document.json`, each body's STEP, `NAME.report.json` and the
/// loss report the user would see as `NAME.plugin.json`.
pub fn as_plugin(args: &Args) -> Result<u8, String> {
    let shown = args.part.display();
    let name = args
        .part
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let data = std::fs::read(&args.part).map_err(|e| format!("{shown}: cannot be read ({e})"))?;
    std::fs::create_dir_all(&args.outdir).map_err(|e| format!("{}: {e}", args.outdir.display()))?;
    let mut host = CliHost {
        folder: &args.outdir,
        cache: args.cache.as_deref(),
        seconds: 0.0,
    };
    let started = Instant::now();
    let given = selfcheck::import(
        data,
        &name,
        Route {
            host: Some(&mut host),
            off: "",
            progress: &mut |_, _| true,
            colors: false,
            keep_history: args.keep_history,
        },
    )
    .map_err(|e| format!("{shown}: {e}"))?;
    let seconds = started.elapsed().as_secs_f64();
    let selfcheck::Given { json, mut report, told, .. } = given;
    let input = format!("{name}.document.json");
    for feature in json["features"].as_array().into_iter().flatten() {
        if let (Some(file), Some(step)) = (feature["file"].as_str(), feature["step"].as_str()) {
            std::fs::write(args.outdir.join(file), step).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    let bytes = pretty(&json);
    drop(json);
    std::fs::write(args.outdir.join(&input), &bytes).map_err(|e| format!("{input}: {e}"))?;
    report["route"] = json!("plugin");
    report["document"] = json!({ "file": input, "bytes": bytes.len() });
    report["check"]["seconds"] = json!(host.seconds);
    report["read_s"] = json!(seconds - host.seconds);
    for (file, value) in [("report", &report), ("plugin", &told)] {
        let file = args.outdir.join(format!("{name}.{file}.json"));
        std::fs::write(&file, pretty(value)).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    println!("{name}: {}", told["summary"].as_str().unwrap_or_default());
    for item in told["items"].as_array().into_iter().flatten() {
        println!(
            "{} {}: {} ({})",
            item["severity"].as_str().unwrap_or_default(),
            item["code"].as_str().unwrap_or_default(),
            item["subject"].as_str().unwrap_or_default(),
            item["message"].as_str().unwrap_or_default()
        );
    }
    Ok(0)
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
    let import::Imported { json, mut report, histories, .. } = read.write();
    let input = format!("{name}.document.json");
    for feature in json["features"].as_array().into_iter().flatten() {
        if let (Some(file), Some(step)) = (feature["file"].as_str(), feature["step"].as_str()) {
            std::fs::write(args.outdir.join(file), step).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    // the design as its history, when SolidCraft builds exactly the stored solids from it
    let mut host = CliHost {
        folder: &args.outdir,
        cache: args.cache.as_deref(),
        seconds: 0.0,
    };
    let host: Option<&mut dyn selfcheck::Host> = if args.no_run { None } else { Some(&mut host) };
    let keep = args.keep_history;
    let selfcheck::Historied { report: about, document } = selfcheck::history(histories, &json, host, keep);
    report["history"] = about;
    let mut opened = input.clone();
    if let Some(document) = document {
        opened = format!("{name}.history.json");
        std::fs::write(args.outdir.join(&opened), pretty(&document)).map_err(|e| format!("{opened}: {e}"))?;
        report["history"]["document"] = json!(opened);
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
        let (answer, _) = rebuild_once(&args.outdir, &opened, &design, Emit::Document);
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
        "{name}: {} components, {} of {} occurrences placed, {} bodies in {} places ({} solids), {} bodies that are no solids left out",
        totals["components"], totals["placed"], totals["occurrences"], totals["bodies"],
        totals["bodies_placed"], totals["solids_placed"], totals["not_solids"],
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
    let about = &report["history"];
    match about["outcome"].as_str() {
        Some("history") => println!(
            "feature history ({} sketches, {} extrudes, {} parameters): {}",
            about["sketches"], about["extrudes"], about["params"],
            about["message"].as_str().unwrap_or("it gives exactly the stored solids")
        ),
        Some("partly") => println!(
            "feature history of {} components ({} sketches, {} extrudes, {} parameters), exact solids of {} (the first, {}: {})",
            about["components_history"], about["sketches"], about["extrudes"], about["params"], about["components_solids"],
            about["reason"].as_str().unwrap_or_default(), about["message"].as_str().unwrap_or_default()
        ),
        _ => println!("exact solids, no feature history ({}): {}", about["reason"].as_str().unwrap_or_default(), about["message"].as_str().unwrap_or_default()),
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
