//! The plugin opens a Fusion file (`.f3d`, `.f3z`; docs/fusion/MAPPING.md "The plugin's
//! loop"): its exact solids, each confirmed by SolidCraft in the host (`evaluate`) before
//! the design is handed over. The work is
//! `fusion_core::selfcheck`, shared with `autodesk2sc FILE.f3d --as-plugin`; this file gives
//! it the host. A `.f3z` holds its member designs itself, so nothing is read beside the file.

use std::io::Write;

use fusion_core::selfcheck::{self, Route};
use serde_json::{json, Value};

use crate::assembly::{memory_now, Pieces};
use crate::craft::plugin::types::PluginError;
use crate::craft::plugin::{control, design, evaluate, log};
use crate::exports::craft::plugin::importer::FileInfo;
use crate::{beyond_memory, read_file, refuse, run};

/// The host's `evaluate` interface as the check's host: the bodies' design is staged in
/// pieces and opened once, its features and its bodies are asked.
struct Evaluate;

impl selfcheck::Host for Evaluate {
    fn edges(&mut self,document:&Value,body:&str)->Result<Value,String> {
        evaluate::reset();
        let mut pieces=Pieces::new(|piece|evaluate::stage(piece).map_err(|e|format!("{e:?}")));
        serde_json::to_writer(&mut pieces,document).map_err(|e|e.to_string())?;pieces.end()?;
        let inspect=run("document.inspect",r#"{"bodies":false,"sketches":false}"#)?;
        let edges=run("model.edges",&json!({"body":body}).to_string())?;
        let faces=run("model.faces",&json!({"body":body}).to_string())?;
        Ok(json!({"edges":edges["edges"],"faces":faces["faces"],"timeline":inspect["timeline"],"parameters":inspect["params"]}))
    }

    fn look(
        &mut self,
        design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
    ) -> Result<Value, String> {
        evaluate::reset();
        let mut pieces = Pieces::new(|piece| evaluate::stage(piece).map_err(|e| format!("{e:?}")));
        design(&mut pieces).map_err(|e| e.to_string())?;
        pieces.end()?;
        let features = run("document.inspect", r#"{"bodies":false,"sketches":false}"#)?;
        let measured = run("inspect.measure", "{}")?;
        Ok(selfcheck::inspection_reply(features, measured))
    }

    fn cancelled(&mut self) -> bool {
        control::cancelled()
    }
}

/// Imports the Fusion file `file` (the file SolidCraft opened): the design goes to the
/// host, the loss report is returned. `colors`: the option `status_colors`; `keep_history`:
/// the option `content` = `history`.
pub fn import(file: &FileInfo, colors: bool, keep_history: bool, require_complete: bool) -> Result<String, PluginError> {
    if let Some(why) = beyond_memory(&file.name, file.size) {
        return Err(PluginError::Unsupported(why));
    }
    let data = read_file(file.size, "Reading the file")?;
    let name = match file.name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file.name.as_str(),
    };
    let mut progress = |done: f32, what: &str| {
        control::progress(done, what);
        !control::cancelled()
    };
    let mut host = Evaluate;
    let given = selfcheck::import(
        data,
        name,
        Route {
            host: Some(&mut host),
            off: "",
            progress: &mut progress,
            colors,
            keep_history,
        },
    )
    .map_err(|e| match e {
        fusion_core::Error::Unsupported(why) => PluginError::Unsupported(why),
        fusion_core::Error::Unreadable(why) => refuse(
            "file",
            format!("{} cannot be read as a Fusion design ({why})", file.name),
        ),
        fusion_core::Error::Cancelled => PluginError::Cancelled,
    })?;
    evaluate::reset();
    enforce_complete(&given.told, require_complete)?;
    if control::cancelled() {
        return Err(PluginError::Cancelled);
    }
    let bytes = Pieces::new(|piece| design::write(piece).map_err(|e| format!("{e:?}")))
        .document(&given.json)
        .map_err(PluginError::Trap)?;
    drop(given.json);
    // the plugin's memory never shrinks: its size now is its highest
    let mut told = given.told;
    told["details"]["memory_mib"] = json!((memory_now() / 1048576.0 * 10.0).round() / 10.0);
    told["details"]["design_bytes"] = json!(bytes);
    log::log(
        log::Level::Info,
        &format!(
            "Fusion design: {bytes} bytes of design, {} designs staged to check; {}",
            given.checked.staged,
            told["summary"].as_str().unwrap_or("")
        ),
    );
    control::progress(1.0, "Done");
    Ok(told.to_string())
}

/// Strict geometry policy is checked before publishing a single byte to the host.
fn enforce_complete(report: &Value, strict: bool) -> Result<(), PluginError> {
    if strict {
        let missing = report["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["severity"] == "dropped")
            .filter_map(|i| i["code"].as_str())
            .filter(|code| *code != "exact-solids" && !code.starts_with("parameter") && !code.starts_with("sketch-")
                && !code.starts_with("history-") && !code.starts_with("timeline-"))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(PluginError::Unsupported(format!(
                "Импорт остановлен: часть геометрии или структуры не перенесена ({}). Отключите «Остановить при потере геометрии», чтобы открыть частичный результат с отчётом.", missing.join(", ")
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_import_refuses_missing_geometry_but_accepts_reference_parameters() {
        let report = json!({"items": [
            {"severity": "degraded", "code": "reference-user-parameters"},
            {"severity": "dropped", "code": "parameter-unit"},
            {"severity": "dropped", "code": "exact-solids"}
        ]});
        assert!(enforce_complete(&report, true).is_ok());
        let report = json!({"items": [{"severity": "dropped", "code": "body-not-confirmed"}]});
        assert!(enforce_complete(&report, true).is_err());
        assert!(enforce_complete(&report, false).is_ok());
    }
}
