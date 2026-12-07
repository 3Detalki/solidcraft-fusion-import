//! The plugin's route for a Fusion file (docs/fusion/MAPPING.md "The plugin's loop"), the
//! same code in `autodesk2sc FILE.f3d --as-plugin`: the file is read
//! ([`crate::import::read_file`]), SolidCraft is asked once for every body whether
//! it reads it as it was written ([`check`]: the bodies staged together in designs of their
//! own, each under a name of its own), a body it does not confirm is left out and named,
//! and the design and the loss report are written ([`import`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use autodesk_core::design;
use autodesk_core::measure::{self, Measure};
use autodesk_core::step;
use serde_json::{json, Value};

use crate::history::{Feature, History};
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

    /// Stage a prefix and inspect exact named edges and faces of its body.
    fn edges(&mut self,_document:&Value,_body:&str)->Result<Value,String> {
        Err("native edge inspection is unavailable".into())
    }

    fn cancelled(&mut self) -> bool {
        false
    }
}

/// Normalize SolidCraft 0.56's `document.inspect` and `inspect.measure` replies for
/// the shared history check. The document inspector calls its parameter list `params`.
pub fn inspection_reply(mut features: Value, mut measured: Value) -> Value {
    json!({"timeline": features["timeline"].take(),
        "parameters": features["params"].take(), "bodies": measured["bodies"].take()})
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
    let snapshots = std::mem::take(&mut read.user_parameters);
    let source_archives = std::mem::take(&mut read.source_archives);
    let import::Imported { mut json, mut report, components, histories } = read.write();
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
    let Historied { report: about, document } = history(histories, &json, host, keep_history);
    report["history"] = about;
    if let Some(document) = document {
        json = document;
    }
    // A failed timeline decode must not also throw away readable user parameters.
    // In a mixed history/solids design keep snapshots only: adding renamed parameters
    // there could silently break the already checked histories' expressions.
    let fallback = report["history"]["components_history"]
        .as_u64()
        .unwrap_or(0)
        == 0;
    let mut taken = BTreeSet::new();
    let mut archived = Vec::new();
    let mut preserved = 0;
    for (source, snapshot) in snapshots {
        match snapshot {
            Ok((mut h, raw)) => {
                h.distinct(&mut taken);
                if fallback {
                    if let Some(params) = json["params"].as_array_mut() {
                        preserved += h.params.len();
                        params.extend(h.params.clone());
                    }
                }
                archived.push(json!({ "name": source, "parameters": raw,
                    "native_parameters": if fallback { h.params } else { Vec::new() },
                    "losses": h.losses.iter().map(|l| json!({"code": l.code, "count": l.count, "message": l.message})).collect::<Vec<_>>() }));
            }
            Err(why) => {
                archived.push(json!({ "name": source, "status": "unread", "reason": why.message }))
            }
        }
    }
    let mut told = told(&report, &checked);
    told["details"]["source_user_parameters"] = json!(archived);
    told["details"]["reference_parameters_preserved"] = json!(preserved);
    if preserved > 0 {
        if let Some(items) = told["items"].as_array_mut() {
            items.push(json!({ "severity": "degraded", "title": "User parameters preserved as reference",
                "subject": "parameters", "code": "reference-user-parameters",
                "message": format!("{preserved} user parameters retained independently of unsupported history. Changing them does not change the imported solids. Original expressions and units are in the report.") }));
        }
    }
    if colors {
        let looks = status_colors::looks(&components, checked.outcome == Outcome::Checked);
        status_colors::apply(&mut json, &looks);
        // the legend after the items that say what the design holds
        if let Some(items) = told["items"].as_array_mut() {
            let at = items.iter().rposition(|i| i["code"] == "exact-solids" || i["code"] == "history-checked").map_or(0, |k| k + 1);
            items.insert(at, status_colors::item(&looks));
        }
    }
    let archive_parameters: usize = source_archives.iter().map(|a| a["parameters"].as_array().map_or(0, Vec::len)).sum();
    let archive_features: usize = source_archives.iter().map(|a| a["timeline"].as_array().map_or(0, Vec::len)).sum();
    // Attach only after all evaluations: source records must not enlarge the host's
    // bounded inspection replies during geometry verification.
    json["metadata"] = json.get("metadata").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
    json["metadata"]["io.github.threedetalki.fusion_import"] = json!({
        "format": 1, "status": "source_records_not_driving_geometry", "sources": source_archives,
    });
    told["details"]["preserved_source_records"] = json!({
        "parameters": archive_parameters, "features": archive_features,
        "metadata_key": "io.github.threedetalki.fusion_import", "status": "reference_only",
    });
    Ok(Given {
        json,
        report,
        told,
        checked,
    })
}

/// What [`history`] gives.
pub struct Historied {
    /// The report's `history`: `outcome` (`history`: every component with solid bodies
    /// holds its feature history; `partly`: some do; `solids`: none), `checked`, why it is
    /// not all history (`reason`, `what`, `message`: of the first component that is not),
    /// what the histories hold in all (`features`, `sketches`, `extrudes`, `params`, `loss`,
    /// `built`: the bodies SolidCraft measured of them, `stored`), `components` (each
    /// component with solid bodies: the same of it alone), `components_history`,
    /// `components_solids`, and `timelines_without_solid` (the components without a solid
    /// body whose timeline holds features: not imported).
    pub report: Value,
    /// The design with the histories, when a component holds one.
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

/// The highest id a design document holds (the STEP texts are not searched).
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

/// A design of the one component `name` that holds the history `h` and nothing else: what
/// SolidCraft builds of it is the component's bodies in its own space.
fn alone_document(name: &str, h: &History) -> Value {
    let written = design::write(design::Tree {
        components: vec![design::Component { name: name.to_string(), solids: Vec::new() }],
        occurrences: Vec::new(),
    });
    let mut json = written.json;
    let component = written.component_ids.first().copied().flatten().unwrap_or(1);
    json["features"] = Value::Array(h.written(highest(&json) + 1, component));
    json["params"] = Value::Array(h.params.clone());
    json
}

/// Bind exact source topology against each native prefix. An arc can span several edges.
pub fn bind_edges(name:&str,h:&mut History,host:&mut dyn Host)->Result<(),String> {
    let document=alone_document(name,h);
    let first=document["features"][0]["id"].as_u64().ok_or("native feature ids unavailable")?;
    let component=document["features"][0]["component"].as_u64().ok_or("native component id unavailable")?;
    bind_edges_at(name,h,host,first,component)
}

fn alone_document_at(name:&str,h:&History,first:u64,component:u64)->Value {
    let mut document=alone_document(name,h);
    document["components"][0]["id"]=json!(component);
    document["occurrences"][0]["component"]=json!(component);
    document["occurrences"][0]["id"]=json!(first+h.features.len() as u64+1);
    document["features"]=json!(h.written(first,component));document
}

fn bind_edges_at(name:&str,h:&mut History,host:&mut dyn Host,first:u64,component:u64)->Result<(),String> {
    let mut verified_seeds=BTreeSet::new();
    for index in 0..h.features.len() {
        if let Some(support)=h.sketch_faces.get(&index) {
            let selection=support.selection.clone();let mut prefix=alone_document_at(name,h,first,component);
            prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
            let mut bind=||->Result<(String,autodesk_core::geom::V3),String> {
                verify_seed(h,selection.body,index,&prefix,component,host,&mut verified_seeds)?;
                let reply=host.edges(&prefix,&format!("Fusion_{component}_{}",selection.body))?;
                if let Some((_,why))=not_built(&reply,&h.values){return Err(why);}
                selection.bind_plane(reply["faces"].as_array().ok_or("native support faces unavailable")?)
            };
            match bind() {
                Ok((face_name,at))=>{let stored=h.sketch_faces.get_mut(&index).unwrap();stored.face_name=face_name;stored.at=at;stored.names_first=first;},
                Err(why)=>{h.sketch_faces.remove(&index);h.losses.push(crate::structure::Loss {code:"sketch-plane-fixed",count:1,message:format!("native sketch {}: {why}; its saved plane is retained",index+1)});},
            }
        }
        if let Feature::CornerAnchor {anchor,..}=&h.features[index] {
            let mut anchor=anchor.clone();let mut prefix=alone_document_at(name,h,first,component);
            prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
            verify_seed(h,anchor.body,index,&prefix,component,host,&mut verified_seeds)?;
            let inspect=host.look(&mut |out|serde_json::to_writer(out,&prefix).map_err(std::io::Error::other))?;
            if let Some((_,why))=not_built(&inspect,&h.values){return Err(why);}
            let expected=format!("Fusion_{component}_{}",anchor.body);
            let body=inspect["bodies"].as_array().and_then(|bs|bs.iter().find(|b|b["name"]==expected)).ok_or("native corner body missing")?;
            let reply=host.edges(&prefix,&expected)?;
            anchor.bind(reply["edges"].as_array().ok_or("native corner edges missing")?,&body["bbox"])?;
            anchor.names_first=first;
            if let Feature::CornerAnchor {anchor:stored,..}=&mut h.features[index]{*stored=anchor;}
            continue;
        }
        if let Some(end)=h.extrude_ends.get(&index) {
            let selection=end.selection.clone();let mut prefix=alone_document_at(name,h,first,component);
            prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
            verify_seed(h,selection.body,index,&prefix,component,host,&mut verified_seeds)?;
            let reply=host.edges(&prefix,&format!("Fusion_{component}_{}",selection.body))?;
            if let Some((_,why))=not_built(&reply,&h.values){return Err(why);}
            let (face_name,at)=selection.bind_plane(reply["faces"].as_array().ok_or("native faces unavailable")?)?;
            let end=h.extrude_ends.get_mut(&index).unwrap();end.face_name=face_name;end.at=at;end.names_first=first;
        }
        if let Feature::Fillet {groups,..}=&h.features[index] {
            let groups=groups.clone();let mut prefix=alone_document_at(name,h,first,component);
            prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
            let mut bodies=BTreeMap::new();let mut bound:Vec<(autodesk_core::geom::V3,String,String)>=Vec::new();
            for (radius,selections) in groups {
                for selection in selections {
                    if !bodies.contains_key(&selection.body) {
                        verify_seed(h,selection.body,index,&prefix,component,host,&mut verified_seeds)?;
                        let reply=host.edges(&prefix,&format!("Fusion_{component}_{}",selection.body))?;
                        if let Some((_,why))=not_built(&reply,&h.values){return Err(why);}
                        bodies.insert(selection.body,reply["edges"].as_array().cloned().ok_or("native edges unavailable")?);
                    }
                    for (point,name) in selection.geometry.bind(&bodies[&selection.body])? {
                        if let Some((_,_,previous))=bound.iter().find(|(_,n,_)|*n==name) {
                            if previous!=&radius{return Err("one native fillet edge has conflicting radius parameters".into());}
                        } else {bound.push((point,name,radius.clone()));}
                    }
                }
            }
            if bound.is_empty(){return Err("no exact native fillet bindings".into());}
            if let Feature::Fillet {edges,edge_names,edge_radii,names_first,..}=&mut h.features[index] {
                *edges=bound.iter().map(|x|x.0).collect();*edge_names=bound.iter().map(|x|x.1.clone()).collect();
                *edge_radii=bound.into_iter().map(|x|x.2).collect();*names_first=first;
            }
            continue;
        }
        if let Feature::FaceProfile {selection,..}=&h.features[index] {
            let selection=selection.clone();let mut prefix=alone_document_at(name,h,first,component);
            prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
            verify_seed(h,selection.body,index,&prefix,component,host,&mut verified_seeds)?;
            let reply=host.edges(&prefix,&format!("Fusion_{component}_{}",selection.body))?;
            if let Some((_,why))=not_built(&reply,&h.values){return Err(why);}
            let (face_name,at)=selection.bind(reply["edges"].as_array().ok_or("native edges unavailable")?,
                reply["faces"].as_array().ok_or("native faces unavailable")?)?;
            if let Feature::FaceProfile {face_name:bound,at:point,names_first,..}=&mut h.features[index] {
                *bound=face_name;*point=at;*names_first=first;
            }
            continue;
        }
        let (selections,pattern_bodies)=match &h.features[index] {
            Feature::Chamfer {selections,..}=>(selections.clone(),vec![]),
            Feature::RectangularPattern {bodies,..} if !bodies.is_empty()=>(vec![],bodies.clone()),
            _=>continue};
        let mut prefix=alone_document_at(name,h,first,component);
        prefix["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(index);
        for body in pattern_bodies {
            verify_seed(h,body,index,&prefix,component,host,&mut verified_seeds)?;
        }
        if selections.is_empty() {continue;}
        let two=match &h.features[index] {Feature::Chamfer {two_distances,..}=>two_distances.clone(),_=>None};
        let mut bodies=BTreeMap::new();let mut bound=Vec::new();let mut side_flip=None;
        for (selected,selection) in selections.into_iter().enumerate() {
            if !bodies.contains_key(&selection.body) {
                // Before binding an output body, prove its creator built exactly one body.
                let expected=format!("Fusion_{component}_{}",selection.body);
                verify_seed(h,selection.body,index,&prefix,component,host,&mut verified_seeds)?;
                let reply=host.edges(&prefix,&expected)?;
                if let Some((_,why))=not_built(&reply,&h.values) {return Err(why);}
                bodies.insert(selection.body,(reply["edges"].as_array().cloned().ok_or("native edges unavailable")?,
                    reply["faces"].as_array().cloned().unwrap_or_default()));
            }
            let geometry=if let Some(&batch)=h.chamfer_batches.get(&index) {
                let previous:Vec<_>=(batch..index).filter_map(|k|match &h.features[k] {
                    Feature::Chamfer {selections,..}=>Some((*h.chamfer_sizes.get(&k)?,selections.clone())),_=>None}).collect();
                crate::compound::trim(&selection.geometry,selection.body,h.compound_corners.get(&batch).map(Vec::as_slice).unwrap_or(&[]),&previous)
            }else{selection.geometry.clone()};
            for edge in geometry.bind(&bodies[&selection.body].0)? {
                if let Some(two)=&two {
                    let pair=two.sides.get(selected).ok_or("two-distance source sides missing")?;
                    let flipped=crate::chamfer_sides::flip(pair,&edge.1,edge.0,&bodies[&selection.body].1)?;
                    if side_flip.is_some_and(|old|old!=flipped) {
                        return Err("two-distance selected edges need different native first sides; an atomic oriented edge set is required".into());
                    }
                    side_flip=Some(flipped);
                }
                if !bound.iter().any(|(_,name)|*name==edge.1) {bound.push(edge);}
            }
        }
        if bound.is_empty() {return Err("no exact native edge bindings".into());}
        if let Feature::Chamfer {edges,edge_names,names_first,two_distances,..}=&mut h.features[index] {
            if let Some(two)=two_distances {two.flip=side_flip.ok_or("two-distance native side choice missing")?;}
            *edges=bound.iter().map(|(point,_)|*point).collect();
            *edge_names=bound.into_iter().map(|(_,name)|name).collect();*names_first=first;
        }
    }
    Ok(())
}

fn verify_seed(h:&History,body:u64,before:usize,prefix:&Value,component:u64,
    host:&mut dyn Host,verified:&mut BTreeSet<u64>)->Result<(),String> {
    let creator=h.body_sources.get(&body).filter(|&&at|at<before)
        .ok_or("selected body has no unique earlier native creator")?;
    if verified.contains(&body) {return Ok(());}
    let mut seed=prefix.clone();seed["features"].as_array_mut().ok_or("native timeline unavailable")?.truncate(creator+1);
    let reply=host.look(&mut |out|serde_json::to_writer(out,&seed).map_err(std::io::Error::other))?;
    if let Some((_,why))=not_built(&reply,&h.values) {return Err(why);}
    let made=reply["bodies"].as_array().ok_or("native seed bodies unavailable")?;
    let expected=format!("Fusion_{component}_{body}");
    // More complicated multi-body provenance needs its own decoder.
    if made.len()!=1 || made[0]["name"].as_str()!=Some(&expected) {
        return Err("the selected single-body creator has ambiguous native outputs".into());
    }
    verified.insert(body);Ok(())
}

/// The design `solids` (the document of exact solids) with each history of `kept` (the
/// component's id and its history) in place of that component's import features, and their
/// parameters. `imports`: whether the import features of the other components stay.
/// The final check and delivered document both include them.
fn history_document(solids: &Value, kept: &[(u64, &History)], imports: bool) -> Option<Value> {
    let features = solids["features"].as_array()?;
    let mut next = highest(solids) + 1;
    let mut out = serde_json::Map::new();
    for (key, value) in solids.as_object()? {
        match key.as_str() {
            "features" => {
                let stays = |f: &&Value| f["type"] != "import" || (imports && !kept.iter().any(|(c, _)| f["component"].as_u64() == Some(*c)));
                let mut all: Vec<Value> = Vec::new();
                for (component, h) in kept {
                    all.extend(h.written(next, *component));
                    next += h.features.len() as u64;
                }
                // These histories only reference their own earlier operations. Build
                // them before unrelated imported bodies: the host's naming depth is
                // global, and imports must not exhaust native provenance first.
                all.extend(features.iter().filter(stays).cloned());
                out.insert(key.clone(), Value::Array(all));
            }
            "params" => {
                let mut params = Vec::new();
                for p in kept.iter().flat_map(|(_, h)| &h.params) {
                    match params.iter().find(|written: &&Value| written["name"] == p["name"]) {
                        Some(written) if *written != *p => return None,
                        Some(_) => {},
                        None => params.push(p.clone()),
                    }
                }
                out.insert(key.clone(), Value::Array(params));
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Some(Value::Object(out))
}

/// What SolidCraft said of a history it opened, when it does not stand as built: a feature
/// with an error or a warning, a parameter kept as typed without the file's value.
fn not_built(reply: &Value, values: &[(String, f64)]) -> Option<(&'static str, String)> {
    not_built_except_import_warnings(reply,values,&BTreeSet::new())
}

fn failed_feature<'a>(reply:&'a Value,imports:&BTreeSet<u64>)->Option<&'a Value> {
    let said=|v:&Value|v.as_str().is_some_and(|s|!s.is_empty());
    reply["timeline"].as_array().into_iter().flatten().find(|f|
        said(&f["error"]) || (said(&f["warning"]) && !f["id"].as_u64().is_some_and(|id|imports.contains(&id))))
}

/// Exact-solid imports have already passed `confirmed`, which permits healing
/// notices. Their warnings are not failures of a rebuilt history; errors still are.
fn not_built_except_import_warnings(reply:&Value,values:&[(String,f64)],imports:&BTreeSet<u64>)->Option<(&'static str,String)> {
    let failed = failed_feature(reply,imports).and_then(|f| {
        let said = [&f["error"], &f["warning"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty()))?;
        Some((f["name"].as_str().unwrap_or_default().to_string(), said.to_string()))
    });
    if let Some((name, said)) = failed {
        return Some(("history-rebuild", format!("SolidCraft does not build the feature {name} of the history ({said})")));
    }
    if let Some((name, error)) = reply["parameters"].as_array().into_iter().flatten().find_map(|p| {
        let error = p["error"].as_str().filter(|s| !s.is_empty())?;
        Some((p["name"].as_str().unwrap_or_default(), error))
    }) {
        return Some(("history-parameter", format!("SolidCraft does not evaluate the parameter {name} ({error})")));
    }
    let said = |name: &str| reply["parameters"].as_array().into_iter().flatten().find(|p| p["name"] == name).and_then(|p| p["value"].as_f64());
    let off = values.iter().find(|(name, value)| !said(name).is_some_and(|v| (v - value).abs() <= 1e-9 * value.abs().max(1.0)));
    off.map(|(name, value)| {
        let got = said(name).map_or("no value".to_string(), |v| v.to_string());
        ("history-parameter", format!("the parameter {name} is {value} in the file and SolidCraft gives it {got}"))
    })
}

/// Whether the bodies `got` of the opened design are the bodies `built` of each component's
/// history, each where a placement of its component has it: one body of its own for each,
/// with the volume, the area and the centre of mass moved by the placement.
fn placed(built: &[(&[Value], &[([[f64; 3]; 3], [f64; 3])])], got: &[Value]) -> bool {
    let mut free: Vec<&Value> = got.iter().collect();
    for (bodies, placements) in built {
        for (r, t) in placements.iter() {
            for b in bodies.iter() {
                let c: Vec<f64> = b["center_of_mass"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                if c.len() != 3 {
                    return false;
                }
                let moved: Vec<f64> = (0..3).map(|i| (0..3).map(|x| r[i][x] * c[x]).sum::<f64>() + t[i]).collect();
                let same = |g: &&Value| {
                    let relative = |key: &str| matches!((b[key].as_f64(), g[key].as_f64()), (Some(a), Some(b)) if (a - b).abs() <= REL * a.abs().max(1.0));
                    let at: Vec<f64> = g["center_of_mass"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                    relative("volume_mm3") && relative("area_mm2") && at.len() == 3 && at.iter().zip(&moved).all(|(a, b)| (a - b).abs() <= ABS)
                };
                match free.iter().position(same) {
                    Some(k) => {
                        free.swap_remove(k);
                    }
                    None => return false,
                }
            }
        }
    }
    free.is_empty()
}

/// A component of [`history`] with what was decided for it.
struct Decided {
    source_design: usize,
    component: u64,
    about: Value,
    /// Its history, while the component is to hold it.
    history: Option<History>,
    reference:Option<Vec<Value>>,
    /// What SolidCraft built of the history alone; `None`: it was not asked or did not answer.
    built: Option<Vec<Value>>,
    placements: Vec<([[f64; 3]; 3], [f64; 3])>,
}

impl Decided {
    fn refuse(&mut self, checked: bool, code: &str, what: &str, message: String, keep: bool) {
        self.about["checked"] = json!(checked);
        self.about["reason"] = json!(code);
        self.about["what"] = json!(what);
        self.about["message"] = json!(message);
        if !keep {
            self.history = None;
        }
        self.about["outcome"] = json!(if self.history.is_some() { "history" } else { "solids" });
    }
}

/// Decides for one component whether it holds its history: when the history was read, all
/// its stored bodies are in the design and measured, and the history alone, opened by
/// `host`, gives exactly those bodies.
fn decide(candidate: import::Candidate, host: &mut Option<&mut dyn Host>, keep: bool) -> Decided {
    let import::Candidate { source_design, component, name, history, left_out, stored, placements, .. } = candidate;
    let mut out = Decided {
        source_design,
        component,
        about: json!({ "name": name, "component": component, "outcome": "solids", "checked": false }),
        history: None,
        reference:stored.as_ref().map(|bodies|bodies.iter().map(|b|json!({
            "volume_mm3":b["volume"],"area_mm2":b["area"],"center_of_mass":b["center"]})).collect()),
        built: None,
        placements,
    };
    let mut h = match history {
        Ok(h) => h,
        Err(r) => {
            out.refuse(false, r.code, &r.what, r.message, false);
            return out;
        }
    };
    if left_out {
        out.refuse(false, "solids-left-out", "", "stored solids of the component are not carried over: there is nothing to check the history against".into(), false);
        return out;
    }
    let Some(want) = stored else {
        out.refuse(false, "solids-not-checked", "", "SolidCraft did not measure the stored solids: there is nothing to check the history against".into(), false);
        return out;
    };
    if want.is_empty() {
        out.refuse(false, "no-solid", "", "the component stores no solid body: there is nothing to check the history against".into(), false);
        return out;
    }
    let extrudes = h.features.iter().filter(|f| matches!(f, Feature::Extrude { .. }|Feature::CornerTrim {..})).count();
    for (key, value) in [("features", h.features.len()), ("sketches", h.sketches()), ("extrudes", extrudes), ("params", h.params.len())] {
        out.about[key] = json!(value);
    }
    out.about["loss"] = h.losses.iter().map(|l| json!({ "code": l.code, "count": l.count, "message": l.message })).collect();
    out.about["stored"] = json!(want.len());
    let values = h.values.clone();
    let Some(host) = host.as_mut() else {
        out.history = Some(h);
        out.refuse(false, "history-not-checked", "", "SolidCraft could not be asked whether the history gives the stored solids".into(), keep);
        return out;
    };
    if let Err(why)=bind_edges(&name,&mut h,*host) {
        out.history=Some(h);
        out.refuse(false,"history-edge-binding","",why,keep);
        return out;
    }
    let document=alone_document(&name,&h);
    out.history=Some(h);
    let reply = match host.look(&mut |out| serde_json::to_writer(out, &document).map_err(std::io::Error::other)) {
        Ok(reply) => reply,
        Err(why) => {
            out.refuse(false, "history-not-checked", "", format!("SolidCraft did not open the history ({why})"), keep);
            return out;
        }
    };
    if let Some((code, why)) = not_built(&reply, &values) {
        out.refuse(true, code, "", why, keep);
        return out;
    }
    let built: Vec<Value> = reply["bodies"].as_array().cloned().unwrap_or_default();
    let differ = compared(&want.iter().collect::<Vec<&Value>>(), &built);
    out.about["built"] = json!(built.len());
    out.built = Some(built);
    out.about["checked"] = json!(true);
    out.about["outcome"] = json!("history");
    if !differ.is_empty() {
        let what = differ.join(", ");
        out.refuse(true, "history-differs", &what, format!("the history does not give the solids the file stores: {what} not the same"), keep);
    }
    out
}

/// Decides, component by component, whether the design holds feature histories: a
/// component with solid bodies holds its history when [`decide`] says so (`histories`: the
/// components of the design `solids`, its document of exact solids), the others keep their
/// exact solids. The design with the histories is then opened once more: each built body
/// must stand where the file places its component, or every component keeps its solids.
/// `keep` (the option `content` = `history`): a history that was read is given although it
/// differs or is not checked.
pub fn history(histories: Vec<import::Candidate>, solids: &Value, mut host: Option<&mut dyn Host>, keep: bool) -> Historied {
    let no = |code: &str, what: &str, message: String| Historied {
        report: json!({ "outcome": "solids", "checked": false, "reason": code, "what": what, "message": message,
                        "components": [], "components_history": 0, "components_solids": 0 }),
        document: None,
    };
    // the design's own refusal, for a design without a solid body
    let own = histories.first().and_then(|c| c.history.as_ref().err().cloned());
    let read = !histories.is_empty();
    // components without a solid body hold no history; their timelines are named
    let mut idle: Vec<String> = Vec::new();
    let mut all: Vec<Decided> = Vec::new();
    for candidate in histories {
        if candidate.bodies == 0 && !candidate.left_out {
            if !matches!(&candidate.history, Err(r) if r.code == "no-features") {
                idle.push(candidate.name);
            }
            continue;
        }
        all.push(decide(candidate, &mut host, keep));
    }
    if all.is_empty() {
        return match (own, read) {
            (Some(r), _) => no(r.code, &r.what, r.message),
            (None, true) => no("no-solid", "", "the design stores no solid body: there is nothing to check the history against".into()),
            (None, false) => no("history-not-read", "", "the design's history was not read".into()),
        };
    }
    // Preserve source parameter identity across component histories, with separate
    // namespaces for member designs of an F3Z.
    let mut names = crate::history::ParameterNames::default();
    for d in &mut all {
        if let Some(h) = &mut d.history {
            let before = h.losses.len();
            h.in_design(d.source_design, &mut names);
            for l in &h.losses[before..] {
                if let Some(loss) = d.about["loss"].as_array_mut() {
                    loss.push(json!({ "code": l.code, "count": l.count, "message": l.message }));
                }
            }
        }
    }
    let write = |all: &[Decided], imports: bool| {
        let kept: Vec<(u64, &History)> = all.iter().filter_map(|d| Some((d.component, d.history.as_ref()?))).collect();
        match kept.is_empty() {
            true => None,
            false => history_document(solids, &kept, imports),
        }
    };
    // Check the delivered mixed document, with every confirmed body in its placement.
    let mut whole: Option<(bool, &'static str, &str, String)> = None;
    'verify: loop {
    // Native face piece names can depend on final feature ids. A component that
    // fails is removed before subsequent ids are assigned or the design is checked.
    if let Some(host)=host.as_mut() {
        let mut next=highest(solids)+1;
        for d in &mut all {
            let Some(h)=&mut d.history else{continue};
            let name=d.about["name"].as_str().unwrap_or_default().to_string();
            if let Err(why)=bind_edges_at(&name,h,*host,next,d.component) {
                d.refuse(false,"history-edge-binding","",why,keep);
            }
            if let Some(h)=&d.history {next+=h.features.len() as u64;}
        }
    }

    let asked = all.iter().any(|d| d.history.is_some()) && all.iter().all(|d| d.history.is_none() || d.built.is_some());
    if let (true, Some(host)) = (asked, host.as_mut()) {
        match write(&all, true) {
            None => whole = Some((false, "history-not-written", "", "the design's history could not be written".into())),
            Some(document) => match host.look(&mut |out| serde_json::to_writer(out, &document).map_err(std::io::Error::other)) {
                Err(why) => whole = Some((false, "history-not-checked", "", format!("SolidCraft did not open the design with its histories ({why})"))),
                Ok(reply) => {
                    let values: Vec<(String, f64)> = all.iter().filter_map(|d| d.history.as_ref()).flat_map(|h| h.values.iter().cloned()).collect();
                    let built: Vec<(&[Value], &[([[f64; 3]; 3], [f64; 3])])> = all
                        .iter()
                        .filter_map(|d| Some((d.reference.as_deref()?, d.placements.as_slice())))
                        .collect();
                    let bodies: Vec<Value> = reply["bodies"].as_array().cloned().unwrap_or_default();
                    let imports:BTreeSet<_>=document["features"].as_array().into_iter().flatten()
                        .filter(|f|f["type"]=="import").filter_map(|f|f["id"].as_u64()).collect();
                    if let Some((code, why)) = not_built_except_import_warnings(&reply, &values,&imports) {
                        if !keep && code=="history-rebuild" {
                            let failed=failed_feature(&reply,&imports);
                            let component=failed.and_then(|f|f["id"].as_u64()).and_then(|id|
                                document["features"].as_array()?.iter().find(|f|f["id"].as_u64()==Some(id))?["component"].as_u64());
                            if let Some(d)=component.and_then(|id|all.iter_mut().find(|d|d.component==id && d.history.is_some())) {
                                d.refuse(true,code,"",why,false);
                                continue 'verify;
                            }
                        }
                        whole = Some((true, code, "", why));
                    } else if !placed(&built, &bodies) {
                        whole = Some((true, "history-differs", "placed bodies", "the histories, placed in the design, do not give the bodies where the file has them".into()));
                    }
                }
            },
        }
    }
    break;
    }
    if let Some((checked, code, what, message)) = whole {
        // a history kept by the option alone has its own reason already
        for d in all.iter_mut().filter(|d| d.history.is_some() && d.about["reason"].is_null()) {
            d.refuse(checked, code, what, message.clone(), keep);
        }
        if !keep {
            for d in &mut all {
                d.history = None;
                d.about["outcome"] = json!("solids");
            }
        }
    }
    let document = write(&all, true);
    if document.is_none() {
        for d in all.iter_mut().filter(|d| d.history.is_some()) {
            d.refuse(false, "history-not-written", "", "the design's history could not be written".into(), false);
        }
    }
    let kept: Vec<&Decided> = all.iter().filter(|d| d.history.is_some()).collect();
    let sum = |key: &str| kept.iter().map(|d| d.about[key].as_u64().unwrap_or(0)).sum::<u64>();
    let mut loss: Vec<Value> = Vec::new();
    for l in kept.iter().flat_map(|d| d.about["loss"].as_array().into_iter().flatten()) {
        match loss.iter_mut().find(|x| x["code"] == l["code"]) {
            Some(x) => x["count"] = json!(x["count"].as_u64().unwrap_or(0) + l["count"].as_u64().unwrap_or(0)),
            None => loss.push(l.clone()),
        }
    }
    let mut about = json!({
        "outcome": match kept.len() {
            0 => "solids",
            n if n == all.len() => "history",
            _ => "partly",
        },
        "checked": match kept.is_empty() {
            true => all.iter().any(|d| d.about["checked"] == true),
            false => kept.iter().all(|d| d.about["checked"] == true),
        },
        "components_history": kept.len(),
        "components_solids": all.len() - kept.len(),
        "features": sum("features"), "sketches": sum("sketches"), "extrudes": sum("extrudes"),
        "params": kept.iter().filter_map(|d| d.history.as_ref())
            .flat_map(|h| h.params.iter().filter_map(|p| p["name"].as_str()))
            .collect::<BTreeSet<_>>().len(),
        "built": sum("built"), "stored": sum("stored"),
        "loss": loss,
        "timelines_without_solid": idle,
    });
    // why it is not all history, checked: a history kept by the option first, then the
    // first component that keeps its solids
    let why = kept.iter().find(|d| !d.about["reason"].is_null()).copied().or(all.iter().find(|d| d.history.is_none()));
    if let Some(d) = why {
        for key in ["reason", "what", "message"] {
            about[key] = d.about[key].clone();
        }
    }
    about["components"] = all.iter().map(|d| d.about.clone()).collect();
    Historied { report: about, document }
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
        "sketch-pinned-dependencies" => ("Pinned point dependencies retained as saved coordinates", "point", "degraded"),
        "sketch-rules-unread" => ("Sketch rule graph retained as fixed geometry", "sketch", "degraded"),
        "sketch-plane-fixed" => ("Sketch support retained as a saved plane", "sketch", "degraded"),
        "profile-fixed-picks" => ("Profile selections retained as fixed points", "profile", "degraded"),
        "parameters-of-sketches" => ("Parameters of sketch dimensions not imported", "parameter", "dropped"),
        "parameter-value" => ("Parameter expression replaced by its value", "parameter", "degraded"),
        "parameter-renamed" => ("Parameter renamed", "parameter", "degraded"),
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
    let why = about["message"].as_str().unwrap_or_default();
    let parts: Vec<&Value> = about["components"].as_array().into_iter().flatten().collect();
    let with = |history: bool, reason: bool, checked: Option<bool>| -> Vec<&Value> {
        let is = |c: &&&Value| {
            (c["outcome"] == "history") == history
                && (!history || c["reason"].is_null() != reason)
                && checked.is_none_or(|k| (c["checked"] == true) == k)
        };
        parts.iter().filter(is).copied().collect()
    };
    let (clean, differing, unchecked, solid) = (with(true, false, None), with(true, true, Some(true)), with(true, true, Some(false)), with(false, false, None));
    let kept = clean.len() + differing.len() + unchecked.len();
    let is_history = kept > 0;
    let names = |of: &[&Value]| of.iter().map(|c| c["name"].as_str().unwrap_or_default()).collect::<Vec<&str>>().join(", ");
    let of_all = match parts.len() {
        1 => String::new(),
        all => format!("{kept} of the {all} components with solid bodies: "),
    };
    if is_history {
        let holds = format!(
            "{} and {} with {}",
            counted(about["sketches"].as_u64().unwrap_or(0), "sketch"),
            counted(about["extrudes"].as_u64().unwrap_or(0), "extrude"),
            counted(about["params"].as_u64().unwrap_or(0), "parameter"),
        );
        let first = |of: &[&Value]| of.first().and_then(|c| c["message"].as_str()).unwrap_or_default().to_string();
        match parts.len() {
            1 if !clean.is_empty() => items.push(item("info", "Feature history, checked", "feature history", &format!("The design holds its feature history ({holds}), editable. SolidCraft built it and it gives exactly the solids the Fusion file stores: body count, volume, area, bounding box and centre of mass of {}", counted(about["stored"].as_u64().unwrap_or(0), "solid")), "history-checked")),
            1 if !differing.is_empty() => items.push(item("degraded", "Feature history kept although it differs", "feature history", &format!("The design holds its feature history ({holds}) because the option Content asks for it: {why}. The default gives the exact solids instead"), "history-kept")),
            1 => items.push(item("degraded", "Feature history not checked", "feature history", &format!("The design holds its feature history ({holds}) because the option Content asks for it, unchecked: {why}"), "history-unchecked")),
            _ => {
                if !clean.is_empty() {
                    items.push(item("info", "Feature history, checked", &counted(clean.len() as u64, "component"), &format!("{} hold their feature history, editable ({of_all}{holds} in all): {}. SolidCraft built the history of each and it gives exactly the solids the Fusion file stores for it (body count, volume, area, bounding box and centre of mass), and each built body stands where the file places its component", counted(clean.len() as u64, "component"), names(&clean)), "history-checked"));
                }
                if !differing.is_empty() {
                    items.push(item("degraded", "Feature history kept although it differs", &counted(differing.len() as u64, "component"), &format!("{} hold their feature history because the option Content asks for it: {}. The first: {}. The default gives the exact solids instead", counted(differing.len() as u64, "component"), names(&differing), first(&differing)), "history-kept"));
                }
                if !unchecked.is_empty() {
                    items.push(item("degraded", "Feature history not checked", &counted(unchecked.len() as u64, "component"), &format!("{} hold their feature history because the option Content asks for it, unchecked: {}. The first: {}", counted(unchecked.len() as u64, "component"), names(&unchecked), first(&unchecked)), "history-unchecked"));
                }
            }
        }
        for l in about["loss"].as_array().into_iter().flatten() {
            let code = l["code"].as_str().unwrap_or_default();
            let (title, noun, severity) = history_title(code);
            items.push(item(severity, title, &counted(l["count"].as_u64().unwrap_or(0), noun), &sentence(l["message"].as_str().unwrap_or_default()), code));
        }
        if !solid.is_empty() {
            // by reason, the most components first
            let mut by: Vec<(&str, Vec<&str>)> = Vec::new();
            for c in &solid {
                let (message, name) = (c["message"].as_str().unwrap_or_default(), c["name"].as_str().unwrap_or_default());
                match by.iter_mut().find(|x| x.0 == message) {
                    Some(x) => x.1.push(name),
                    None => by.push((message, vec![name])),
                }
            }
            by.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
            let said: Vec<String> = by.iter().map(|(message, of)| format!("{} ({message})", of.join(", "))).collect();
            items.push(item("dropped", "Exact solids, no feature history", &counted(solid.len() as u64, "component"), &format!("{} hold the exact solids stored in the Fusion file, not their feature history: {}", counted(solid.len() as u64, "component"), said.join("; ")), "exact-solids"));
        }
        let idle: Vec<&str> = about["timelines_without_solid"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !idle.is_empty() {
            items.push(item("dropped", "Timeline of a component without a solid body", &counted(idle.len() as u64, "component"), &format!("The timelines of the components that hold no solid body are not imported: {}", idle.join(", ")), "timeline-without-solid"));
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
    let as_stored = differing.is_empty() && unchecked.is_empty();
    let summary = match (is_history, as_stored, solid.is_empty()) {
        (true, true, true) => format!("Fusion design with its feature history, checked against the stored solids: {holds}; {left}"),
        (true, true, false) => format!("Fusion design with the feature history of {kept} of {} components, checked against the stored solids, the others as exact solids: {holds}; {left}", parts.len()),
        (true, false, _) => format!("Fusion design with its feature history, NOT the stored solids (option Content): {holds}; {left}"),
        (false, ..) => format!("Fusion design as exact solids, no feature history: {holds}; {said}; {left}"),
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
            "design": match (&checked.outcome, is_history, as_stored, solid.is_empty()) {
                (_, true, true, true) => "history",
                (_, true, true, false) => "history of some components, exact solids of the others",
                (_, true, false, _) => "history, not the stored solids",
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
    use crate::history::Refusal;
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
        /// What the design with the histories gives, when not the bodies as they are.
        whole: Option<Value>,
        asked: usize,
        /// The last design opened.
        last: Value,
    }

    impl Host for Builds {
        fn look(&mut self, design: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>) -> Result<Value, String> {
            let mut bytes = Vec::new();
            design(&mut bytes).map_err(|e| e.to_string())?;
            let design: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            self.asked += 1;
            // The final check includes the exact solids of unsupported components.
            let features = design["features"].as_array().unwrap();
            // a component alone is a design of its own, named as the component
            let alone = design["name"] != "the design";
            if alone {assert!(features.iter().all(|f| f["type"] != "import"));}
            self.last = design;
            let timeline = json!([{ "name": "Sketch1", "error": null }, { "name": "Extrude1", "error": self.error }]);
            let bodies = match (alone, &self.whole) {
                (false, Some(whole)) => whole.clone(),
                _ => self.bodies.clone(),
            };
            Ok(json!({ "timeline": timeline, "parameters": self.parameters, "bodies": bodies }))
        }
    }

    fn a_history() -> History {
        History {
            parameter_ids: BTreeMap::new(),
            sketch_planes: BTreeMap::new(),sketch_faces:BTreeMap::new(),
            body_sources: BTreeMap::new(),
            extrude_ends:BTreeMap::new(),extrude_profiles:BTreeMap::new(),
            chamfer_batches:BTreeMap::new(),chamfer_sizes:BTreeMap::new(),compound_corners:BTreeMap::new(),
            params: vec![json!({ "name": "d2", "expr": "2 mm", "unit": "mm" })],
            values: vec![("d2".into(), 2.0)],
            features: vec![
                Feature::Sketch { name: "Sketch1".into(), plane: None, sketch: json!({ "points": [], "curves": [], "constraints": [] }) },
                Feature::Extrude { name: "Extrude1".into(), sketch: 0, points: vec![[1.0, 1.0]], distance: "d2".into(), positive: true, symmetric: false, operation: "new_body" },
            ],
            losses: vec![crate::structure::Loss { code: "sketch-fixed", count: 1, message: "fixed".into() }],
        }
    }

    const UNIT: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn stored() -> Value {
        json!({ "volume": 8.0, "area": 24.0, "center": [1.0, 1.0, 1.0], "bbox": [[0.0, 0.0, 0.0], [2.0, 2.0, 2.0]] })
    }

    fn built(volume: f64, at: [f64; 3]) -> Value {
        json!({ "volume_mm3": volume, "area_mm2": 24.0, "center_of_mass": at, "bbox": { "min": [0.0, 0.0, 0.0], "max": [2.0, 2.0, 2.0] } })
    }

    fn candidate(component: u64, name: &str, history: Result<History, Refusal>) -> import::Candidate {
        import::Candidate {
            source_design: 0,
            component,
            name: name.into(),
            history,
            bodies: 1,
            left_out: false,
            stored: Some(vec![stored()]),
            placements: vec![(UNIT, [0.0; 3])],
        }
    }

    #[test]
    fn host_inspection_parameters_are_checked_including_errors_and_missing_values() {
        let values = vec![("depth".into(), 2.0)];
        let mut reply = inspection_reply(
            json!({"timeline": [], "params": [{"name": "depth", "value": 2.0, "error": null}]}),
            json!({"bodies": []}));
        assert!(not_built(&reply, &values).is_none());
        reply["parameters"][0]["error"] = json!("undefined parameter");
        assert_eq!(not_built(&reply, &values).unwrap().0, "history-parameter");
        reply["parameters"] = json!([]);
        assert_eq!(not_built(&reply, &values).unwrap().0, "history-parameter");
    }

    #[test]
    fn confirmed_import_healing_does_not_hide_a_native_warning_or_any_error() {
        let imports=[7].into();
        let mut reply=json!({"timeline":[{"id":7,"name":"Stored solid","warning":"seam edges added"},
            {"id":8,"name":"Chamfer"}],"parameters":[]});
        assert!(not_built_except_import_warnings(&reply,&[],&imports).is_none());
        reply["timeline"][1]["warning"]=json!("edge recovered by geometry");
        assert_eq!(failed_feature(&reply,&imports).unwrap()["id"],8);
        assert!(not_built_except_import_warnings(&reply,&[],&imports).is_some());
        reply["timeline"][0]["error"]=json!("solid could not be read");
        assert_eq!(failed_feature(&reply,&imports).unwrap()["id"],7);
        assert!(not_built_except_import_warnings(&reply,&[],&imports).is_some());
    }

    #[test]
    fn an_assembly_feature_failure_keeps_other_components_verified_histories() {
        struct OneFails;
        impl Host for OneFails {
            fn look(&mut self,write:&mut dyn FnMut(&mut dyn Write)->std::io::Result<()>)->Result<Value,String> {
                let mut bytes=Vec::new();write(&mut bytes).unwrap();let document:Value=serde_json::from_slice(&bytes).unwrap();
                let features=document["features"].as_array().unwrap();
                let whole=document["name"]=="the design";
                let timeline:Vec<_>=features.iter().map(|f|json!({"id":f["id"],"name":f["name"],
                    "error":if whole && f["component"]==2 && f["type"]=="extrude" {Some("lost edge after assembly insertion")}else{None}})).collect();
                let count=features.iter().filter(|f|f["type"]=="extrude" || f["type"]=="import").count();
                let parameters:Vec<_>=document["params"].as_array().unwrap().iter().map(|p|json!({"name":p["name"],"value":2.})).collect();
                Ok(json!({"timeline":timeline,"parameters":parameters,"bodies":(0..count).map(|_|built(8.,[1.;3])).collect::<Vec<_>>()}))
            }
        }
        let solids=json!({"format":design::FORMAT,"name":"the design","params":[],"features":[
            {"type":"import","id":7,"component":1,"step":"ISO"},{"type":"import","id":8,"component":2,"step":"ISO"}],
            "components":[{"id":1,"name":"First","parent":0},{"id":2,"name":"Second","parent":0}],"occurrences":[]});
        let got=history(vec![candidate(1,"First",Ok(a_history())),candidate(2,"Second",Ok(a_history()))],&solids,Some(&mut OneFails),false);
        assert_eq!(got.report["components_history"],1);assert_eq!(got.report["components_solids"],1);
        assert_eq!(got.report["components"][0]["outcome"],"history");
        assert_eq!(got.report["components"][1]["reason"],"history-rebuild");
        let document=got.document.unwrap();let features=document["features"].as_array().unwrap();
        assert!(features.iter().any(|f|f["type"]=="import" && f["component"]==2));
        assert!(!features.iter().any(|f|f["type"]=="import" && f["component"]==1));
    }

    #[test]
    fn shared_source_parameters_are_written_once_for_the_whole_assembly() {
        let mut first = a_history();
        first.parameter_ids.insert("d2".into(), 99);
        let mut names = crate::history::ParameterNames::default();
        let mut second = first.clone();
        first.in_design(0, &mut names);
        second.in_design(0, &mut names);
        let solids = json!({"params": [], "features": [], "components": []});
        let document = history_document(&solids, &[(1, &first), (2, &second)], true).unwrap();
        assert_eq!(document["params"], json!([{"name": "d2", "expr": "2 mm", "unit": "mm"}]));
        let extrudes: Vec<_> = document["features"].as_array().unwrap().iter()
            .filter(|f| f["type"] == "extrude").collect();
        assert_eq!(extrudes.len(), 2);
        assert!(extrudes.iter().all(|f| f["extent"]["distance"] == "d2"));

        // An inconsistent canonical definition must refuse document assembly.
        second.params[0]["expr"] = json!("3 mm");
        assert!(history_document(&solids, &[(1, &first), (2, &second)], true).is_none());
    }

    struct Native {cli:String,folder:std::path::PathBuf}
    impl Native {
        fn query(&self,document:&Value,commands:Value)->Result<Value,String> {
            let input=self.folder.join("prefix.document.json");let script=self.folder.join("query.json");let output=self.folder.join("reply.json");
            std::fs::write(&input,document.to_string()).map_err(|e|e.to_string())?;
            std::fs::write(&script,commands.to_string()).map_err(|e|e.to_string())?;
            let _=std::fs::remove_file(&output);
            let result=std::process::Command::new(&self.cli).env("RUST_LOG","warn").arg("--plugins-dir").arg(self.folder.join("plugins"))
                .arg("run").arg(&script).arg("--in").arg(&input).arg("--results").arg("--quiet").arg("--json-out").arg(&output).output().map_err(|e|e.to_string())?;
            if !result.status.success() {return Err(String::from_utf8_lossy(&result.stderr).into_owned());}
            serde_json::from_slice(&std::fs::read(output).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
        }
    }
    impl Host for Native {
        fn look(&mut self,write:&mut dyn FnMut(&mut dyn Write)->std::io::Result<()>)->Result<Value,String> {
            let mut bytes=Vec::new();write(&mut bytes).map_err(|e|e.to_string())?;
            let document=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
            let mut r=self.query(&document,json!([
                {"command":"document.inspect","params":{"bodies":false,"sketches":false}},
                {"command":"inspect.measure","params":{}}]))?;
            Ok(inspection_reply(r[0].take(),r[1].take()))
        }
        fn edges(&mut self,document:&Value,body:&str)->Result<Value,String> {
            let r=self.query(document,json!([
                {"command":"document.inspect","params":{"bodies":false,"sketches":false}},
                {"command":"model.edges","params":{"body":body}},
                {"command":"model.faces","params":{"body":body}}]))?;
            Ok(json!({"edges":r[1]["edges"],"faces":r[2]["faces"],"timeline":r[0]["timeline"],"parameters":r[0]["params"]}))
        }
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks supported sketch planes and their boundary helpers after upstream height edits"]
    fn face_supported_sketch_and_projected_boundary_follow_upstream_height() {
        use crate::{history::FaceAttachment,face_binding::Selection,edge_binding::Geometry};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();let folder=std::env::temp_dir().join(format!("fusion-sketch-support-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[10.,0.],[10.,8.],[0.,8.]];let frame=[[0.,0.,5.],[1.,0.,0.],[0.,1.,0.]];
        let boundary=(0..4).map(|i|Geometry::Line {a:[points[i][0],points[i][1],5.],b:[points[(i+1)%4][0],points[(i+1)%4][1],5.]}).collect();
        let mut h=History {params:vec![json!({"name":"height","expr":"5 mm","unit":"mm"})],body_sources:[(900,1)].into(),
            sketch_faces:[(2,FaceAttachment {selection:Selection {body:900,plane:frame,boundary},face_name:String::new(),at:[0.;3],names_first:0})].into(),features:vec![
                Feature::Sketch {name:"Base".into(),plane:None,sketch:json!({"points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
                    "curves":(0..4).map(|i|json!({"type":"line","id":format!("l{i}"),"a":i,"b":(i+1)%4})).collect::<Vec<_>>(),"constraints":[]})},
                Feature::Extrude {name:"Box".into(),sketch:0,points:vec![[5.,4.]],distance:"height".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::Sketch {name:"Pocket on top".into(),plane:Some(frame),sketch:json!({"points":[{"id":"origin","pos":[0.,0.],"fixed":true},{"id":"p1","pos":[5.,4.],"fixed":true}],
                    "curves":[{"id":"c1","type":"circle","c":1,"r":1.}],"constraints":[]})},
                Feature::SketchBoundary {name:"Pocket boundary".into(),source:2,curves:vec!["c1".into()]},
                Feature::Extrude {name:"Pocket".into(),sketch:3,points:vec![],distance:"2 mm".into(),positive:false,symmetric:false,operation:"cut"}],..History::default()};
        bind_edges_at("Sketch support",&mut h,&mut host,500,37).unwrap();assert_eq!(h.sketch_faces[&2].face_name,"F501:top");
        for height in [5.,7.] {
            h.params[0]["expr"]=json!(format!("{height} mm"));let doc=alone_document_at("Sketch support",&h,500,37);assert_eq!(doc["features"][2]["plane"],doc["features"][3]["plane"]);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&doc).map_err(std::io::Error::other)).unwrap();assert!(not_built(&reply,&[]).is_none(),"{reply}");
            let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);let b=&bodies[0];assert_eq!(b["closed"],true);let removed=2.*std::f64::consts::PI;let volume=80.*height-removed;
            assert!((b["volume_mm3"].as_f64().unwrap()-volume).abs()<1e-6,"{reply}");let z=(40.*height*height-removed*(height-1.))/volume;assert!((b["center_of_mass"][2].as_f64().unwrap()-z).abs()<1e-6,"{reply}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks isolated associative boundaries in subdivided sketches"]
    fn projected_boundary_follows_radius_and_plane_without_selecting_sketch_subregions() {
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-boundary-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let mut h=History {params:[("radius",5.),("offset",10.),("depth",3.)].map(|(n,v)|json!({"name":n,"expr":format!("{v} mm"),"unit":"mm"})).to_vec(),
            sketch_planes:[(1,0)].into(),features:vec![
                Feature::WorkPlane {name:"Plane".into(),base:[[0.;3],[1.,0.,0.],[0.,1.,0.]],distance:"offset".into()},
                Feature::Sketch {name:"Circle crossed by two other lines".into(),plane:None,sketch:json!({
                    "points":[{"id":"origin","pos":[0.,0.],"fixed":true},{"id":"p1","pos":[-7.,-1.],"fixed":true},
                        {"id":"p2","pos":[7.,-1.],"fixed":true},{"id":"p3","pos":[-7.,1.],"fixed":true},{"id":"p4","pos":[7.,1.],"fixed":true}],
                    "curves":[{"id":"c1","type":"circle","c":0,"r":5.},{"id":"l1","type":"line","a":1,"b":2},{"id":"l2","type":"line","a":3,"b":4}],
                    "constraints":[{"id":"r1","type":"radius","c":0,"value":5.,"param":"radius"}]})},
                Feature::SketchBoundary {name:"Whole source boundary".into(),source:1,curves:vec!["c1".into()]},
                Feature::Extrude {name:"Cylinder".into(),sketch:2,points:vec![],distance:"depth".into(),positive:true,symmetric:false,operation:"new_body"}],..History::default()};
        h.distinct(&mut ["radius".to_string()].into());
        for (radius,offset,depth) in [(5.,10.,3.),(6.,10.,3.),(5.,20.,3.),(5.,10.,4.)] {
            for (p,v) in h.params.iter_mut().zip([radius,offset,depth]){p["expr"]=json!(format!("{v} mm"));}
            let doc=alone_document_at("Boundary",&h,500,37);
            assert_eq!(doc["features"][2]["plane"],doc["features"][1]["plane"]);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&doc).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);let b=&bodies[0];assert_eq!(b["closed"],true);
            assert!((b["volume_mm3"].as_f64().unwrap()-std::f64::consts::PI*radius*radius*depth).abs()<1e-6,"{reply}");
            assert!((b["center_of_mass"][2].as_f64().unwrap()-offset-depth/2.).abs()<1e-6,"{reply}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; proves both independent setback edits, source flip and feature relocation by analytic mass properties"]
    fn two_distance_chamfer_keeps_both_setbacks_on_their_source_sides() {
        use autodesk_core::brep::{FusionEdgeSide,Surface};
        use crate::{chamfer_sides::TwoDistances,edge_binding::{Geometry,Selection}};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-two-setbacks-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[100.,0.],[100.,200.],[0.,200.]];
        let top=FusionEdgeSide {surface:Surface::Plane {origin:[0.,0.,30.],normal:[0.,0.,1.],u:[1.,0.,0.]},forward:true,coedge_reversed:false};
        let front=FusionEdgeSide {surface:Surface::Plane {origin:[0.;3],normal:[0.,-1.,0.],u:[1.,0.,0.]},forward:true,coedge_reversed:true};
        for (source_flip,initial_second) in [(false,2.),(false,5.),(true,2.),(true,5.)] {
            let mut h=History {params:[("d1",2.),("d2",initial_second),("height",30.)].map(|(n,v)|json!({"name":n,"expr":format!("{v} mm"),"unit":"mm"})).to_vec(),
                body_sources:[(900,1)].into(),features:vec![
                    Feature::Sketch {name:"Rectangle".into(),plane:None,sketch:json!({
                        "points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
                        "curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i,"b":(i+1)%4})).collect::<Vec<_>>(),"constraints":[]})},
                    Feature::Extrude {name:"Box".into(),sketch:0,points:vec![[50.,100.]],distance:"height".into(),positive:true,symmetric:false,operation:"new_body"},
                    Feature::Chamfer {name:"Two setbacks".into(),edges:vec![],distance:"d1".into(),
                        two_distances:Some(TwoDistances {distance:"d2".into(),tangent_chain:false,sides:vec![if source_flip {[front.clone(),top.clone()]}else{[top.clone(),front.clone()]}],flip:false}),
                        selections:vec![Selection {body:900,geometry:Geometry::Line {a:[0.,0.,30.],b:[100.,0.,30.]}}],edge_names:vec![],names_first:0}],..History::default()};
            bind_edges("Two setbacks",&mut h,&mut host).unwrap();
            h.distinct(&mut ["d1".to_string(),"d2".to_string()].into());
            bind_edges_at("Two setbacks",&mut h,&mut host,1025,37).unwrap();
            for (d1,d2,height) in [(2.,5.,30.),(3.,5.,30.),(2.,6.,30.),(2.,2.,30.),(2.,5.,35.)] {
                for (p,v) in h.params.iter_mut().zip([d1,d2,height]) {p["expr"]=json!(format!("{v} mm"));}
                let doc=alone_document_at("Two setbacks",&h,1025,37);
                assert_eq!(doc["features"][2]["flip"],source_flip);assert_eq!(doc["features"][2]["distance2"],h.params[1]["name"]);
                let reply=host.look(&mut |out|serde_json::to_writer(out,&doc).map_err(std::io::Error::other)).unwrap();
                assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);let b=&bodies[0];assert_eq!(b["closed"],true);
                let (width,drop)=if source_flip {(d2,d1)}else{(d1,d2)};
                let removed=50.*width*drop;let total=20000.*height;let volume=total-removed;
                assert!((b["volume_mm3"].as_f64().unwrap()-volume).abs()<1e-5,"{reply}");
                for (i,want) in [(1,(total*100.-removed*width/3.)/volume),(2,(total*height/2.-removed*(height-drop/3.))/volume)] {
                    assert!((b["center_of_mass"][i].as_f64().unwrap()-want).abs()<1e-6,"{reply}");
                }
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; proves circular two-distance chamfers and flips against analytic cylinder/frustum mass"]
    fn two_distance_circular_chamfer_keeps_the_radial_and_axial_parameters() {
        use autodesk_core::brep::{FusionEdgeSide,Surface};
        use crate::{chamfer_sides::TwoDistances,edge_binding::{Geometry,Selection}};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-circular-setbacks-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let top=FusionEdgeSide {surface:Surface::Plane {origin:[0.,0.,20.],normal:[0.,0.,1.],u:[1.,0.,0.]},forward:true,coedge_reversed:false};
        let side=FusionEdgeSide {surface:Surface::Cone {centre:[0.;3],axis:[0.,0.,1.],major:[1.,0.,0.],radius:10.,ratio:1.,sine:0.,cosine:1.},forward:true,coedge_reversed:true};
        for source_flip in [false,true] {
            let mut h=History {params:[("d1",2.),("d2",5.),("height",20.)].map(|(n,v)|json!({"name":n,"expr":format!("{v} mm"),"unit":"mm"})).to_vec(),
                body_sources:[(900,1)].into(),features:vec![
                    Feature::Sketch {name:"Circle".into(),plane:None,sketch:json!({"points":[{"id":"o","pos":[0.,0.],"fixed":true}],
                        "curves":[{"id":"circle","type":"circle","c":0,"r":10.}],"constraints":[]})},
                    Feature::Extrude {name:"Cylinder".into(),sketch:0,points:vec![[0.,0.]],distance:"height".into(),positive:true,symmetric:false,operation:"new_body"},
                    Feature::Chamfer {name:"Circular setbacks".into(),edges:vec![],distance:"d1".into(),
                        two_distances:Some(TwoDistances {distance:"d2".into(),tangent_chain:false,sides:vec![if source_flip {[side.clone(),top.clone()]}else{[top.clone(),side.clone()]}],flip:false}),
                        selections:vec![Selection {body:900,geometry:Geometry::Circle {center:[0.,0.,20.],normal:[0.,0.,1.],x:[1.,0.,0.],radius:10.,from:0.,sweep:std::f64::consts::TAU}}],edge_names:vec![],names_first:0}],..History::default()};
            bind_edges_at("Circular setbacks",&mut h,&mut host,1025,37).unwrap();
            for (d1,d2,height) in [(2.,5.,20.),(3.,5.,20.),(2.,6.,20.),(2.,2.,20.),(2.,5.,25.)] {
                for (p,v) in h.params.iter_mut().zip([d1,d2,height]) {p["expr"]=json!(format!("{v} mm"));}
                let doc=alone_document_at("Circular setbacks",&h,1025,37);
                let reply=host.look(&mut |out|serde_json::to_writer(out,&doc).map_err(std::io::Error::other)).unwrap();
                assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);let b=&bodies[0];assert_eq!(b["closed"],true);
                let (width,drop)=if source_flip {(d2,d1)}else{(d1,d2)};let pi=std::f64::consts::PI;
                let removed=pi*drop*(10.*width-width*width/3.);let total=pi*100.*height;let volume=total-removed;
                assert!((b["volume_mm3"].as_f64().unwrap()-volume).abs()<1e-5,"{reply}");
                let removed_moment=removed*height-pi*drop*drop*(10.*width/3.-width*width/12.);
                let z=(total*height/2.-removed_moment)/volume;
                assert!((b["center_of_mass"][2].as_f64().unwrap()-z).abs()<1e-6,"{reply}");
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks compound corners against analytic volume and live size edits"]
    fn compound_chamfer_tracks_both_sets_and_the_original_box_dimensions() {
        use crate::{compound,edge_binding::{Geometry,Selection}};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-compound-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[5.4,0.],[5.4,4.4],[0.,4.4]];
        let edge=|a,b|Selection {body:900,geometry:Geometry::Line {a,b}};
        let groups=vec![(0.2,points.iter().map(|p|edge([p[0],p[1],0.],[p[0],p[1],9.])).collect()),
            (0.2,(0..4).map(|i|edge([points[i][0],points[i][1],0.],[points[(i+1)%4][0],points[(i+1)%4][1],0.])).collect())];
        let mut h=History {params:[("width",5.4),("height",4.4),("depth",9.),("dv",0.2),("db",0.2)].map(|(n,v)|json!({"name":n,"expr":format!("{v} mm"),"unit":"mm"})).to_vec(),
            body_sources:[(900,1)].into(),features:vec![
                Feature::Sketch {name:"Rectangle".into(),plane:None,sketch:json!({
                    "points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true,
                        "exprs":{"x":if i==1 || i==2 {"width"}else{"0 mm"},"y":if i>=2 {"height"}else{"0 mm"}}})).collect::<Vec<_>>(),
                    "curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i,"b":(i+1)%4})).collect::<Vec<_>>(),"constraints":[]})},
                Feature::Extrude {name:"Box".into(),sketch:0,points:vec![[2.,2.]],distance:"depth".into(),positive:true,symmetric:false,operation:"new_body"}],..History::default()};
        let plans=compound::plans(&groups);assert_eq!(plans.len(),4);let mut corners=Vec::new();
        let names=["dv","db"];
        for plan in plans {
            let [u,v,w]=plan.far;let [su,sv,sw]=plan.sets;let [du,dv,dw]=plan.sizes;let mut anchors=Vec::new();
            for (a,b,x,y,vx,vy) in [(v,w,sw,sv,dw,dv),(u,w,sw,su,dw,du),(u,v,sv,su,dv,du)] {
                anchors.push(h.features.len());h.features.push(Feature::CornerAnchor {name:"Anchor".into(),anchor:compound::Anchor {
                    body:900,vertices:[plan.at,a,b],offsets:[names[x].into(),names[y].into()],values:[vx,vy],edge_names:Default::default(),names_first:0}});
            }
            corners.push((plan,[anchors[0],anchors[1],anchors[2]]));
        }
        let first=h.features.len();h.compound_corners.insert(first,corners.iter().map(|(p,_)|(p.body,p.at)).collect());
        for (set,(size,selections)) in groups.into_iter().enumerate() {
            let index=h.features.len();h.chamfer_batches.insert(index,first);h.chamfer_sizes.insert(index,size);
            h.features.push(Feature::Chamfer {name:"Chamfer set".into(),edges:vec![],distance:names[set].into(),two_distances:None,selections,edge_names:vec![],names_first:0});
        }
        for (plan,anchors) in corners {
            let sketch=h.features.len();h.features.push(Feature::CornerTool {name:"Corner profile".into(),anchors,radius:"2 * (dv + db + db)".into(),value:1.2});
            h.features.push(Feature::CornerTrim {name:"Corner trim".into(),sketch,body:900,positive:plan.axes[0][0]*plan.axes[1][1]*plan.axes[2][2]<0.});
        }
        bind_edges("Compound",&mut h,&mut host).unwrap();
        h.distinct(&mut ["dv".to_string(),"width".to_string()].into());
        bind_edges_at("Compound",&mut h,&mut host,500,37).unwrap();
        for (width,height,depth,dv,db) in [(5.4,4.4,9.,0.2,0.2),(6.,4.4,9.,0.2,0.2),(5.4,5.,9.,0.2,0.2),(5.4,4.4,10.,0.2,0.2),(5.4,4.4,9.,0.25,0.2),(5.4,4.4,9.,0.2,0.25)] {
            for (p,v) in h.params.iter_mut().zip([width,height,depth,dv,db]) {p["expr"]=json!(format!("{v} mm"));}
            let document=alone_document_at("Compound",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1,"{reply}");
            let b=&bodies[0];assert_eq!(b["closed"],true);assert_eq!(b["faces"],18);
            // Integrate the chamfered polygon along z: the lower corner leg is dv*z/db.
            let expected=width*height*depth-2.*dv*dv*depth-(width+height)*db*db+4.*db*db*db/3.+4.*dv*dv*db/3.;
            assert!((b["volume_mm3"].as_f64().unwrap()-expected).abs()<1e-6,"{reply}; expected {expected}");
            for (i,v) in [width,height,depth].iter().enumerate(){assert!((b["bbox"]["max"][i].as_f64().unwrap()-v).abs()<1e-6,"{reply}");}
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks split-edge binding and persistent edit references"]
    fn split_arc_chamfer_keeps_persistent_names_when_the_pocket_depth_changes() {
        use crate::edge_binding::{Geometry,Selection};
        use std::f64::consts::TAU;
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-edge-binding-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=vec![[-7.5,-7.],[7.5,-7.],[7.5,6.],[2.5,6.],[2.5,-6.],[-2.5,-6.],[-2.5,6.],[-7.5,6.]];
        let sketch=json!({"points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
            "curves":(0..points.len()).map(|i|json!({"type":"line","id":format!("l{i}"),"a":i,"b":(i+1)%points.len(),"construction":false})).collect::<Vec<_>>(),"constraints":[]});
        let plane=Some([[0.;3],[1.,0.,0.],[0.,0.,1.]]);
        let selections=[-TAU/6.,TAU/3.].into_iter().map(|from|Selection {body:900,
            geometry:Geometry::Circle {center:[0.,-2.5,0.],normal:[0.,1.,0.],x:[1.,0.,0.],radius:5.,from,sweep:TAU/3.}}).collect();
        let mut h=History {params:vec![json!({"name":"depth","expr":"9 mm","unit":"mm"}),json!({"name":"pocket","expr":"2.5 mm","unit":"mm"})],
            body_sources:[(900,1)].into(),features:vec![
                Feature::Sketch {name:"Base sketch".into(),plane,sketch},
                Feature::Extrude {name:"Base".into(),sketch:0,points:vec![[0.,-6.5]],distance:"depth".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::Sketch {name:"Circle".into(),plane,sketch:json!({"points":[{"id":"p0","pos":[0.,0.],"fixed":true}],
                    "curves":[{"type":"circle","id":"c1","c":0,"r":5.,"construction":false}],"constraints":[]})},
                Feature::Extrude {name:"Pocket".into(),sketch:2,points:vec![[0.,0.]],distance:"pocket".into(),positive:true,symmetric:false,operation:"cut"},
                Feature::Chamfer {name:"Pocket chamfer".into(),edges:vec![],distance:"0.8 mm".into(),two_distances:None,selections,edge_names:vec![],names_first:0}],..History::default()};
        bind_edges("Split arcs",&mut h,&mut host).unwrap();
        let Feature::Chamfer {edge_names,..}=&h.features[4] else{unreachable!()};assert_eq!(edge_names.len(),3,"{edge_names:?}");
        bind_edges_at("Split arcs",&mut h,&mut host,500,37).unwrap();
        let mut volumes=Vec::new();
        for pocket in [2.5,3.] {
            h.params[1]["expr"]=json!(format!("{pocket} mm"));
            let document=alone_document_at("Split arcs",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            if pocket==2.5 {assert!(not_built(&reply,&[]).is_none(),"{reply}");}
            assert!(reply["timeline"].as_array().unwrap().iter().all(|f|f["error"].is_null()),"{reply}");
            let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1);
            assert_eq!(bodies[0]["closed"],true);volumes.push(bodies[0]["volume_mm3"].as_f64().unwrap());
        }
        let caps=25.*(TAU/3.-3f64.sqrt()/2.);
        assert!((volumes[0]-volumes[1]-caps*0.5).abs()<1e-5,"{volumes:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks associative face profiles after parameter edits and feature relocation"]
    fn face_profile_follows_its_source_face_after_base_and_distance_edits() {
        use crate::{edge_binding::Geometry,face_binding::Selection};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-face-profile-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[10.,0.],[10.,8.],[0.,8.]];
        let boundary=(0..4).map(|i|Geometry::Line {
            a:[points[i][0],points[i][1],2.],b:[points[(i+1)%4][0],points[(i+1)%4][1],2.]}).collect();
        let mut h=History {params:vec![json!({"name":"base_h","expr":"2 mm","unit":"mm"}),
                json!({"name":"face_h","expr":"3 mm","unit":"mm"})],body_sources:[(900,1)].into(),
            features:vec![
                Feature::Sketch {name:"Base sketch".into(),plane:None,sketch:json!({
                    "points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
                    "curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i,"b":(i+1)%4,"construction":false})).collect::<Vec<_>>(),"constraints":[]})},
                Feature::Extrude {name:"Base".into(),sketch:0,points:vec![[5.,4.]],distance:"base_h".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::FaceProfile {name:"Top face profile".into(),selection:Selection {body:900,
                    plane:[[0.,0.,2.],[1.,0.,0.],[0.,1.,0.]],boundary},face_name:String::new(),at:[0.;3],names_first:0},
                Feature::Extrude {name:"Face extrusion".into(),sketch:2,points:vec![],distance:"face_h".into(),positive:true,symmetric:false,operation:"join"}],
            ..History::default()};
        bind_edges("Face profile",&mut h,&mut host).unwrap();
        // Rebind using the final assembly ids, rather than keeping temporary test ids.
        bind_edges_at("Face profile",&mut h,&mut host,500,37).unwrap();
        assert!(matches!(&h.features[2],Feature::FaceProfile {face_name,..} if face_name=="F501:top"));
        for (base,face,volume) in [(2.,3.,400.),(4.,3.,560.),(2.,5.,560.)] {
            h.params[0]["expr"]=json!(format!("{base} mm"));h.params[1]["expr"]=json!(format!("{face} mm"));
            let document=alone_document_at("Face profile",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");
            let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1,"{reply}");
            assert_eq!(bodies[0]["closed"],true);
            assert!((bodies[0]["volume_mm3"].as_f64().unwrap()-volume).abs()<1e-6,"{reply}");
            assert!((bodies[0]["center_of_mass"][2].as_f64().unwrap()-(base+face)/2.).abs()<1e-6,"{reply}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks atomic fillet sets, independent radii and height edits"]
    fn fillet_sets_keep_independent_radii_and_follow_source_body_edits() {
        use crate::edge_binding::{Geometry,Selection};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-fillet-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[10.,0.],[10.,8.],[0.,8.]];
        let select=|i:usize|Selection {body:900,geometry:Geometry::Line {a:[points[i][0],points[i][1],0.],b:[points[i][0],points[i][1],5.]}};
        let mut h=History {params:vec![json!({"name":"height","expr":"5 mm","unit":"mm"}),
                json!({"name":"ra","expr":"1 mm","unit":"mm"}),json!({"name":"rb","expr":"2 mm","unit":"mm"})],
            body_sources:[(900,1)].into(),features:vec![
                Feature::Sketch {name:"Base sketch".into(),plane:None,sketch:json!({
                    "points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
                    "curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i,"b":(i+1)%4,"construction":false})).collect::<Vec<_>>(),"constraints":[]})},
                Feature::Extrude {name:"Base".into(),sketch:0,points:vec![[5.,4.]],distance:"height".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::Fillet {name:"Independent corner rounds".into(),groups:vec![("ra".into(),vec![select(0),select(2)]),("rb".into(),vec![select(1),select(3)])],
                    edges:vec![],edge_names:vec![],edge_radii:vec![],names_first:0}],..History::default()};
        bind_edges("Fillet",&mut h,&mut host).unwrap();
        h.distinct(&mut ["ra".to_string()].into());
        bind_edges_at("Fillet",&mut h,&mut host,500,37).unwrap();
        let Feature::Fillet {edge_radii,..}=&h.features[2]else{unreachable!()};
        assert_eq!(edge_radii.as_slice(),["ra_2","ra_2","rb","rb"]);
        for (height,ra,rb) in [(5.,1.,2.),(7.,1.,2.),(5.,1.2,2.),(5.,1.,1.5)] {
            for (p,v) in h.params.iter_mut().zip([height,ra,rb]) {p["expr"]=json!(format!("{v} mm"));}
            let document=alone_document_at("Fillet",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");
            let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1,"{reply}");assert_eq!(bodies[0]["closed"],true);
            let expected=height*(80.-(1.-std::f64::consts::PI/4.)*(2.*ra*ra+2.*rb*rb));
            assert!((bodies[0]["volume_mm3"].as_f64().unwrap()-expected).abs()<1e-5,"{reply}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks To Object target motion and live signed offsets"]
    fn to_object_follows_its_target_face_and_keeps_the_signed_offset() {
        use crate::{history::FaceEnd,edge_binding::Geometry,face_binding::Selection};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder=std::env::temp_dir().join(format!("fusion-to-object-{}-{stamp}",std::process::id()));std::fs::create_dir(&folder).unwrap();
        let mut host=Native {cli:std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI"),folder:folder.clone()};
        let points=[[0.,0.],[10.,0.],[10.,8.],[0.,8.]];
        let boundary=(0..4).map(|i|Geometry::Line {a:[points[i][0],points[i][1],5.],b:[points[(i+1)%4][0],points[(i+1)%4][1],5.]}).collect();
        let mut h=History {params:vec![json!({"name":"height","expr":"5 mm","unit":"mm"}),json!({"name":"past","expr":"1 mm","unit":"mm"})],
            body_sources:[(900,1)].into(),extrude_ends:[(3,FaceEnd {selection:Selection {body:900,plane:[[0.,0.,5.],[1.,0.,0.],[0.,1.,0.]],boundary},
                offset:"past".into(),face_name:String::new(),at:[0.;3],names_first:0})].into(),features:vec![
                Feature::Sketch {name:"Base sketch".into(),plane:None,sketch:json!({
                    "points":points.iter().enumerate().map(|(i,p)|json!({"id":format!("p{i}"),"pos":p,"fixed":true})).collect::<Vec<_>>(),
                    "curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i,"b":(i+1)%4,"construction":false})).collect::<Vec<_>>(),"constraints":[]})},
                Feature::Extrude {name:"Base".into(),sketch:0,points:vec![[5.,4.]],distance:"height".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::Sketch {name:"Tool".into(),plane:Some([[0.,0.,8.],[1.,0.,0.],[0.,1.,0.]]),sketch:json!({
                    "points":[{"id":"p0","pos":[5.,4.],"fixed":true}],"curves":[{"id":"c1","type":"circle","c":0,"r":1.,"construction":false}],"constraints":[]})},
                Feature::Extrude {name:"To face cut".into(),sketch:2,points:vec![[5.,4.]],distance:"1 mm".into(),positive:false,symmetric:false,operation:"cut"}],..History::default()};
        bind_edges("To Object",&mut h,&mut host).unwrap();
        h.distinct(&mut ["past".to_string()].into());assert_eq!(h.extrude_ends[&3].offset,"past_2");
        bind_edges_at("To Object",&mut h,&mut host,500,37).unwrap();assert_eq!(h.extrude_ends[&3].face_name,"F501:top");
        for (height,past) in [(5.,1.),(7.,1.),(5.,2.)] {
            h.params[0]["expr"]=json!(format!("{height} mm"));h.params[1]["expr"]=json!(format!("{past} mm"));
            let document=alone_document_at("To Object",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1,"{reply}");
            assert_eq!(bodies[0]["closed"],true);let expected=80.*height-std::f64::consts::PI*past;
            assert!((bodies[0]["volume_mm3"].as_f64().unwrap()-expected).abs()<1e-5,"{reply}");
        }
        // A negative offset stops short of the bottom face instead of passing it.
        h.params[0]["expr"]=json!("5 mm");h.params[1]["expr"]=json!("-1 mm");
        let end=h.extrude_ends.get_mut(&3).unwrap();end.selection.plane=[[0.,0.,0.],[1.,0.,0.],[0.,-1.,0.]];
        end.selection.boundary=(0..4).map(|i|Geometry::Line {a:[points[i][0],points[i][1],0.],b:[points[(i+1)%4][0],points[(i+1)%4][1],0.]}).collect();
        bind_edges_at("To Object",&mut h,&mut host,500,37).unwrap();
        for (height,past) in [(5.,-1.),(5.,-2.),(7.,-1.)] {
            h.params[0]["expr"]=json!(format!("{height} mm"));h.params[1]["expr"]=json!(format!("{past} mm"));
            let document=alone_document_at("To Object",&h,500,37);
            let reply=host.look(&mut |out|serde_json::to_writer(out,&document).map_err(std::io::Error::other)).unwrap();
            assert!(not_built(&reply,&[]).is_none(),"{reply}");let bodies=reply["bodies"].as_array().unwrap();assert_eq!(bodies.len(),1,"{reply}");
            assert_eq!(bodies[0]["closed"],true);let expected=80.*height-std::f64::consts::PI*(height+past);
            assert!((bodies[0]["volume_mm3"].as_f64().unwrap()-expected).abs()<1e-5,"{reply}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks body identity and copies of the modified seed"]
    fn body_pattern_copies_the_modified_source_body_and_follows_parameter_edits() {
        use crate::history::PatternAxis;
        let cli = std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("fusion-body-pattern-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let circle = |r| json!({"points":[{"id":"p0","pos":[0.,0.],"fixed":true}],
            "curves":[{"type":"circle","id":"c1","c":0,"r":r,"construction":false}],"constraints":[]});
        let h = History {params:vec![json!({"name":"depth","expr":"2 mm","unit":"mm"}),
                json!({"name":"copies","expr":"3","unit":""}),json!({"name":"step","expr":"10 mm","unit":"mm"})],
            body_sources:[(900,1)].into(),features:vec![
                Feature::Sketch {name:"Base sketch".into(),plane:None,sketch:circle(3.)},
                Feature::Extrude {name:"Seed".into(),sketch:0,points:vec![[0.,0.]],distance:"depth".into(),positive:true,symmetric:false,operation:"new_body"},
                Feature::Sketch {name:"Hole sketch".into(),plane:None,sketch:circle(1.)},
                Feature::Extrude {name:"Hole".into(),sketch:2,points:vec![[0.,0.]],distance:"depth".into(),positive:true,symmetric:false,operation:"cut"},
                Feature::RectangularPattern {name:"Body copies".into(),features:vec![],bodies:vec![900],axes:[
                    PatternAxis {direction:[1.,0.,0.],count:"copies".into(),distance:"step".into(),total_extent:false},
                    PatternAxis {direction:[0.,1.,0.],count:"1".into(),distance:"0 mm".into(),total_extent:false}]}],
            ..History::default()};
        let base = design::write(design::Tree {components:vec![design::Component {name:"Copies".into(),solids:vec![]}],occurrences:vec![]});
        let document = history_document(&base.json,&[(base.component_ids[0].unwrap(),&h)],true).unwrap();
        let input = folder.join("pattern.document.json");std::fs::write(&input,document.to_string()).unwrap();
        for (edit,count,depth,step) in [(None,3,2.,10.),(Some("depth=3mm"),3,3.,10.),
            (Some("copies=5"),5,2.,10.),(Some("step=-12mm"),3,2.,-12.),(Some("copies=1"),1,2.,10.)] {
            let output = folder.join("measurement.json");let mut command = std::process::Command::new(&cli);
            command.env("RUST_LOG","warn").arg("--plugins-dir").arg(folder.join("plugins"))
                .arg("eval").arg(&input).arg("--quiet").arg("--json-out").arg(&output);
            if let Some(edit) = edit {command.args(["--param",edit]);}
            let result = command.output().unwrap();
            assert!(result.status.success(),"{edit:?}: {}",String::from_utf8_lossy(&result.stderr));
            let result:Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
            let bodies = result["bodies"].as_array().unwrap();assert_eq!(bodies.len(),count,"{edit:?}: {result}");
            let mut centers = Vec::new();
            for body in bodies {
                assert_eq!(body["closed"],true);
                assert!((body["volume_mm3"].as_f64().unwrap()-8.*depth*std::f64::consts::PI).abs()<1e-6,"{edit:?}: {body}");
                centers.push(body["center_of_mass"][0].as_f64().unwrap());
            }
            centers.sort_by(f64::total_cmp);
            let mut expected:Vec<_> = (0..count).map(|i|i as f64*step).collect();expected.sort_by(f64::total_cmp);
            assert!(centers.iter().zip(expected).all(|(a,b)|(a-b).abs()<1e-6),"{edit:?}: {centers:?}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks construction plane and dependent sketch edits"]
    fn offset_plane_parameter_moves_its_sketch_and_solid() {
        let cli = std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("fusion-plane-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let mut h = History {params:vec![json!({"name":"offset", "expr":"10 mm", "unit":"mm"})],
            sketch_planes:[(1,0)].into(), features:vec![
                Feature::WorkPlane {name:"Plane".into(),base:[[0.,0.,0.],[0.,0.,1.],[1.,0.,0.]],distance:"offset".into()},
                Feature::Sketch {name:"Sketch".into(),plane:None,sketch:json!({
                    "points":[{"id":"p0","pos":[0.,0.],"fixed":true}],
                    "curves":[{"type":"circle","id":"c1","c":0,"r":2.,"construction":false}],"constraints":[]})},
                Feature::Extrude {name:"Extrude".into(),sketch:1,points:vec![[0.,0.]],distance:"3 mm".into(),positive:true,symmetric:false,operation:"new_body"}],
            ..History::default()};
        h.distinct(&mut ["offset".to_string()].into());
        assert_eq!(h.params[0]["name"],"offset_2");
        let base = design::write(design::Tree {components:vec![design::Component {name:"Plane test".into(),solids:vec![]}],occurrences:vec![]});
        let document = history_document(&base.json,&[(base.component_ids[0].unwrap(),&h)],true).unwrap();
        let input = folder.join("plane.document.json"); std::fs::write(&input,document.to_string()).unwrap();
        for (edit,y) in [(None,11.5),(Some("offset_2=20mm"),21.5),(Some("offset_2=-5mm"),-3.5)] {
            let output = folder.join("measurement.json");
            let mut command = std::process::Command::new(&cli);
            command.env("RUST_LOG","warn").arg("--plugins-dir").arg(folder.join("plugins"))
                .arg("eval").arg(&input).arg("--quiet").arg("--json-out").arg(&output);
            if let Some(edit) = edit {command.args(["--param",edit]);}
            let result = command.output().unwrap();
            assert!(result.status.success(),"{edit:?}: {}",String::from_utf8_lossy(&result.stderr));
            let result:Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
            let bodies = result["bodies"].as_array().unwrap(); assert_eq!(bodies.len(),1);
            let body = &bodies[0]; assert_eq!(body["closed"],true);
            assert!((body["volume_mm3"].as_f64().unwrap()-12.*std::f64::consts::PI).abs()<1e-6);
            assert!((body["center_of_mass"][1].as_f64().unwrap()-y).abs()<1e-6,"{edit:?}: {body}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks signed pattern extents and count edits"]
    fn rectangular_pattern_parameters_rebuild_signed_extents_and_single_instances() {
        use crate::history::PatternAxis;
        let cli = std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("fusion-pattern-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let circle = |center: [f64; 2], radius| json!({
            "points": [{"id":"p0", "pos":center, "fixed":true}],
            "curves": [{"type":"circle", "id":"c1", "c":0, "r":radius, "construction":false}],
            "constraints":[]});
        let h = History { params: vec![
                json!({"name":"count_u", "expr":"3", "unit":""}),
                json!({"name":"span_u", "expr":"-10 mm", "unit":"mm"}),
                json!({"name":"count_v", "expr":"2", "unit":""}),
                json!({"name":"span_v", "expr":"6 mm", "unit":"mm"})],
            features: vec![
                Feature::Sketch {name:"Base sketch".into(), plane:None, sketch:circle([0.,0.],20.)},
                Feature::Extrude {name:"Base".into(), sketch:0, points:vec![[0.,0.]], distance:"2 mm".into(), positive:true, symmetric:false, operation:"new_body"},
                Feature::Sketch {name:"Hole sketch".into(), plane:Some([[0.,0.,2.],[1.,0.,0.],[0.,1.,0.]]), sketch:circle([5.,0.],1.)},
                Feature::Extrude {name:"Hole".into(), sketch:2, points:vec![[5.,0.]], distance:"2 mm".into(), positive:false, symmetric:false, operation:"cut"},
                Feature::RectangularPattern {name:"Hole array".into(), features:vec![3], bodies:vec![], axes:[
                    PatternAxis {direction:[1.,0.,0.], count:"count_u".into(), distance:"span_u".into(), total_extent:true},
                    PatternAxis {direction:[0.,1.,0.], count:"count_v".into(), distance:"span_v".into(), total_extent:true}]}],
            ..History::default() };
        let base = design::write(design::Tree {components:vec![design::Component {name:"Array".into(), solids:vec![]}], occurrences:vec![]});
        let document = history_document(&base.json, &[(base.component_ids[0].unwrap(), &h)], true).unwrap();
        let input = folder.join("array.document.json");
        std::fs::write(&input, document.to_string()).unwrap();
        for (edit, holes, center_x) in [(None,6.,0.), (Some("count_u=5"),10.,0.),
            (Some("span_u=10mm"),6.,-120./788.), (Some("count_u=1"),2.,-20./796.)] {
            let output = folder.join("measurement.json");
            let mut command = std::process::Command::new(&cli);
            command.env("RUST_LOG","warn").arg("--plugins-dir").arg(folder.join("plugins"))
                .arg("eval").arg(&input).arg("--quiet").arg("--json-out").arg(&output);
            if let Some(edit) = edit {command.args(["--param",edit]);}
            let result = command.output().unwrap();
            assert!(result.status.success(), "{edit:?}: {}", String::from_utf8_lossy(&result.stderr));
            let result: Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
            let bodies = result["bodies"].as_array().unwrap();
            assert_eq!(bodies.len(),1,"{edit:?}: {result}");
            let body = &bodies[0]; assert_eq!(body["closed"],true);
            let pi = std::f64::consts::PI;
            assert!((body["volume_mm3"].as_f64().unwrap()-(800.-2.*holes)*pi).abs()<1e-5,"{edit:?}: {body}");
            assert!((body["area_mm2"].as_f64().unwrap()-(880.+2.*holes)*pi).abs()<1e-5,"{edit:?}: {body}");
            assert!((body["center_of_mass"][0].as_f64().unwrap()-center_x).abs()<1e-6,"{edit:?}: {body}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires SOLIDCRAFT_CLI; checks parameter edits in the native engine"]
    fn shared_and_independent_parameter_edits_rebuild_the_correct_components() {
        let cli = std::env::var("SOLIDCRAFT_CLI").expect("set SOLIDCRAFT_CLI");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("fusion-shared-parameters-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let mut transform = design::IDENTITY;
        transform[0][3] = 5.0;
        let written = design::write(design::Tree {
            components: ["First", "Second"].into_iter().map(|name|
                design::Component { name: name.into(), solids: Vec::new() }).collect(),
            occurrences: vec![design::Occurrence { component: 1, within: 0,
                name: "Second:1".into(), transform }],
        });
        let ids: Vec<_> = written.component_ids.iter().map(|id| id.unwrap()).collect();
        for shared in [true, false] {
            let mut first = a_history();
            first.parameter_ids.insert("d2".into(), 99);
            if let Feature::Sketch { sketch, .. } = &mut first.features[0] {
                *sketch = json!({"points": [{"id": "p0", "pos": [0.0, 0.0], "fixed": true}],
                    "curves": [{"type": "circle", "id": "c1", "c": 0, "r": 1.0, "construction": false}],
                    "constraints": []});
            }
            if let Feature::Extrude { points, .. } = &mut first.features[1] {
                *points = vec![[0.0, 0.0]];
            }
            let mut second = first.clone();
            let mut names = crate::history::ParameterNames::default();
            first.in_design(0, &mut names);
            second.in_design(if shared { 0 } else { 1 }, &mut names);
            let document = history_document(&written.json, &[(ids[0], &first), (ids[1], &second)], true).unwrap();
            let input = folder.join("assembly.document.json");
            std::fs::write(&input, document.to_string()).unwrap();
            for edited in [false, true] {
                let output = folder.join("measurement.json");
                let mut command = std::process::Command::new(&cli);
                command.env("RUST_LOG", "warn").arg("--plugins-dir").arg(folder.join("plugins"))
                    .arg("eval").arg(&input).arg("--quiet").arg("--json-out").arg(&output);
                if edited { command.args(["--param", "d2=3mm"]); }
                let result = command.output().unwrap();
                assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
                let result: Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
                let bodies = result["bodies"].as_array().unwrap();
                assert_eq!(bodies.len(), 2);
                assert!(bodies.iter().all(|b| b["closed"] == true));
                let mut volumes: Vec<_> = bodies.iter().map(|b| b["volume_mm3"].as_f64().unwrap()).collect();
                volumes.sort_by(f64::total_cmp);
                let depths = if edited { if shared { [3.0, 3.0] } else { [2.0, 3.0] } } else { [2.0, 2.0] };
                for (volume, depth) in volumes.iter().zip(depths) {
                    assert!((volume - std::f64::consts::PI * depth).abs() < 1e-6);
                }
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_design_is_its_history_only_when_solidcraft_builds_the_stored_solids_from_it() {
        let solids = json!({ "format": design::FORMAT, "name": "the design", "params": [], "features": [
            { "type": "import", "id": 7, "name": "body-0", "component": 1, "step": "ISO" },
        ], "components": [{ "id": 1, "name": "d", "parent": 0 }], "occurrences": [{ "id": 2, "component": 1 }] });
        let value = |v: f64| json!([{ "name": "d2", "value": v }]);
        let mut host = Builds { bodies: json!([built(8.0, [1.0; 3])]), parameters: value(2.0), error: None, whole: None, asked: 0, last: Value::Null };
        let ask = |host: &mut Builds, one: import::Candidate, keep: bool| history(vec![one], &solids, Some(host), keep);
        let one = || candidate(1, "d", Ok(a_history()));
        // the same solids: the history, checked alone and in the design
        let got = ask(&mut host, one(), false);
        assert_eq!((&got.report["outcome"], &got.report["checked"], &got.report["reason"]), (&json!("history"), &json!(true), &Value::Null));
        assert_eq!((&got.report["sketches"], &got.report["extrudes"], &got.report["params"]), (&json!(1), &json!(1), &json!(1)));
        assert_eq!((&got.report["components_history"], &got.report["components"][0]["outcome"]), (&json!(1), &json!("history")));
        assert_eq!(got.report["loss"][0]["code"], "sketch-fixed");
        assert_eq!(host.asked, 2);
        // the history stands in place of the import feature, in its component
        let document = got.document.unwrap();
        let features = document["features"].as_array().unwrap();
        assert_eq!((&features[0]["type"], &features[0]["id"], &features[0]["component"]), (&json!("sketch"), &json!(8), &json!(1)));
        assert_eq!((&features[1]["type"], &features[1]["sketch"], &features[1]["extent"]["distance"]), (&json!("extrude"), &json!(8), &json!("d2")));
        assert_eq!((features.len(), &document["params"][0]["expr"]), (2, &json!("2 mm")));
        // another volume: the exact solids, with what differs; the option keeps the history, named
        host.bodies = json!([built(8.01, [1.0; 3])]);
        let got = ask(&mut host, one(), false);
        assert_eq!((&got.report["outcome"], &got.report["reason"], &got.report["what"]), (&json!("solids"), &json!("history-differs"), &json!("volume")));
        assert_eq!(got.report["components"][0]["sketches"], 1);
        assert!(got.document.is_none());
        let got = ask(&mut host, one(), true);
        assert_eq!((&got.report["outcome"], &got.report["reason"], &got.report["checked"]), (&json!("history"), &json!("history-differs"), &json!(true)));
        // another body count
        host.bodies = json!([]);
        assert_eq!(ask(&mut host, one(), false).report["what"], "body count");
        // a feature SolidCraft does not build
        host.bodies = json!([built(8.0, [1.0; 3])]);
        host.error = Some("no profile");
        assert_eq!(ask(&mut host, one(), false).report["reason"], "history-rebuild");
        // a parameter with another value in SolidCraft, or none
        host.error = None;
        host.parameters = value(20.0);
        assert_eq!(ask(&mut host, one(), false).report["reason"], "history-parameter");
        host.parameters = json!([]);
        assert_eq!(ask(&mut host, one(), false).report["reason"], "history-parameter");
        host.parameters = value(2.0);
        // the body is not where the design places it: the exact solids
        host.whole = Some(json!([built(8.0, [1.0, 1.0, 6.0])]));
        let got = ask(&mut host, one(), false);
        assert_eq!((&got.report["outcome"], &got.report["reason"], &got.report["what"]), (&json!("solids"), &json!("history-differs"), &json!("placed bodies")));
        host.whole = None;
        // SolidCraft is not asked when there is nothing to check against, or no history
        let asked = host.asked;
        let left = import::Candidate { left_out: true, ..one() };
        assert_eq!(ask(&mut host, left, true).report["reason"], "solids-left-out");
        let unmeasured = import::Candidate { stored: None, ..one() };
        assert_eq!(ask(&mut host, unmeasured, true).report["reason"], "solids-not-checked");
        let refused = Refusal { code: "feature-kind", what: "Fillet, Hole".into(), message: "m".into() };
        let got = ask(&mut host, candidate(1, "d", Err(refused.clone())), false);
        assert_eq!((&got.report["reason"], &got.report["what"]), (&json!("feature-kind"), &json!("Fillet, Hole")));
        // a design without a solid body: its own refusal, or that it has none
        let empty = import::Candidate { bodies: 0, stored: Some(vec![]), ..candidate(1, "d", Err(refused)) };
        assert_eq!(ask(&mut host, empty, false).report["reason"], "feature-kind");
        let empty = import::Candidate { bodies: 0, stored: Some(vec![]), ..one() };
        assert_eq!(ask(&mut host, empty, false).report["reason"], "no-solid");
        assert_eq!(history(vec![], &solids, Some(&mut host), false).report["reason"], "history-not-read");
        assert_eq!(host.asked, asked);
        // no SolidCraft: not checked, so the exact solids
        let got = history(vec![one()], &solids, None, false);
        assert_eq!((&got.report["outcome"], &got.report["checked"], &got.report["reason"]), (&json!("solids"), &json!(false), &json!("history-not-checked")));
    }

    #[test]
    fn each_component_holds_its_history_or_its_solids_and_the_built_bodies_stand_where_they_are_placed() {
        let solids = json!({ "format": design::FORMAT, "name": "the design", "params": [], "features": [
            { "type": "import", "id": 1, "name": "a", "component": 4, "step": "ISO" },
            { "type": "import", "id": 2, "name": "b", "component": 5, "step": "ISO" },
            { "type": "import", "id": 3, "name": "c", "component": 6, "step": "ISO" },
        ], "components": [{ "id": 4, "name": "top", "parent": 0 }, { "id": 5, "name": "b", "parent": 4 }, { "id": 6, "name": "c", "parent": 4 }],
           "occurrences": [{ "id": 7, "component": 4 }, { "id": 8, "component": 5 }, { "id": 9, "component": 6 }, { "id": 10, "component": 6 }],
           "assembly": { "id": 11 } });
        let refused = Refusal { code: "feature-kind", what: "Fillet".into(), message: "the timeline holds features that are not read yet: Fillet".into() };
        let quarter = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let all = || {
            vec![
                // the design's own component: bodies, and a timeline that is not read
                candidate(4, "top", Err(refused.clone())),
                candidate(5, "b", Ok(a_history())),
                import::Candidate { placements: vec![(UNIT, [10.0, 0.0, 0.0]), (quarter, [0.0, 0.0, 5.0])], ..candidate(6, "c", Ok(a_history())) },
                // no solid body: a timeline with features is named, one without is not
                import::Candidate { bodies: 0, stored: Some(vec![]), ..candidate(12, "sketches", Err(Refusal { code: "no-extrude", what: String::new(), message: "m".into() })) },
                import::Candidate { bodies: 0, stored: Some(vec![]), ..candidate(13, "empty", Err(Refusal { code: "no-features", what: String::new(), message: "m".into() })) },
            ]
        };
        let whole = json!([built(8.0, [1.0; 3]), built(8.0, [1.0; 3]), built(8.0, [11.0, 1.0, 1.0]), built(8.0, [-1.0, 1.0, 6.0])]);
        let value = json!([{ "name": "d2", "value": 2.0 }, { "name": "d2_2", "value": 2.0 }]);
        let mut host = Builds { bodies: json!([built(8.0, [1.0; 3])]), parameters: value, error: None, whole: Some(whole), asked: 0, last: Value::Null };
        let got = history(all(), &solids, Some(&mut host), false);
        assert_eq!((&got.report["outcome"], &got.report["checked"], &got.report["reason"]), (&json!("partly"), &json!(true), &json!("feature-kind")));
        assert_eq!((&got.report["components_history"], &got.report["components_solids"]), (&json!(2), &json!(1)));
        assert_eq!((&got.report["sketches"], &got.report["extrudes"], &got.report["params"], &got.report["built"], &got.report["stored"]), (&json!(2), &json!(2), &json!(2), &json!(2), &json!(2)));
        assert_eq!(got.report["timelines_without_solid"], json!(["sketches"]));
        let outcomes: Vec<&Value> = got.report["components"].as_array().unwrap().iter().map(|c| &c["outcome"]).collect();
        assert_eq!(outcomes, ["solids", "history", "history"]);
        // each history alone, then the design once
        assert_eq!(host.asked, 3);
        // the second component's parameter has a name of its own, in its extrude too
        let codes: Vec<&Value> = got.report["loss"].as_array().unwrap().iter().map(|l| &l["code"]).collect();
        assert_eq!(codes, ["sketch-fixed", "parameter-renamed"]);
        assert_eq!(got.report["loss"][0]["count"], 2);
        let document = got.document.unwrap();
        assert_eq!(document["params"], json!([{ "name": "d2", "expr": "2 mm", "unit": "mm" }, { "name": "d2_2", "expr": "2 mm", "unit": "mm" }]));
        let features = document["features"].as_array().unwrap();
        let said: Vec<(&str, u64, u64)> = features.iter().map(|f| (f["type"].as_str().unwrap(), f["id"].as_u64().unwrap(), f["component"].as_u64().unwrap())).collect();
        assert_eq!(said, [("sketch", 12, 5), ("extrude", 13, 5), ("sketch", 14, 6), ("extrude", 15, 6), ("import", 1, 4)]);
        assert_eq!((&features[1]["extent"]["distance"], &features[3]["extent"]["distance"], &features[3]["sketch"]), (&json!("d2"), &json!("d2_2"), &json!(14)));
        // the user is told which components hold what
        let checked = Checked { outcome: Outcome::Checked, staged: 0, bytes_staged: 0, confirmed: 3, not_confirmed: 0 };
        let told = told(&json!({ "history": got.report, "totals": {}, "loss": [] }), &checked);
        let codes: Vec<&str> = told["items"].as_array().unwrap().iter().map(|i| i["code"].as_str().unwrap()).collect();
        assert_eq!(codes, ["history-checked", "sketch-fixed", "parameter-renamed", "exact-solids", "timeline-without-solid"]);
        assert!(told["items"][0]["message"].as_str().unwrap().contains("2 of the 3 components with solid bodies"), "{}", told["items"][0]["message"]);
        assert!(told["items"][3]["message"].as_str().unwrap().contains("top (the timeline holds features that are not read yet: Fillet)"));
        assert!(told["summary"].as_str().unwrap().starts_with("Fusion design with the feature history of 2 of 3 components"));
        assert_eq!(told["details"]["design"], "history of some components, exact solids of the others");
        // a body that is not where its component is placed: every component keeps its solids
        host.whole = Some(json!([built(8.0, [1.0; 3]), built(8.0, [1.0; 3]), built(8.0, [11.0, 1.0, 1.0]), built(8.0, [1.0, 1.0, 6.0])]));
        let got = history(all(), &solids, Some(&mut host), false);
        assert_eq!((&got.report["outcome"], &got.report["components_history"]), (&json!("solids"), &json!(0)));
        assert_eq!(got.report["components"][1]["what"], "placed bodies");
        assert!(got.document.is_none());
        // Native bodies can all be right while an unrelated fallback import is
        // wrong. The final check covers the complete delivered body multiset.
        host.whole=Some(json!([built(9.0,[1.0;3]),built(8.0,[1.0;3]),
            built(8.0,[11.0,1.0,1.0]),built(8.0,[-1.0,1.0,6.0])]));
        let got=history(all(),&solids,Some(&mut host),false);
        assert_eq!(got.report["components_history"],0);
        assert_eq!(got.report["components"][1]["what"],"placed bodies");
        assert!(got.document.is_none());
    }
}
