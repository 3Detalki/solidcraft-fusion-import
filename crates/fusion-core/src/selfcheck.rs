//! The plugin's route for a Fusion file (docs/fusion/MAPPING.md "The plugin's loop"), the
//! same code in `autodesk2sc FILE.f3d --as-plugin`: the file is read within the plugin's
//! limits ([`crate::import::read_within`]), SolidCraft is asked once for every body whether
//! it reads it as it was written ([`check`]: the bodies staged together in designs of their
//! own, each under a name of its own), a body it does not confirm is left out and named,
//! and the design and the loss report are written ([`import`]).

use std::collections::BTreeMap;
use std::io::Write;

use autodesk_core::budget::{self, Limits};
use autodesk_core::design;
use autodesk_core::measure::{self, Measure};
use autodesk_core::step;
use serde_json::{json, Value};

use crate::import::{self, Read, Within};
use crate::{status_colors, Error};

/// SolidCraft as the check asks it (the plugin: the host's `evaluate`; the command line:
/// `solidcraft-cli`).
pub trait Host {
    /// Opens the design that `design` writes and gives `{"timeline": [...], "bodies":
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

/// What SolidCraft's looks may cost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    /// SolidCraft's time for all looks, ms (estimated: the plugin has no clock).
    pub ms: f64,
    /// The most bytes of STEP text staged in one design, and the most bodies (SolidCraft's
    /// answer for them is held whole: about 700 bytes a body, several times that parsed).
    pub batch: usize,
    pub bodies: usize,
}

impl Budget {
    /// The plugin's, and so `--as-plugin`'s: SolidCraft stops the plugin after 600 s, its
    /// time inside `evaluate` counted, and the reading takes up to a minute.
    pub const PLUGIN: Budget = Budget {
        ms: 400_000.0,
        batch: 32 << 20,
        bodies: 500,
    };
    /// No limit (tests).
    pub const NONE: Budget = Budget {
        ms: f64::INFINITY,
        batch: usize::MAX,
        bodies: usize::MAX,
    };
}

/// SolidCraft's time taken for a kilobyte of STEP text before it has answered once (as for
/// Inventor's assemblies: 0.2 to 4.6 s a megabyte measured).
const MS_PER_KB: f64 = 3.0;
/// The least taken for a kilobyte after it has.
const LEAST_MS_PER_KB: f64 = 0.3;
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
    /// SolidCraft's time as estimated from its features' times, ms.
    pub estimated_ms: f64,
    pub confirmed: usize,
    pub not_confirmed: usize,
    /// Bodies left out because the time does not pay for a look at them.
    pub unpaid: usize,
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
/// not confirmed; and the time its import took (ms).
fn answer(reply: &Value, read: &Read, k: usize) -> (Result<Value, String>, f64) {
    let name = token(k);
    let body = &read.bodies[k];
    let features = reply["timeline"].as_array().into_iter().flatten();
    let Some(feature) = features.into_iter().find(|f| f["name"] == name.as_str()) else {
        return (
            Err("SolidCraft's answer does not name the body".into()),
            0.0,
        );
    };
    let ms = feature["ms"].as_f64().unwrap_or(0.0);
    if let Some(error) = feature["error"].as_str() {
        return (
            Err(format!(
                "SolidCraft cannot measure the stored solid: {error}"
            )),
            ms,
        );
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
    (confirmed(&alone, body.solids, body.faces), ms)
}

/// Has SolidCraft look at every body of `read` that is not left out, the smallest first,
/// several staged together (`budget.batch`). A body it does not read as written is left out
/// ([`Read::leave_out`]), and so is one whose design it does not open while it opens
/// others; a body the time does not pay for is left out as over budget
/// ([`Read::leave_unpaid`]). `host` none (`off`: why) or no answer at all: nothing is left
/// out and the outcome says that the bodies are unchecked.
pub fn check(
    read: &mut Read,
    host: Option<&mut dyn Host>,
    off: &str,
    budget: &Budget,
) -> Checked {
    let mut out = Checked {
        outcome: Outcome::Checked,
        staged: 0,
        bytes_staged: 0,
        estimated_ms: 0.0,
        confirmed: 0,
        not_confirmed: 0,
        unpaid: 0,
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
    let size = |read: &Read, batch: &[usize]| -> usize {
        batch.iter().map(|&k| read.bodies[k].step.len()).sum()
    };
    // (bytes answered, looks answered, looks failed); the designs to stage again in halves
    let (mut answered_bytes, mut answered, mut failed) = (0usize, 0usize, 0usize);
    let _ = &mut failed;
    let mut again: Vec<Vec<usize>> = Vec::new();
    // bodies whose design SolidCraft did not open when staged alone, and why
    let mut alone_failed: Vec<(usize, String)> = Vec::new();
    let mut last_error = String::new();
    loop {
        if host.cancelled() {
            break;
        }
        let rate = match answered_bytes {
            0 => MS_PER_KB,
            bytes => (out.estimated_ms / (bytes as f64 / 1024.0)).max(LEAST_MS_PER_KB),
        };
        let costs = |bytes: usize| rate * bytes as f64 / 1024.0;
        let left = budget.ms - out.estimated_ms;
        let batch = match again.pop() {
            Some(batch) => batch,
            None => {
                let mut batch = Vec::new();
                let mut bytes = 0;
                while let Some(&k) = todo.last() {
                    let more = read.bodies[k].step.len();
                    let full = !batch.is_empty()
                        && (bytes + more > budget.batch || batch.len() >= budget.bodies);
                    if full || costs(bytes + more) > left {
                        break;
                    }
                    bytes += more;
                    batch.push(k);
                    todo.pop();
                }
                batch
            }
        };
        if batch.is_empty() {
            break;
        }
        let bytes = size(read, &batch);
        if costs(bytes) > left {
            // (a design staged again after the time ran out)
            todo.extend(batch);
            continue;
        }
        out.staged += 1;
        out.bytes_staged += bytes;
        let looked = host.look(&mut |w| staged(w, read, &batch));
        match looked {
            Ok(reply) => {
                answered += 1;
                answered_bytes += bytes;
                let mut ms = 0.0;
                for &k in &batch {
                    let (answer, took) = answer(&reply, read, k);
                    ms += took;
                    match answer {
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
                // as for an assembly: twice the features' times and a millisecond a KB
                out.estimated_ms += 2.0 * ms + bytes as f64 / 1024.0;
            }
            Err(why) => {
                failed += 1;
                out.estimated_ms += costs(bytes);
                last_error = why.clone();
                match batch.len() {
                    1 => {
                        alone_failed.push((batch[0], why));
                        if answered == 0 && alone_failed.len() >= ALONE_BEFORE_AN_ANSWER {
                            break;
                        }
                    }
                    // before the first answer: its smallest body alone, to learn whether
                    // SolidCraft answers at all
                    n if answered == 0 => {
                        again.push(batch[1..n].to_vec());
                        again.push(batch[..1].to_vec());
                    }
                    n => {
                        again.push(batch[n / 2..].to_vec());
                        again.push(batch[..n / 2].to_vec());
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
    // what the time did not pay for (the largest), and what a cancelled check left
    let unpaid: Vec<usize> = todo.into_iter().chain(again.into_iter().flatten()).collect();
    for k in unpaid {
        let why = format!(
            "SolidCraft's look at the bodies before it (the smaller ones) is estimated at {:.0} of the {:.0} s the check may take, and this body of {:.1} MB of STEP text would pass them",
            out.estimated_ms / 1000.0,
            budget.ms / 1000.0,
            read.bodies[k].step.len() as f64 / 1e6
        );
        read.leave_unpaid(k, &why);
        out.unpaid += 1;
    }
    out
}

/// What the route is held to and whom it asks.
pub struct Route<'a> {
    /// The plugin's limits; none: nothing is left out for size (tests).
    pub limits: Option<Limits>,
    /// The plugin's memory now, bytes, where it can read it.
    pub memory: Option<fn() -> f64>,
    pub host: Option<&'a mut dyn Host>,
    /// Why there is no host.
    pub off: &'a str,
    pub check: Budget,
    /// Told how far the import is (0 to 1) and what it does; `false`: cancelled.
    pub progress: &'a mut dyn FnMut(f32, &str) -> bool,
    /// The import option `status_colors`: each component coloured by how its solids came in.
    pub colors: bool,
}

/// What [`import`] gives.
pub struct Given {
    /// The design document.
    pub json: Value,
    /// The import's report ([`import::Imported::report`]) with `check` and `budget`.
    pub report: Value,
    /// The loss report the user sees: `summary`, `items`, `details`.
    pub told: Value,
    pub checked: Checked,
}

/// Imports the Fusion file `data` as the plugin does: its exact solids within the limits,
/// each confirmed by SolidCraft. `name`: the file's name without its extension.
pub fn import(data: Vec<u8>, name: &str, route: Route) -> Result<Given, Error> {
    let Route {
        limits,
        memory,
        host,
        off,
        check: time,
        progress,
        colors,
    } = route;
    if !progress(0.05, "Reading the design") {
        return Err(Error::Cancelled);
    }
    let (mut read, spent) = match limits {
        None => (import::read(&data, name)?, None),
        Some(limits) => {
            let mut blobs = |done: usize, of: usize| {
                progress(
                    0.05 + 0.5 * done as f32 / of.max(1) as f32,
                    "Reading the solids",
                )
            };
            let mut within = Within {
                budget: budget::Design::new(&limits, data.len()),
                memory,
                progress: &mut blobs,
            };
            let read = import::read_within(data, name, &mut within)?;
            (read, Some(within.budget))
        }
    };
    if !progress(0.6, "Checking the solids") {
        return Err(Error::Cancelled);
    }
    let checked = check(&mut read, host, off, &time);
    if !progress(0.9, "Writing the design") {
        return Err(Error::Cancelled);
    }
    let import::Imported { mut json, mut report, components } = read.write();
    report["check"] = match &checked.outcome {
        Outcome::Checked => json!({ "outcome": "bodies confirmed" }),
        Outcome::NothingToCheck => json!({ "outcome": "nothing to check" }),
        Outcome::Unchecked(why) => json!({ "outcome": "not checked", "why": why }),
    };
    report["check"]["designs_staged"] = json!(checked.staged);
    report["check"]["bytes_staged"] = json!(checked.bytes_staged);
    report["check"]["estimated_ms"] = json!(checked.estimated_ms.round());
    if let Some(spent) = &spent {
        report["budget"] = spent.facts(memory.map(|m| m()));
    }
    let mut told = told(&report, &checked);
    if colors {
        let looks = status_colors::looks(&components, checked.outcome == Outcome::Checked);
        status_colors::apply(&mut json, &looks);
        // the legend after the items that say what the design holds
        if let Some(items) = told["items"].as_array_mut() {
            let at = items.iter().position(|i| i["code"] == "exact-solids").map_or(0, |k| k + 1);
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
        import::OVER_BUDGET => ("Solid body beyond the plugin's limits", "body"),
        import::BLOB_OVER_BUDGET => ("Solid blob beyond the plugin's limits", "blob"),
        "design-not-placed" => ("Design of the file that nothing places", "design"),
        "occurrence-not-rigid" => ("Mirrored or scaled occurrence", "occurrence"),
        "occurrence-inside-itself" => ("Occurrence inside itself", "occurrence"),
        design::OVER_PLACEMENTS => ("More placements than SolidCraft walks", "occurrence"),
        _ => ("Not carried over", "case"),
    }
}

fn counted(count: u64, noun: &str) -> String {
    let plural = match noun {
        "body" => "bodies",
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
    items.push(item("dropped", "Exact solids, no feature history", "feature history", &format!("The design holds the exact solids stored in the Fusion file: {holds}{shown}. {HISTORY}"), "exact-solids"));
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
            import::OVER_BUDGET | import::BLOB_OVER_BUDGET => totals["over_budget"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("; "),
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
    let summary = format!("Fusion design as exact solids, no feature history yet: {holds}; {said}; {left}");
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
            "design": match &checked.outcome {
                Outcome::Unchecked(_) => "exact solids, not checked",
                _ => "exact solids",
            },
            "root": report["root"],
            "totals": totals,
            "loss": loss,
            "check": report["check"],
            "budget": report["budget"],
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
            over_budget: false,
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
        let c = check(&mut r, Some(&mut host), "", &Budget::PLUGIN);
        assert_eq!(c.outcome, Outcome::Checked);
        // one design, the smallest body first
        assert_eq!(host.staged, [["body-3", "body-1", "body-2", "body-0"]]);
        assert_eq!((c.staged, c.confirmed, c.not_confirmed, c.unpaid), (1, 2, 2, 0));
        assert_eq!(c.bytes_staged, 6500);
        assert!((c.estimated_ms - (2.0 * 40.0 + 6500.0 / 1024.0)).abs() < 1e-6);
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
        let c = check(&mut r, Some(&mut host), "", &Budget::PLUGIN);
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
        let c = check(&mut r, Some(&mut host), "", &Budget::PLUGIN);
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
        let c = check(&mut r, None, "the check is switched off", &Budget::PLUGIN);
        assert_eq!(c.outcome, Outcome::Unchecked("the check is switched off".into()));
        // nothing read: nothing to say
        let mut r = read(Vec::new());
        let c = check(&mut r, Some(&mut StandIn::default()), "", &Budget::PLUGIN);
        assert_eq!(c.outcome, Outcome::NothingToCheck);
    }

    #[test]
    fn bodies_the_time_does_not_pay_for_are_left_out_the_largest_first() {
        // 3 ms a KB before the first answer: 100 s pay for 33 MB
        let mb = 1 << 20;
        let mut r = read(vec![body("large", 40 * mb), body("small", mb), body("mid", 20 * mb)]);
        let mut host = StandIn {
            ms: 20_000.0,
            ..StandIn::default()
        };
        let budget = Budget {
            ms: 100_000.0,
            ..Budget::PLUGIN
        };
        let c = check(&mut r, Some(&mut host), "", &budget);
        // the two smaller ones in one design (63 s estimated); they took 2 x 40 s and 21 s
        assert_eq!(host.staged, [["body-1", "body-2"]]);
        assert_eq!((c.confirmed, c.unpaid), (2, 1));
        assert!(r.bodies[0].over_budget && r.bodies[0].step.is_empty());
        let why = r.bodies[0].left_out.as_deref().unwrap();
        assert!(why.contains("of the 100 s the check may take") && why.contains("41.9 MB"), "{why}");
        let w = r.write();
        assert_eq!(w.report["totals"]["left_out"], json!({ "body-over-budget": 1 }));
        assert_eq!(w.report["bodies_left_out"][0]["code"], "body-over-budget");
        assert!(w.report["totals"]["bodies_not_confirmed"].as_object().unwrap().is_empty());
        let told = told(&w.report, &c);
        let over = told["items"].as_array().unwrap().iter().find(|i| i["code"] == "body-over-budget").unwrap();
        assert_eq!((&over["severity"], &over["subject"]), (&json!("dropped"), &json!("1 body")));
        assert!(over["message"].as_str().unwrap().contains("the check may take"), "{}", over["message"]);
    }

    #[test]
    fn designs_are_staged_up_to_the_batch_and_the_text_is_written_through() {
        let mut r = read(vec![body("a", 600), body("b \"q\"\\", 600), body("c", 600)]);
        let mut host = StandIn::default();
        let budget = Budget {
            batch: 1300,
            ..Budget::NONE
        };
        let c = check(&mut r, Some(&mut host), "", &budget);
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
            estimated_ms: 10.0,
            confirmed: 7,
            not_confirmed: 0,
            unpaid: 0,
        };
        let told = told(&report, &checked);
        assert_eq!(
            told["summary"],
            "Fusion design as exact solids, no feature history yet: 7 bodies in 9 places, 3 components, 4 of 5 occurrences placed; each body read by SolidCraft as written; 3 bodies, occurrences or components left out (2 kinds, listed below)"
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
}
