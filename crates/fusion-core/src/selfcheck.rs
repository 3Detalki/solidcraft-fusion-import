//! The plugin's route for a Fusion file (docs/fusion/MAPPING.md "The plugin's loop"), the
//! same code in `autodesk2sc FILE.f3d --as-plugin`: the file is read
//! ([`crate::import::read_file`]), SolidCraft is asked once for every body whether
//! it reads it as it was written ([`check`]: the bodies staged together in designs of their
//! own, each under a name of its own), a body it does not confirm is left out and named,
//! and the design and the loss report are written ([`import`]).

use std::collections::BTreeMap;
use std::io::Write;

use autodesk_core::design;
use autodesk_core::measure::{self, Measure};
use autodesk_core::step;
use serde_json::{json, Value};

use crate::history::{Feature, History, Refusal};
use crate::import::{self, Read};
use crate::{status_colors, Error};

/// SolidCraft as the check asks it (the plugin: the host's `evaluate`; the command line:
/// `solidcraft-cli`).
pub trait Host {
    /// Opens the design that `design` writes and gives `{"timeline": [...], "parameters": [...], "bodies":
    /// [...]}`: the features of `document.inspect {"bodies": false}` and the bodies of
    /// `inspect.measure`. `Err` when SolidCraft gives no answer.
    fn look(
        &mut self,
        design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
    ) -> Result<Value, String>;

    fn cancelled(&mut self) -> bool {
        false
    }
}

/// Whether SolidCraft reads a body as it was written (`reply`: its measure of the body's
/// STEP alone, with the import feature's warning in `timeline`): what the check of the
/// opened design compares of each of its bodies (the report's `alone`), or why not
/// (`measure::unusable`, and a body it gives no volume for).
pub fn confirmed(reply: &Value, solids: usize, faces: usize) -> Result<Value, String> {
    let Some(measured) = Measure::from_reply(reply) else {
        return Err("SolidCraft finds no body in the stored solid".into());
    };
    let why = measure::unusable(&measured, solids, faces);
    if !why.is_empty() {
        return Err(why.join("; "));
    }
    let mut bodies = Vec::new();
    for b in reply["bodies"].as_array().into_iter().flatten() {
        if !b["volume_mm3"].is_number() {
            let error = b["error"]
                .as_str()
                .unwrap_or("not closed or not consistently oriented");
            return Err(format!(
                "SolidCraft measures no volume of the stored solid: {error}"
            ));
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
    Ok(json!({ "bodies": bodies }))
}

/// How many bodies are staged in one design for a look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Batch {
    /// The most bytes of STEP text staged in one design, and the most bodies (SolidCraft's
    /// answer for them is held whole: about 700 bytes a body, several times that parsed).
    pub bytes: usize,
    pub bodies: usize,
}

impl Batch {
    /// The plugin's, and so `--as-plugin`'s: well below what SolidCraft opens as one design
    /// (`design::OPEN_LIMIT_BYTES`).
    pub const DESIGN: Batch = Batch {
        bytes: 32 << 20,
        bodies: 500,
    };
}

/// Bodies whose design, staged alone, may fail before SolidCraft has answered once: then
/// it is taken not to answer at all.
const ALONE_BEFORE_AN_ANSWER: usize = 2;

/// How the check ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// SolidCraft looked at every body that is handed over.
    Checked,
    /// No body was read: nothing to look at.
    NothingToCheck,
    /// SolidCraft was not asked or gave no answer (why): the bodies are handed over as
    /// they were read, and the report's first item says so.
    Unchecked(String),
}

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub outcome: Outcome,
    /// Designs staged, those SolidCraft did not answer included.
    pub staged: usize,
    pub bytes_staged: usize,
    pub confirmed: usize,
    pub not_confirmed: usize,
}

/// The name a body has in the design staged for the check: SolidCraft names an imported
/// body after the STEP's product, and numbers equal names, so each is staged under a name
/// no other has and found by it.
fn token(body: usize) -> String {
    format!("body-{body}")
}

/// `text` inside a JSON string.
fn escaped(out: &mut dyn Write, text: &str) -> std::io::Result<()> {
    let bytes = text.as_bytes();
    let mut from = 0;
    for (at, &b) in bytes.iter().enumerate() {
        if b >= 0x20 && b != b'"' && b != b'\\' {
            continue;
        }
        out.write_all(&bytes[from..at])?;
        match b {
            b'"' => out.write_all(b"\\\"")?,
            b'\\' => out.write_all(b"\\\\")?,
            b'\n' => out.write_all(b"\\n")?,
            b'\r' => out.write_all(b"\\r")?,
            b'\t' => out.write_all(b"\\t")?,
            _ => write!(out, "\\u{b:04x}")?,
        }
        from = at + 1;
    }
    out.write_all(&bytes[from..])
}

/// The design staged for a look: nothing but the bodies `batch` of `read`, each an import
/// feature of the design itself under its [`token`]. Written through, no text is copied.
fn staged(out: &mut dyn Write, read: &Read, batch: &[usize]) -> std::io::Result<()> {
    write!(
        out,
        r#"{{"format":"{}","name":"check","units":"mm","params":[],"features":["#,
        design::FORMAT
    )?;
    for (n, &k) in batch.iter().enumerate() {
        let body = &read.bodies[k];
        let name = token(k);
        let renamed = step::renamed(&body.step, &body.name, &name);
        // (a text that is not the writer's is staged as it is: its body is then not found
        // under the name and is not confirmed)
        let (head, rest) = renamed
            .as_ref()
            .map_or(("", body.step.as_str()), |(head, rest)| (head.as_str(), *rest));
        if n > 0 {
            out.write_all(b",")?;
        }
        write!(
            out,
            r#"{{"type":"import","id":{},"name":"{name}","file":"{name}.step","step":""#,
            k + 1
        )?;
        escaped(out, head)?;
        escaped(out, rest)?;
        out.write_all(b"\"}")?;
    }
    out.write_all(b"]}")
}

/// What SolidCraft's answer `reply` says of the body `k`: its measure alone, or why it is
/// not confirmed.
fn answer(reply: &Value, read: &Read, k: usize) -> Result<Value, String> {
    let name = token(k);
    let body = &read.bodies[k];
    let features = reply["timeline"].as_array().into_iter().flatten();
    let Some(feature) = features.into_iter().find(|f| f["name"] == name.as_str()) else {
        return Err("SolidCraft's answer does not name the body".into());
    };
    if let Some(error) = feature["error"].as_str() {
        return Err(format!(
            "SolidCraft cannot measure the stored solid: {error}"
        ));
    }
    // a body of several pieces comes as NAME, NAME (2), ...
    let numbered = format!("{name} (");
    let mut bodies: Vec<Value> = reply["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| {
            b["name"]
                .as_str()
                .is_some_and(|n| n == name || n.starts_with(&numbered))
        })
        .cloned()
        .collect();
    // under the name the design gives it
    for b in &mut bodies {
        let own = b["name"].as_str().unwrap_or_default().replacen(&name, &body.name, 1);
        b["name"] = json!(own);
    }
    let alone = json!({ "bodies": bodies, "timeline": [feature] });
    confirmed(&alone, body.solids, body.faces)
}

/// Has SolidCraft look at every body of `read` that is not left out, the smallest first,
/// several staged together (`batch`). A body it does not read as written is left out
/// ([`Read::leave_out`]), and so is one whose design it does not open while it opens
/// others. `host` none (`off`: why), no answer at all or a check the user ended: nothing
/// more is left out and the outcome says that the bodies are unchecked.
pub fn check(
    read: &mut Read,
    host: Option<&mut dyn Host>,
    off: &str,
    batch: &Batch,
) -> Checked {
    let mut out = Checked {
        outcome: Outcome::Checked,
        staged: 0,
        bytes_staged: 0,
        confirmed: 0,
        not_confirmed: 0,
    };
    let mut todo: Vec<usize> = (0..read.bodies.len())
        .filter(|&k| read.bodies[k].left_out.is_none())
        .collect();
    if todo.is_empty() {
        out.outcome = Outcome::NothingToCheck;
        return out;
    }
    let Some(host) = host else {
        out.outcome = Outcome::Unchecked(off.to_string());
        return out;
    };
    todo.sort_by_key(|&k| read.bodies[k].step.len());
    todo.reverse();
    // looks answered and failed; the designs to stage again in halves
    let (mut answered, mut failed) = (0usize, 0usize);
    let mut again: Vec<Vec<usize>> = Vec::new();
    // bodies whose design SolidCraft did not open when staged alone, and why
    let mut alone_failed: Vec<(usize, String)> = Vec::new();
    let mut last_error = String::new();
    let mut cancelled = false;
    loop {
        if host.cancelled() {
            cancelled = true;
            break;
        }
        let staging = match again.pop() {
            Some(staging) => staging,
            None => {
                let mut staging = Vec::new();
                let mut bytes = 0;
                while let Some(&k) = todo.last() {
                    let more = read.bodies[k].step.len();
                    if !staging.is_empty()
                        && (bytes + more > batch.bytes || staging.len() >= batch.bodies)
                    {
                        break;
                    }
                    bytes += more;
                    staging.push(k);
                    todo.pop();
                }
                staging
            }
        };
        if staging.is_empty() {
            break;
        }
        let bytes: usize = staging.iter().map(|&k| read.bodies[k].step.len()).sum();
        out.staged += 1;
        out.bytes_staged += bytes;
        let looked = host.look(&mut |w| staged(w, read, &staging));
        match looked {
            Ok(reply) => {
                answered += 1;
                for &k in &staging {
                    match answer(&reply, read, k) {
                        Ok(alone) => {
                            read.bodies[k].alone = Some(alone);
                            out.confirmed += 1;
                        }
                        Err(why) => {
                            read.leave_out(k, &why);
                            read.bodies[k].step = String::new();
                            out.not_confirmed += 1;
                        }
                    }
                }
            }
            Err(why) => {
                failed += 1;
                last_error = why.clone();
                match staging.len() {
                    1 => {
                        alone_failed.push((staging[0], why));
                        if answered == 0 && alone_failed.len() >= ALONE_BEFORE_AN_ANSWER {
                            break;
                        }
                    }
                    // before the first answer: its smallest body alone, to learn whether
                    // SolidCraft answers at all
                    n if answered == 0 => {
                        again.push(staging[1..n].to_vec());
                        again.push(staging[..1].to_vec());
                    }
                    n => {
                        again.push(staging[n / 2..].to_vec());
                        again.push(staging[..n / 2].to_vec());
                    }
                }
            }
        }
    }
    if answered == 0 && failed > 0 {
        // SolidCraft answers nothing: no body is known to be read otherwise
        out.outcome = Outcome::Unchecked(last_error);
        return out;
    }
    for (k, why) in alone_failed {
        read.leave_out(
            k,
            &format!("SolidCraft cannot measure the stored solid: {why}"),
        );
        read.bodies[k].step = String::new();
        out.not_confirmed += 1;
    }
    if cancelled {
        out.outcome = Outcome::Unchecked("the check was cancelled".into());
    }
    out
}

/// Whom the route asks.
pub struct Route<'a> {
    pub host: Option<&'a mut dyn Host>,
    /// Why there is no host.
    pub off: &'a str,
    /// Told how far the import is (0 to 1) and what it does; `false`: cancelled.
    pub progress: &'a mut dyn FnMut(f32, &str) -> bool,
    /// The import option `status_colors`: each component coloured by how its solids came in.
    pub colors: bool,
    /// The import option `content` = `history`: a history that was read is given although
    /// it differs from the stored solids or could not be checked.
    pub keep_history: bool,
}

/// What [`import`] gives.
pub struct Given {
    /// The design document.
    pub json: Value,
    /// The import's report ([`import::Imported::report`]) with `check`.
    pub report: Value,
    /// The loss report the user sees: `summary`, `items`, `details`.
    pub told: Value,
    pub checked: Checked,
}

/// Imports the Fusion file `data` as the plugin does: its exact solids, each confirmed by
/// SolidCraft, or its feature history when that gives exactly those solids ([`history`]). `name`: the file's name without its extension.
pub fn import(data: Vec<u8>, name: &str, route: Route) -> Result<Given, Error> {
    let Route {
        mut host,
        off,
        progress,
        colors,
        keep_history,
    } = route;
    if !progress(0.05, "Reading the design") {
        return Err(Error::Cancelled);
    }
    let mut blobs = |done: usize, of: usize| {
        progress(
            0.05 + 0.5 * done as f32 / of.max(1) as f32,
            "Reading the solids",
        )
    };
    let mut read = import::read_file(data, name, &mut blobs)?;
    if !progress(0.6, "Checking the solids") {
        return Err(Error::Cancelled);
    }
    let first: Option<&mut dyn Host> = match host.as_mut() {
        Some(h) => Some(&mut **h),
        None => None,
    };
    let checked = check(&mut read, first, off, &Batch::DESIGN);
    if !progress(0.9, "Writing the design") {
        return Err(Error::Cancelled);
    }
    let read_history = read.history.take();
    let import::Imported { mut json, mut report, components } = read.write();
    report["check"] = match &checked.outcome {
        Outcome::Checked => json!({ "outcome": "bodies confirmed" }),
        Outcome::NothingToCheck => json!({ "outcome": "nothing to check" }),
        Outcome::Unchecked(why) => json!({ "outcome": "not checked", "why": why }),
    };
    report["check"]["designs_staged"] = json!(checked.staged);
    report["check"]["bytes_staged"] = json!(checked.bytes_staged);
    if !progress(0.92, "Checking the history") {
        return Err(Error::Cancelled);
    }
    let Historied { report: about, document } = history(read_history, &json, &report, host, keep_history);
    report["history"] = about;
    if let Some(document) = document {
        json = document;
    }
    let mut told = told(&report, &checked);
    if colors {
        let looks = status_colors::looks(&components, checked.outcome == Outcome::Checked);
        status_colors::apply(&mut json, &looks);
        // the legend after the items that say what the design holds
        if let Some(items) = told["items"].as_array_mut() {
            let at = items.iter().position(|i| i["code"] == "exact-solids" || i["code"] == "history-checked").map_or(0, |k| k + 1);
            items.insert(at, status_colors::item(&looks));
        }
    }
    Ok(Given {
        json,
        report,
        told,
        checked,
    })
}

/// What [`history`] gives.
pub struct Historied {
    /// The report's `history`: `outcome` (`history`: the design is its feature history;
    /// `solids`: its exact solids, with `reason`, `what` and `message`), `checked`, what
    /// the history holds (`features`, `sketches`, `extrudes`, `params`, `loss`) and `built`
    /// (the bodies SolidCraft measured of it).
    pub report: Value,
    /// The design as its history, when that is what the design is.
    pub document: Option<Value>,
}

/// The limits of "the history gives the stored solid" (Inventor's, `oracle::Limits`):
/// volume and area relative, bounding box and centre of mass in mm.
const REL: f64 = 1e-5;
const ABS: f64 = 1e-3;

/// What differs between the stored body `want` (a report's `alone` body) and the built
/// body `got` (a body of `inspect.measure`); empty: the same.
fn differs(want: &Value, got: &Value) -> Vec<&'static str> {
    let mut out = Vec::new();
    let relative = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= REL * a.abs().max(1.0),
        _ => false,
    };
    let near = |a: &Value, b: &Value| {
        let (a, b) = (a.as_array(), b.as_array());
        a.zip(b).is_some_and(|(a, b)| {
            a.len() == 3
                && b.len() == 3
                && a.iter().zip(b).all(|(x, y)| matches!((x.as_f64(), y.as_f64()), (Some(x), Some(y)) if (x - y).abs() <= ABS))
        })
    };
    if !relative(&want["volume"], &got["volume_mm3"]) {
        out.push("volume");
    }
    if !relative(&want["area"], &got["area_mm2"]) {
        out.push("area");
    }
    if !(near(&want["bbox"][0], &got["bbox"]["min"]) && near(&want["bbox"][1], &got["bbox"]["max"])) {
        out.push("bounding box");
    }
    if !near(&want["center"], &got["center_of_mass"]) {
        out.push("centre of mass");
    }
    out
}

/// What differs between the stored bodies and the built ones, each stored body against one
/// built body of its own; empty: the history gives the stored solids.
fn compared(want: &[&Value], got: &[Value]) -> Vec<&'static str> {
    if want.len() != got.len() {
        return vec!["body count"];
    }
    let mut free: Vec<&Value> = got.iter().collect();
    let mut worst: Vec<&'static str> = Vec::new();
    for w in want {
        match free.iter().position(|g| differs(w, g).is_empty()) {
            Some(k) => {
                free.swap_remove(k);
            }
            None => {
                // what its nearest body differs in
                let nearest = free.iter().map(|g| differs(w, g)).min_by_key(Vec::len).unwrap_or_default();
                for n in nearest {
                    if !worst.contains(&n) {
                        worst.push(n);
                    }
                }
            }
        }
    }
    worst.sort_by_key(|n| ["volume", "area", "bounding box", "centre of mass"].iter().position(|x| x == n));
    worst
}

/// The design `solids` (the document of exact solids) with the history `h` in place of its
/// import features: the parameters, and the features in the one component.
fn history_document(solids: &Value, h: &History) -> Option<Value> {
    let features = solids["features"].as_array()?;
    let component = features.iter().find(|f| f["type"] == "import")?["component"].as_u64()?;
    fn highest(v: &Value) -> u64 {
        match v {
            Value::Object(o) => o
                .iter()
                .map(|(k, v)| match k.as_str() {
                    "id" => v.as_u64().unwrap_or(0),
                    "step" => 0,
                    _ => highest(v),
                })
                .max()
                .unwrap_or(0),
            Value::Array(a) => a.iter().map(highest).max().unwrap_or(0),
            _ => 0,
        }
    }
    let mut out = serde_json::Map::new();
    for (key, value) in solids.as_object()? {
        match key.as_str() {
            "features" => {
                let mut kept: Vec<Value> = features.iter().filter(|f| f["type"] != "import").cloned().collect();
                kept.extend(h.written(highest(solids) + 1, component));
                out.insert(key.clone(), Value::Array(kept));
            }
            "params" => {
                out.insert(key.clone(), Value::Array(h.params.clone()));
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Some(Value::Object(out))
}

/// Decides whether the design is its feature history: it is when the history was read
/// (`history`), the design is one component placed as it is with every stored body
/// confirmed by SolidCraft (`report`: the report of the design `solids`, each body with its
/// `alone`), and the history, opened by `host`, gives exactly those bodies. `keep` (the
/// option `content` = `history`): the history is given although it differs or is not
/// checked.
pub fn history(
    history: Option<Result<History, Refusal>>,
    solids: &Value,
    report: &Value,
    host: Option<&mut dyn Host>,
    keep: bool,
) -> Historied {
    let no = |code: &str, what: &str, message: String| Historied {
        report: json!({ "outcome": "solids", "checked": false, "reason": code, "what": what, "message": message }),
        document: None,
    };
    let h = match history {
        Some(Ok(h)) => h,
        Some(Err(r)) => return no(r.code, &r.what, r.message),
        None => return no("history-not-read", "", "the design's history was not read".into()),
    };
    let totals = &report["totals"];
    let n = |key: &str| totals[key].as_u64().unwrap_or(0);
    if n("components") != 1 || n("occurrences") > 1 || n("designs") > 1 {
        return no("several-components", "", "the design has several components: a history is written for a design of one component only".into());
    }
    let instances: Vec<&Value> = report["instances"].as_array().into_iter().flatten().collect();
    let unit = json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    if instances.iter().any(|i| i["rotation"] != unit || i["translation_mm"] != json!([0.0, 0.0, 0.0])) {
        return no("occurrence-moved", "", "the design's one component is not placed at the origin".into());
    }
    let lost = |key: &str| totals[key].as_object().is_some_and(|o| o.iter().any(|(code, _)| code != "body-no-solid"));
    if lost("left_out") || lost("bodies_refused") || lost("bodies_not_confirmed") {
        return no("solids-left-out", "", "stored solids of the design are not carried over: there is nothing to check the history against".into());
    }
    let mut want: Vec<&Value> = Vec::new();
    for i in &instances {
        let bodies = i["part"].as_u64().and_then(|k| report["parts"][k as usize]["alone"]["bodies"].as_array());
        match bodies {
            Some(bodies) => want.extend(bodies),
            None => return no("solids-not-checked", "", "SolidCraft did not measure the stored solids: there is nothing to check the history against".into()),
        }
    }
    if want.is_empty() {
        return no("no-solid", "", "the design stores no solid body: there is nothing to check the history against".into());
    }
    let Some(document) = history_document(solids, &h) else {
        return no("history-not-written", "", "the design's history could not be written".into());
    };
    let extrudes = h.features.iter().filter(|f| matches!(f, Feature::Extrude { .. })).count();
    let mut about = json!({
        "features": h.features.len(), "sketches": h.sketches(), "extrudes": extrudes, "params": h.params.len(),
        "loss": h.losses.iter().map(|l| json!({ "code": l.code, "count": l.count, "message": l.message })).collect::<Vec<Value>>(),
    });
    let end = |about: &mut Value, checked: bool, reason: Option<(&str, &str, String)>, document: Option<Value>| {
        about["outcome"] = json!(if document.is_some() { "history" } else { "solids" });
        about["checked"] = json!(checked);
        if let Some((code, what, message)) = reason {
            about["reason"] = json!(code);
            about["what"] = json!(what);
            about["message"] = json!(message);
        }
        Historied { report: about.take(), document }
    };
    let Some(host) = host else {
        let why = "SolidCraft could not be asked whether the history gives the stored solids".to_string();
        return end(&mut about, false, Some(("history-not-checked", "", why)), keep.then_some(document));
    };
    let reply = match host.look(&mut |out| serde_json::to_writer(out, &document).map_err(std::io::Error::other)) {
        Ok(reply) => reply,
        Err(why) => {
            let why = format!("SolidCraft did not open the history ({why})");
            return end(&mut about, false, Some(("history-not-checked", "", why)), keep.then_some(document));
        }
    };
    let failed = reply["timeline"].as_array().into_iter().flatten().find_map(|f| {
        let said = [&f["error"], &f["warning"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty()))?;
        Some((f["name"].as_str().unwrap_or_default().to_string(), said.to_string()))
    });
    if let Some((name, said)) = failed {
        let why = format!("SolidCraft does not build the feature {name} of the history ({said})");
        return end(&mut about, true, Some(("history-rebuild", "", why)), keep.then_some(document));
    }
    // a parameter kept as typed must have the file's value in SolidCraft
    let said = |name: &str| reply["parameters"].as_array().into_iter().flatten().find(|p| p["name"] == name).and_then(|p| p["value"].as_f64());
    let off = h.values.iter().find(|(name, value)| !said(name).is_some_and(|v| (v - value).abs() <= 1e-9 * value.abs().max(1.0)));
    if let Some((name, value)) = off {
        let got = said(name).map_or("no value".to_string(), |v| v.to_string());
        let why = format!("the parameter {name} is {value} in the file and SolidCraft gives it {got}");
        return end(&mut about, true, Some(("history-parameter", "", why)), keep.then_some(document));
    }
    let built: Vec<Value> = reply["bodies"].as_array().cloned().unwrap_or_default();
    let differ = compared(&want, &built);
    about["built"] = json!(built.len());
    about["stored"] = json!(want.len());
    if differ.is_empty() {
        return end(&mut about, true, None, Some(document));
    }
    let what = differ.join(", ");
    let why = format!("the history does not give the solids the file stores: {what} not the same");
    end(&mut about, true, Some(("history-differs", &what, why)), keep.then_some(document))
}

// The host's limits for a loss report: a summary of 240 characters, a message of 1024, a
// subject of 256, a title of 120, 1 MiB in all.
const MAX_SUMMARY: usize = 240;
const MAX_MESSAGE: usize = 1024;
/// The most bodies named one by one in `details.bodies_left_out`.
const MOST_BODIES_NAMED: usize = 200;

/// Text the host accepts in a report: printable, at most `max` bytes.
fn plain(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if clean.len() <= max {
        return clean;
    }
    let mut cut = String::new();
    for c in clean.chars() {
        if cut.len() + c.len_utf8() + '…'.len_utf8() > max {
            break;
        }
        cut.push(c);
    }
    cut.push('…');
    cut
}

/// One line that says what a kind of loss is, and what its count counts.
fn title(code: &str) -> (&'static str, &'static str) {
    match code {
        "structure-unread" | "bodies-not-chosen" | "root-occurrence" => {
            ("Components and occurrences not read", "design")
        }
        "blob-object-unread" | "blob-without-component" => {
            ("Solid blob not assigned to a component", "blob")
        }
        "blob-missing" => ("Solid blob missing from the file", "body"),
        "blob-unnamed" => ("Solid blob that no component names", "blob"),
        "component-unnamed" => ("Component name not read", "component"),
        "occurrence-unread" => ("Occurrence not read", "occurrence"),
        "occurrence-parent-unknown" | "occurrence-no-component" => {
            ("Occurrence without its component", "occurrence")
        }
        "occurrence-unlisted" => ("Occurrence its component does not list", "occurrence"),
        "occurrence-several-components" => {
            ("Occurrence that refers to several components", "occurrence")
        }
        "other-design-unknown" | "other-design-unresolved" => {
            ("Linked design not in the file", "occurrence")
        }
        "other-design-unread" => ("Linked design not read", "occurrence"),
        "occurrence-not-placed" => ("Occurrences not placed", "occurrence"),
        "component-not-placed" => ("Component not placed", "component"),
        "body-not-placed" => ("Bodies of components that are not placed", "body"),
        "occurrence-not-reached" => (
            "Occurrences inside components that are not placed",
            "occurrence",
        ),
        "component-without-body-not-placed" => ("Empty component not placed", "component"),
        "root-occurrence-moved" => ("Transform of the root occurrence not applied", "design"),
        "body-not-read" | "blob-unread" => ("Solid body not carried over", "body"),
        "body-not-in-blob" => ("Listed body missing from its blob", "body"),
        "body-no-solid" => ("Surfaces and wires left out", "body"),
        import::NOT_CONFIRMED => ("Solid body SolidCraft does not read as written", "body"),
        "design-not-placed" => ("Design of the file that nothing places", "design"),
        "occurrence-not-rigid" => ("Mirrored or scaled occurrence", "occurrence"),
        "occurrence-inside-itself" => ("Occurrence inside itself", "occurrence"),
        design::OVER_PLACEMENTS => ("More placements than SolidCraft walks", "occurrence"),
        _ => ("Not carried over", "case"),
    }
}

/// The title of a loss of the history, what its count counts and its severity.
fn history_title(code: &str) -> (&'static str, &'static str, &'static str) {
    match code {
        "sketch-fixed" => ("Sketches without constraints and dimensions", "sketch", "degraded"),
        "parameters-of-sketches" => ("Parameters of sketch dimensions not imported", "parameter", "dropped"),
        "parameter-value" => ("Parameter expression replaced by its value", "parameter", "degraded"),
        "parameter-text" => ("Text parameter not imported", "parameter", "dropped"),
        "parameter-name" => ("Parameter with a name that is not carried over", "parameter", "dropped"),
        "parameter-unit" => ("Parameter of a unit that is not carried over", "parameter", "dropped"),
        "parameters-unread" => ("Parameter not read", "parameter", "dropped"),
        "sketch-curves-without-length" => ("Sketch curve without a length", "curve", "dropped"),
        _ => ("Not carried over", "case", "dropped"),
    }
}

fn counted(count: u64, noun: &str) -> String {
    let plural = match noun {
        "body" => "bodies",
        "sketch" => "sketches",
        _ if count == 1 => return format!("1 {noun}"),
        _ => return format!("{count} {noun}s"),
    };
    match count {
        1 => format!("1 {noun}"),
        _ => format!("{count} {plural}"),
    }
}

/// The reasons of a count by reason (`totals.bodies_refused`, `bodies_not_confirmed`), the
/// most frequent first: "12: reason; 3: reason".
fn reasons(by: &Value) -> String {
    let mut all: Vec<(u64, &str)> = by
        .as_object()
        .into_iter()
        .flatten()
        .map(|(why, n)| (n.as_u64().unwrap_or(0), why.as_str()))
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let words: Vec<String> = all.iter().map(|(n, why)| format!("{n}: {why}")).collect();
    words.join("; ")
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The loss report of the import `report` as the user sees it: the first item says what
/// the design holds and whether SolidCraft confirmed it, then every loss by name with its
/// count, then what the timeline removed (no loss), apart.
pub fn told(report: &Value, checked: &Checked) -> Value {
    let totals = &report["totals"];
    let n = |key: &str| totals[key].as_u64().unwrap_or(0);
    // a body of several separate pieces is a body for each piece in SolidCraft: the number
    // the user counts in the design is said whenever it is another
    let pieces = match totals["solids_placed"].as_u64() {
        Some(solids) if solids != n("bodies_placed") => format!(" ({solids} solids)"),
        _ => String::new(),
    };
    let holds = format!(
        "{} in {}{pieces}, {}, {} of {} placed",
        counted(n("bodies"), "body"),
        match n("bodies_placed") {
            1 => "1 place".to_string(),
            places => format!("{places} places"),
        },
        counted(n("components"), "component"),
        n("placed"),
        counted(n("occurrences"), "occurrence"),
    );
    let losses: Vec<&Value> = report["loss"].as_array().into_iter().flatten().collect();
    let removed = totals["removed"].as_object();
    let is_removed = |code: &str| removed.is_some_and(|r| r.contains_key(code));
    let dropped: u64 = losses
        .iter()
        .filter(|l| l["severity"] == "dropped")
        .map(|l| l["count"].as_u64().unwrap_or(0))
        .sum();
    let mut items = Vec::new();
    let item = |severity: &str, title: &str, subject: &str, message: &str, code: &str| {
        json!({ "severity": severity, "title": title, "subject": plain(subject, 256),
                "message": plain(message, MAX_MESSAGE), "code": code })
    };
    const HISTORY: &str = "The timeline's features are not imported yet: the bodies are imported solids, not editable features";
    let said = match &checked.outcome {
        Outcome::Unchecked(why) => {
            items.push(item("degraded", "Solids not checked", "exact solids", &format!("SolidCraft could not be asked whether it reads the bodies as they were written ({why}). The design holds the {} read from the file unchecked: SolidCraft may read one of them otherwise than Fusion stored it", counted(n("bodies"), "body")), "solids-unchecked"));
            "NOT checked by SolidCraft"
        }
        Outcome::NothingToCheck => "no solid body to check",
        Outcome::Checked => "each body read by SolidCraft as written",
    };
    let shown = match pieces.is_empty() {
        true => String::new(),
        false => format!(". Bodies of several separate pieces are among them: SolidCraft shows each piece as a body, {} bodies in all", n("solids_placed")),
    };
    let about = &report["history"];
    let is_history = about["outcome"] == "history";
    let why = about["message"].as_str().unwrap_or_default();
    if is_history {
        let holds = format!(
            "{} and {} with {}",
            counted(about["sketches"].as_u64().unwrap_or(0), "sketch"),
            counted(about["extrudes"].as_u64().unwrap_or(0), "extrude"),
            counted(about["params"].as_u64().unwrap_or(0), "parameter"),
        );
        match (about["reason"].as_str(), about["checked"] == true) {
            (None, _) => items.push(item("info", "Feature history, checked", "feature history", &format!("The design holds its feature history ({holds}), editable. SolidCraft built it and it gives exactly the solids the Fusion file stores: body count, volume, area, bounding box and centre of mass of {}", counted(about["stored"].as_u64().unwrap_or(0), "solid")), "history-checked")),
            (Some(_), true) => items.push(item("degraded", "Feature history kept although it differs", "feature history", &format!("The design holds its feature history ({holds}) because the option Content asks for it: {why}. The default gives the exact solids instead"), "history-kept")),
            (Some(_), false) => items.push(item("degraded", "Feature history not checked", "feature history", &format!("The design holds its feature history ({holds}) because the option Content asks for it, unchecked: {why}"), "history-unchecked")),
        }
        for l in about["loss"].as_array().into_iter().flatten() {
            let code = l["code"].as_str().unwrap_or_default();
            let (title, noun, severity) = history_title(code);
            items.push(item(severity, title, &counted(l["count"].as_u64().unwrap_or(0), noun), &sentence(l["message"].as_str().unwrap_or_default()), code));
        }
    } else {
        let history = match why {
            "" => HISTORY.to_string(),
            why => format!("The feature history is not imported: {why}"),
        };
        items.push(item("dropped", "Exact solids, no feature history", "feature history", &format!("The design holds the exact solids stored in the Fusion file: {holds}{shown}. {history}"), "exact-solids"));
    }
    for l in &losses {
        let code = l["code"].as_str().unwrap_or_default();
        if is_removed(code) {
            continue;
        }
        let (title, noun) = title(code);
        let count = l["count"].as_u64().unwrap_or(0);
        let mut message = sentence(l["message"].as_str().unwrap_or_default());
        let more = match code {
            import::NOT_CONFIRMED => reasons(&totals["bodies_not_confirmed"]),
            "body-not-read" => reasons(&totals["bodies_refused"]),
            _ => String::new(),
        };
        if !more.is_empty() {
            message = format!("{message}. {more}");
        }
        items.push(item(
            l["severity"].as_str().unwrap_or("dropped"),
            title,
            &counted(count, noun),
            &message,
            code,
        ));
    }
    // what the timeline removed is not in the design and no loss: said once, apart
    let gone = |code: &str| removed.and_then(|r| r.get(code)).and_then(Value::as_u64).unwrap_or(0);
    if removed.is_some_and(|r| !r.is_empty()) {
        let occurrences = gone("occurrence-removed") + gone("occurrence-removed-with-component");
        let message = format!(
            "Not in the design because the design's timeline removed them, as in Fusion (no loss): {}, {} with {}",
            counted(occurrences, "occurrence"),
            counted(gone("component-removed"), "component"),
            counted(gone("body-removed"), "body"),
        );
        items.push(item("info", "Removed by the timeline", "timeline", &message, "removed-by-timeline"));
    }
    let kinds = losses
        .iter()
        .filter(|l| l["severity"] == "dropped")
        .count();
    let left = match dropped {
        0 => "nothing of the design left out".to_string(),
        _ => format!(
            "{dropped} bodies, occurrences or components left out ({kinds} kind{}, listed below)",
            if kinds == 1 { "" } else { "s" }
        ),
    };
    let summary = match (is_history, about["reason"].is_null()) {
        (true, true) => format!("Fusion design with its feature history, checked against the stored solids: {holds}; {left}"),
        (true, false) => format!("Fusion design with its feature history, NOT the stored solids (option Content): {holds}; {left}"),
        (false, _) => format!("Fusion design as exact solids, no feature history: {holds}; {said}; {left}"),
    };
    let mut left_out: Vec<Value> = report["bodies_left_out"].as_array().cloned().unwrap_or_default();
    let more = left_out.len().saturating_sub(MOST_BODIES_NAMED);
    left_out.truncate(MOST_BODIES_NAMED);
    let loss: BTreeMap<&str, &Value> = losses
        .iter()
        .filter_map(|l| Some((l["code"].as_str()?, &l["count"])))
        .collect();
    json!({
        "summary": plain(&summary, MAX_SUMMARY),
        "items": items,
        "details": {
            "system": report["system"],
            "design": match (&checked.outcome, is_history, about["reason"].is_null()) {
                (_, true, true) => "history",
                (_, true, false) => "history, not the stored solids",
                (Outcome::Unchecked(_), ..) => "exact solids, not checked",
                _ => "exact solids",
            },
            "history": about,
            "root": report["root"],
            "totals": totals,
            "loss": loss,
            "check": report["check"],
            "bodies_left_out": left_out,
            "bodies_left_out_not_listed": more,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{Body, Plan};
    use autodesk_core::measure::Tolerance;

    /// A STEP text as the writer's head has it, of `bytes` bytes.
    fn text(name: &str, bytes: usize) -> String {
        let name = name.replace('\\', "\\\\");
        let head = format!("ISO-10303-21;\nHEADER;\nFILE_NAME('{name}.step','');\nDATA;\n#4=PRODUCT('{name}','{name}','',(#3));\n#5=X();\n");
        let more = bytes.saturating_sub(head.len());
        format!("{head}{}", "/".repeat(more))
    }

    fn body(name: &str, bytes: usize) -> Body {
        Body {
            component: 0,
            blob: format!("{name}.smb"),
            key: Some(0),
            record: 4,
            name: name.to_string(),
            solids: 1,
            faces: 6,
            tolerance: Tolerance::default(),
            step: text(name, bytes),
            alone: None,
            left_out: None,
        }
    }

    fn read(bodies: Vec<Body>) -> Read {
        Read {
            plan: Plan {
                components: vec![import::Component {
                    design: 0,
                    id: Some(1),
                    name: "top".into(),
                }],
                designs: 1,
                ..Plan::default()
            },
            bodies,
            ..Read::default()
        }
    }

    /// SolidCraft as a stand-in: it reads what is staged, answers one closed body of six
    /// faces for each feature, and does otherwise for the names given.
    #[derive(Default)]
    struct StandIn {
        /// Bodies it turns faces of, reads open, gives an error for, or in two pieces.
        turned: Vec<&'static str>,
        failing: Vec<&'static str>,
        /// A design that holds this body is not opened at all.
        refused: Vec<&'static str>,
        /// It answers nothing.
        dead: bool,
        ms: f64,
        /// The names staged, design by design.
        staged: Vec<Vec<String>>,
    }

    impl Host for StandIn {
        fn look(
            &mut self,
            design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
        ) -> Result<Value, String> {
            let mut bytes = Vec::new();
            design(&mut bytes).map_err(|e| e.to_string())?;
            let design: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            assert_eq!(design["format"], design::FORMAT);
            let features = design["features"].as_array().unwrap();
            let names: Vec<String> = features
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_string())
                .collect();
            self.staged.push(names);
            if self.dead {
                return Err("limit-exceeded".into());
            }
            let (mut timeline, mut bodies) = (Vec::new(), Vec::new());
            for f in features {
                let name = f["name"].as_str().unwrap();
                let step = f["step"].as_str().unwrap();
                // the text is the body's, under the staged name
                assert!(step.contains(&format!("#4=PRODUCT('{name}','{name}'")), "{name}");
                assert!(step.starts_with("ISO-10303-21;\nHEADER;") && step.ends_with('/'));
                let k: usize = name.strip_prefix("body-").unwrap().parse().unwrap();
                assert_eq!(f["id"], k + 1);
                let is = |list: &[&str]| list.contains(&name);
                if is(&self.refused) {
                    return Err(format!("the design with {name} does not open"));
                }
                let error = is(&self.failing).then_some("not imported: no closed shell");
                let warning = is(&self.turned).then_some("solid #3: 2 faces turned over");
                timeline.push(json!({ "id": k + 1, "name": name, "error": error, "warning": warning, "ms": self.ms }));
                if error.is_none() {
                    bodies.push(json!({ "name": name, "closed": true, "faces": 6, "volume_mm3": 8.0, "area_mm2": 24.0,
                        "center_of_mass": [1.0, 1.0, 1.0], "bbox": { "min": [0.0, 0.0, 0.0], "max": [2.0, 2.0, 2.0] } }));
                }
            }
            Ok(json!({ "timeline": timeline, "bodies": bodies }))
        }
    }

    #[test]
    fn every_body_is_looked_at_once_and_one_not_read_as_written_is_left_out() {
        let mut r = read(vec![body("a", 3000), body("a", 1000), body("b", 2000), body("c", 500)]);
        let mut host = StandIn {
            turned: vec!["body-1"],
            failing: vec!["body-3"],
            ms: 10.0,
            ..StandIn::default()
        };
        let c = check(&mut r, Some(&mut host), "", &Batch::DESIGN);
        assert_eq!(c.outcome, Outcome::Checked);
        // one design, the smallest body first
        assert_eq!(host.staged, [["body-3", "body-1", "body-2", "body-0"]]);
        assert_eq!((c.staged, c.confirmed, c.not_confirmed), (1, 2, 2));
        assert_eq!(c.bytes_staged, 6500);
        let left: Vec<Option<&str>> = r.bodies.iter().map(|b| b.left_out.as_deref()).collect();
        assert_eq!(
            left,
            [
                None,
                Some("SolidCraft turns faces of the stored solid over"),
                None,
                Some("SolidCraft cannot measure the stored solid: not imported: no closed shell")
            ]
        );
        // the measure alone is the body's, under the name it has in the design
        let alone = r.bodies[0].alone.as_ref().unwrap();
        assert_eq!(alone["bodies"][0]["name"], "a");
        assert_eq!(alone["bodies"][0]["volume"], 8.0);
        let w = r.write();
        assert_eq!(w.report["totals"]["bodies"], 2);
        assert_eq!(w.report["totals"]["left_out"], json!({ "body-not-confirmed": 2 }));
        assert_eq!(w.json["features"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_design_solidcraft_does_not_open_is_staged_in_halves_until_the_body_is_found() {
        let bodies = (0..8).map(|k| body("p", 1000 + k)).collect();
        let mut r = read(bodies);
        let mut host = StandIn {
            refused: vec!["body-5"],
            ..StandIn::default()
        };
        let c = check(&mut r, Some(&mut host), "", &Batch::DESIGN);
        assert_eq!(c.outcome, Outcome::Checked);
        assert_eq!((c.confirmed, c.not_confirmed), (7, 1));
        // all 8; the smallest alone, which is answered; the other 7; then in halves
        assert_eq!(host.staged.len(), 9);
        assert_eq!(host.staged[1], ["body-0"]);
        assert_eq!(
            r.bodies[5].left_out.as_deref(),
            Some("SolidCraft cannot measure the stored solid: the design with body-5 does not open")
        );
        assert!(r.bodies.iter().filter(|b| b.left_out.is_some()).count() == 1);
    }

    #[test]
    fn without_an_answer_the_bodies_are_handed_over_and_the_first_item_says_so() {
        let mut r = read(vec![body("a", 1000), body("b", 1000), body("c", 1000), body("d", 1000)]);
        let mut host = StandIn {
            dead: true,
            ..StandIn::default()
        };
        let c = check(&mut r, Some(&mut host), "", &Batch::DESIGN);
        assert_eq!(c.outcome, Outcome::Unchecked("limit-exceeded".into()));
        // all, the smallest alone, the rest, its smallest alone: then no more
        assert_eq!(host.staged.len(), 4);
        assert!(r.bodies.iter().all(|b| b.left_out.is_none()));
        let w = r.write();
        let told = told(&w.report, &c);
        assert_eq!(told["items"][0]["code"], "solids-unchecked");
        assert_eq!(told["items"][0]["severity"], "degraded");
        assert!(told["summary"].as_str().unwrap().contains("NOT checked by SolidCraft"));
        assert_eq!(told["details"]["design"], "exact solids, not checked");
        // no host at all
        let mut r = read(vec![body("a", 1000)]);
        let c = check(&mut r, None, "the check is switched off", &Batch::DESIGN);
        assert_eq!(c.outcome, Outcome::Unchecked("the check is switched off".into()));
        // nothing read: nothing to say
        let mut r = read(Vec::new());
        let c = check(&mut r, Some(&mut StandIn::default()), "", &Batch::DESIGN);
        assert_eq!(c.outcome, Outcome::NothingToCheck);
    }

    #[test]
    fn designs_are_staged_up_to_the_batch_and_the_text_is_written_through() {
        let mut r = read(vec![body("a", 600), body("b \"q\"\\", 600), body("c", 600)]);
        let mut host = StandIn::default();
        let batch = Batch {
            bytes: 1300,
            bodies: usize::MAX,
        };
        let c = check(&mut r, Some(&mut host), "", &batch);
        assert_eq!(host.staged.len(), 2);
        assert_eq!((c.confirmed, c.staged), (3, 2));
        // the texts handed over are as they were read
        assert!(r.bodies[1].step.contains("PRODUCT('b \"q\"\\\\','b \"q\"\\\\'"), "{}", &r.bodies[1].step[..120]);
        let mut out = Vec::new();
        escaped(&mut out, "a\"b\\c\nd\u{1}é").unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "a\\\"b\\\\c\\nd\\u0001é");
    }

    #[test]
    fn the_report_names_what_the_design_holds_every_loss_and_what_the_timeline_removed() {
        let report = json!({
            "system": "Fusion", "root": "",
            "totals": { "designs": 1, "components": 3, "occurrences": 5, "placed": 4, "bodies": 7, "bodies_placed": 9, "not_solids": 2,
                "left_out": { "body-not-read": 2, "occurrence-unread": 1 },
                "removed": { "occurrence-removed": 2, "component-removed": 1, "body-removed": 3 },
                "bodies_refused": { "spline-surface (VBL_SURF)": 2 }, "bodies_not_confirmed": {}, "step_bytes": 1000 },
            "bodies_left_out": [],
            "loss": [
                { "code": "occurrence-removed", "severity": "info", "count": 2, "message": "x" },
                { "code": "occurrence-unread", "severity": "dropped", "count": 1, "message": "an occurrence that is not read is left out" },
                { "code": "component-removed", "severity": "info", "count": 1, "message": "x" },
                { "code": "body-removed", "severity": "info", "count": 3, "message": "x" },
                { "code": "body-no-solid", "severity": "info", "count": 2, "message": "bodies that are no solid bodies are left out" },
                { "code": "body-not-read", "severity": "dropped", "count": 2, "message": "solid bodies the reader does not carry over are left out" },
            ],
        });
        let checked = Checked {
            outcome: Outcome::Checked,
            staged: 1,
            bytes_staged: 1000,
            confirmed: 7,
            not_confirmed: 0,
        };
        let told = told(&report, &checked);
        assert_eq!(
            told["summary"],
            "Fusion design as exact solids, no feature history: 7 bodies in 9 places, 3 components, 4 of 5 occurrences placed; each body read by SolidCraft as written; 3 bodies, occurrences or components left out (2 kinds, listed below)"
        );
        let items = told["items"].as_array().unwrap();
        let codes: Vec<&str> = items.iter().map(|i| i["code"].as_str().unwrap()).collect();
        assert_eq!(
            codes,
            ["exact-solids", "occurrence-unread", "body-no-solid", "body-not-read", "removed-by-timeline"]
        );
        assert_eq!(items[0]["severity"], "dropped");
        assert!(items[0]["message"].as_str().unwrap().ends_with("not editable features"));
        assert_eq!(items[3]["subject"], "2 bodies");
        assert_eq!(
            items[3]["message"],
            "Solid bodies the reader does not carry over are left out. 2: spline-surface (VBL_SURF)"
        );
        assert_eq!(
            (&items[4]["severity"], &items[4]["message"]),
            (
                &json!("info"),
                &json!("Not in the design because the design's timeline removed them, as in Fusion (no loss): 2 occurrences, 1 component with 3 bodies")
            )
        );
        assert!(items.iter().all(|i| i["title"].as_str().is_some_and(|t| !t.is_empty() && t.len() <= 120)));
        assert_eq!(told["details"]["loss"]["body-not-read"], 2);
        // a body of several pieces: the number of bodies SolidCraft shows is said
        let mut pieces = report.clone();
        pieces["totals"]["solids"] = json!(10);
        pieces["totals"]["solids_placed"] = json!(14);
        let said = super::told(&pieces, &checked);
        assert!(said["summary"].as_str().unwrap().contains(": 7 bodies in 9 places (14 solids), 3 components"), "{}", said["summary"]);
        assert!(said["items"][0]["message"].as_str().unwrap().contains("SolidCraft shows each piece as a body, 14 bodies in all. The timeline"), "{}", said["items"][0]["message"]);
        assert_eq!(said["details"]["totals"]["solids_placed"], 14);
        // (as many solids as places: nothing more to say)
        pieces["totals"]["solids_placed"] = json!(9);
        assert_eq!(super::told(&pieces, &checked)["summary"], told["summary"]);
        // a design with nothing left out says so
        let mut whole = report.clone();
        whole["loss"] = json!([]);
        whole["totals"]["removed"] = json!({});
        let told = super::told(&whole, &checked);
        assert!(told["summary"].as_str().unwrap().ends_with("; nothing of the design left out"));
        assert_eq!(told["items"].as_array().unwrap().len(), 1);
    }

    /// SolidCraft for a history: the bodies and parameter values it is told to give.
    struct Builds {
        bodies: Value,
        parameters: Value,
        error: Option<&'static str>,
        asked: usize,
    }

    impl Host for Builds {
        fn look(&mut self, design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>) -> Result<Value, String> {
            let mut bytes = Vec::new();
            design(&mut bytes).map_err(|e| e.to_string())?;
            let design: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            self.asked += 1;
            // the history stands in place of the import features, in their component
            let features = design["features"].as_array().unwrap();
            assert!(features.iter().all(|f| f["type"] != "import"));
            assert_eq!(features[0]["type"], "component");
            assert_eq!((&features[1]["type"], &features[1]["id"], &features[1]["component"]), (&json!("sketch"), &json!(8), &json!(1)));
            assert_eq!((&features[2]["type"], &features[2]["sketch"], &features[2]["extent"]["distance"]), (&json!("extrude"), &json!(8), &json!("d2")));
            assert_eq!(design["params"][0]["expr"], "2 mm");
            let timeline = json!([{ "name": "Sketch1", "error": null }, { "name": "Extrude1", "error": self.error }]);
            Ok(json!({ "timeline": timeline, "parameters": self.parameters, "bodies": self.bodies }))
        }
    }

    fn a_history() -> History {
        History {
            params: vec![json!({ "name": "d2", "expr": "2 mm", "unit": "mm" })],
            values: vec![("d2".into(), 2.0)],
            features: vec![
                Feature::Sketch { name: "Sketch1".into(), plane: None, sketch: json!({ "points": [], "curves": [], "constraints": [] }) },
                Feature::Extrude { name: "Extrude1".into(), sketch: 0, points: vec![[1.0, 1.0]], distance: "d2".into(), positive: true, operation: "new_body" },
            ],
            losses: vec![crate::structure::Loss { code: "sketch-fixed", count: 1, message: "fixed".into() }],
        }
    }

    #[test]
    fn a_design_is_its_history_only_when_solidcraft_builds_the_stored_solids_from_it() {
        let solids = json!({ "format": design::FORMAT, "name": "d", "params": [], "features": [
            { "type": "component", "id": 1, "name": "d" },
            { "type": "import", "id": 7, "name": "body-0", "component": 1, "step": "ISO" },
        ] });
        let report = json!({
            "totals": { "components": 1, "occurrences": 1, "left_out": {}, "bodies_refused": {}, "bodies_not_confirmed": {} },
            "instances": [{ "part": 0, "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], "translation_mm": [0.0, 0.0, 0.0] }],
            "parts": [{ "alone": { "bodies": [{ "volume": 8.0, "area": 24.0, "center": [1.0, 1.0, 1.0], "bbox": [[0.0, 0.0, 0.0], [2.0, 2.0, 2.0]] }] } }],
        });
        let body = |volume: f64| json!([{ "volume_mm3": volume, "area_mm2": 24.0, "center_of_mass": [1.0, 1.0, 1.0], "bbox": { "min": [0.0, 0.0, 0.0], "max": [2.0, 2.0, 2.0] } }]);
        let value = |v: f64| json!([{ "name": "d2", "value": v }]);
        let mut host = Builds { bodies: body(8.0), parameters: value(2.0), error: None, asked: 0 };
        let ask = |host: &mut Builds, report: &Value, keep: bool| history(Some(Ok(a_history())), &solids, report, Some(host), keep);
        // the same solids: the history, checked
        let got = ask(&mut host, &report, false);
        assert_eq!((&got.report["outcome"], &got.report["checked"], &got.report["reason"]), (&json!("history"), &json!(true), &Value::Null));
        assert_eq!((&got.report["sketches"], &got.report["extrudes"], &got.report["params"]), (&json!(1), &json!(1), &json!(1)));
        assert_eq!(got.report["loss"][0]["code"], "sketch-fixed");
        assert_eq!(got.document.unwrap()["features"].as_array().unwrap().len(), 3);
        // another volume: the exact solids, with what differs; the option keeps the history, named
        host.bodies = body(8.01);
        let got = ask(&mut host, &report, false);
        assert_eq!((&got.report["outcome"], &got.report["reason"], &got.report["what"]), (&json!("solids"), &json!("history-differs"), &json!("volume")));
        assert!(got.document.is_none());
        let got = ask(&mut host, &report, true);
        assert_eq!((&got.report["outcome"], &got.report["reason"]), (&json!("history"), &json!("history-differs")));
        // another body count
        host.bodies = json!([]);
        assert_eq!(ask(&mut host, &report, false).report["what"], "body count");
        // a feature SolidCraft does not build
        host.bodies = body(8.0);
        host.error = Some("no profile");
        assert_eq!(ask(&mut host, &report, false).report["reason"], "history-rebuild");
        // a parameter with another value in SolidCraft, or none
        host.error = None;
        host.parameters = value(20.0);
        assert_eq!(ask(&mut host, &report, false).report["reason"], "history-parameter");
        host.parameters = json!([]);
        assert_eq!(ask(&mut host, &report, false).report["reason"], "history-parameter");
        host.parameters = value(2.0);
        // SolidCraft is not asked when there is nothing to check against, or no history
        let asked = host.asked;
        let mut left = report.clone();
        left["totals"]["left_out"] = json!({ "body-not-read": 1 });
        assert_eq!(ask(&mut host, &left, true).report["reason"], "solids-left-out");
        let mut two = report.clone();
        two["totals"]["components"] = json!(2);
        assert_eq!(ask(&mut host, &two, false).report["reason"], "several-components");
        let mut moved = report.clone();
        moved["instances"][0]["translation_mm"] = json!([0.0, 0.0, 5.0]);
        assert_eq!(ask(&mut host, &moved, false).report["reason"], "occurrence-moved");
        let refused = Refusal { code: "feature-kind", what: "Fillet, Hole".into(), message: "m".into() };
        let got = history(Some(Err(refused)), &solids, &report, Some(&mut host), false);
        assert_eq!((&got.report["reason"], &got.report["what"]), (&json!("feature-kind"), &json!("Fillet, Hole")));
        assert_eq!(host.asked, asked);
        // no SolidCraft: not checked, so the exact solids
        let got = history(Some(Ok(a_history())), &solids, &report, None, false);
        assert_eq!((&got.report["outcome"], &got.report["checked"], &got.report["reason"]), (&json!("solids"), &json!(false), &json!("history-not-checked")));
    }
}
