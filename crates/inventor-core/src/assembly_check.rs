//! The check of an assembly's design in SolidCraft before it is handed over (docs/inventor/MAPPING.md
//! "Assemblies: the plugin"): the design is opened once and nothing is measured; a part whose
//! stored solid SolidCraft does not import (the part's import feature fails) is left out and
//! named, with its occurrences, and the rest of the assembly stays. A part whose solid comes
//! in as surfaces stays in and is named.
//!
//! Nothing here runs SolidCraft: the caller gives a [`Host`] (the plugin: the `evaluate`
//! interface; `autodesk2sc`: `solidcraft-cli`), as `selfcheck` does for a part.

use std::collections::HashMap;

use serde_json::Value;

use crate::assembly_constraints::{self, Prepared};
use crate::assembly_design::{self, Content, Leave, Plan, Written, SOLID_REFUSED};
use crate::assembly_history;
use crate::assembly_joints;
use crate::budget;
use crate::selfcheck;

/// What opens a design document and says what SolidCraft makes of it.
pub trait Host {
    /// Opens `design` in place of the one before, measuring nothing: `timeline` (`id`,
    /// `name`, `error`, `warning`, `ms` of each feature, as the command `document.inspect
    /// {"bodies": false}` gives it) and `body_count` (`inspect.measure {"names_only":
    /// true}`). `Err` when SolidCraft could not be asked or does not open the design at all.
    fn open(&mut self, design: &Value) -> Result<Value, String>;
    /// As [`Host::open`], and then the `commands` (`assembly.constraint.create`) on the design
    /// opened: the answer also holds `constraints` (`replies`: one per command, `conflicts`:
    /// `joint.list`'s after them, `joints`: the document's `assembly.joints` as SolidCraft
    /// saves them), or `refused` (`index`: the command SolidCraft refused, `why`) when one of
    /// them is refused, which ends the run. A host that cannot says so.
    fn open_with(&mut self, design: &Value, commands: &[Value]) -> Result<Value, String> {
        if commands.is_empty() {
            self.open(design)
        } else {
            Err("this host does not make constraints".into())
        }
    }
    /// Opens `design` with its joints as it is (its own flags) and gives `joint.list`'s
    /// `conflicts` (`joint`, `name`, `why`): the proof that the joints made hold where the
    /// design is opened ([`assembly_constraints::prove_at_open`]). A host that cannot says so.
    fn joint_conflicts(&mut self, _design: &Value) -> Result<Vec<Value>, String> {
        Err("this host does not open designs with joints".into())
    }
    /// Opens the stand-in design that proves the plugin's joints ([`assembly_joints::proof`])
    /// with nothing held, lets SolidCraft solve its joints (`timeline.roll_to` to the end) and
    /// gives `inspect.measure`'s answer for its bodies. A host that cannot says so.
    fn settle(&mut self, _design: &Value) -> Result<Value, String> {
        Err("this host does not open stand-in designs".into())
    }
    /// The bodies of the design opened last with its timeline rolled to just after the feature
    /// with the id `last` (the last feature of the parts' histories; the import features after
    /// it are then not built), as `inspect.measure` gives them, and the timeline rolled to its
    /// end again. A host that cannot says so.
    fn history_bodies(&mut self, _last: u64) -> Result<Value, String> {
        Err("this host does not measure the parts' histories".into())
    }
    /// Whether the user gave up; the check then ends with what it has.
    fn cancelled(&mut self) -> bool {
        false
    }
}

/// How much the check may cost. The plugin cannot read a clock, so the time is estimated
/// from the size before a design is opened and from SolidCraft's own times after.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    /// Estimated time in SolidCraft (ms) for everything the check opens.
    pub ms: f64,
    /// The most designs opened.
    pub rounds: usize,
}

impl Budget {
    /// The plugin's, and so `autodesk2sc --as-plugin`'s: SolidCraft stops the plugin after 600 s,
    /// its time inside `evaluate` counted, and the plugin's own work takes up to a minute.
    pub const PLUGIN: Budget = Budget {
        ms: 400_000.0,
        rounds: 3,
    };
    /// No limit (the command line, tests).
    pub const NONE: Budget = Budget {
        ms: f64::INFINITY,
        rounds: usize::MAX,
    };
}

/// What becomes of the assembly's constraints and joints in the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constraints {
    /// Not written (tests).
    Off,
    /// Made by SolidCraft on the design opened and proved by opening it with them (the
    /// command line: `solidcraft-cli` runs any command).
    Made,
    /// The plugin's: `evaluate` opens and measures a design and runs no other command, so the
    /// joints are written as SolidCraft saves them and proved on a stand-in design
    /// (`assembly_joints`); constraints are not written.
    ByHand,
}

/// The time SolidCraft is taken to need for the stand-in design of `joints` joints, ms (three
/// boxes an occurrence, the joints solved once).
pub fn proof_ms(joints: usize) -> f64 {
    500.0 + 5.0 * joints as f64
}

/// A part left out because SolidCraft does not import its solid.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    /// The entry of [`Plan::parts`].
    pub part: usize,
    pub name: String,
    /// SolidCraft's reason.
    pub reason: String,
}

/// How the check ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// SolidCraft opened the design that is handed over and no feature of it failed.
    Opened,
    /// Parts SolidCraft refuses are left out; the design without them was not opened again
    /// (why: the budget, or the host could not be asked again).
    LeftOutUnopened(String),
    /// No part is placed: there is nothing SolidCraft could refuse.
    NothingPlaced,
    /// SolidCraft was not asked, or gave no answer (why): the design is handed over as it
    /// was written. A part whose solid SolidCraft does not import is then still in it.
    Unchecked(String),
}

/// The design that is handed over and what the check found.
pub struct Checked {
    pub written: Written,
    pub outcome: Outcome,
    pub refused: Vec<Refused>,
    /// Parts whose solid SolidCraft imports as surfaces (name, its words): placed, but no
    /// closed solid.
    pub as_surfaces: Vec<(String, String)>,
    /// The bodies SolidCraft counts in the design, when it was opened.
    pub bodies: Option<u64>,
    /// Designs opened, and the estimated time in SolidCraft for them (ms).
    pub opened: usize,
    pub estimated_ms: f64,
    /// Constraints SolidCraft refused to make (the plan's constraint, its reason).
    pub refused_constraints: Vec<(usize, String)>,
    /// Why SolidCraft gave no answer when it was asked to make the constraints (they were
    /// then not asked again).
    pub constraints_failed: Option<String>,
    /// The time the openings that ended in a refused constraint are estimated to have taken, ms:
    /// the time SolidCraft gives for building their features when it is longer than the estimate.
    pub refusals_ms: f64,
    /// The longest time SolidCraft gave for building the features of an opening that ended in a
    /// refused constraint, ms (0: none given): what the next opening costs at least.
    pub refused_open_ms: f64,
    /// The constraints were no longer asked for after refusals.
    pub stopped_asking: bool,
    /// The time SolidCraft gave for building the features of the last opening that made
    /// constraints, ms, and that time when it was over [`budget::CONSTRAINTS_OPEN_MS`]: the
    /// constraints are then left out and not asked again ([`slow_words`]).
    pub constraints_open_ms: Option<f64>,
    pub slow_open: Option<f64>,
    /// The share of `refusals_ms` and the refusals that were the opened assembly's own
    /// constraints, and why those of sub-assembly files are no longer asked, once they are not.
    top_refusals_ms: f64,
    top_refusals: usize,
    inner_off: Option<assembly_constraints::Left>,
    /// The plugin's joints as they were written into the design opened, and why they were not
    /// proved when the stand-in design gave no answer.
    hand: Option<assembly_constraints::Outcome>,
    proof_failed: Option<String>,
    /// The time the stand-in design is estimated to take, ms (in `estimated_ms`), and whether it
    /// was opened (not counted in `opened`, the openings of the design itself).
    pub proof_ms: f64,
    pub proof_opened: bool,
    /// Designs opened with parts' histories whose bodies did not all come out as alone, and
    /// whether the histories in the design handed over are proved to (true without any).
    pub history_rounds: usize,
    pub histories_proved: bool,
    /// Designs of the parts' histories alone that were opened ([`histories_alone`]; not
    /// counted in `opened`).
    pub history_proofs: usize,
    /// The commands asked with the design that was handed over, and SolidCraft's answer.
    prepared: Option<Prepared>,
    answer: Option<Value>,
}

/// The most designs opened with parts' histories that do not come out as alone: after them
/// every part is its solid.
pub const MOST_HISTORY_ROUNDS: usize = 2;
/// The most designs of the histories alone opened with histories that do not come out as
/// alone ([`histories_alone`]): after them every part is its solid.
pub const MOST_HISTORY_PROOFS: usize = 4;

/// Why a changed solid is not placed when SolidCraft does not import it.
pub const CHANGED_REFUSED: &str = "SolidCraft does not import it";
/// Not a command: where the commands to make ([`Host::open_with`]) pass from the opened
/// assembly's constraints to those of sub-assembly files. The host lists the joints and saves
/// the document there as well, and when a command after it is refused, gives the answer for
/// those before it (`partial`): so a design whose opening is too slow for the constraints of
/// sub-assemblies is not opened once more for the opened assembly's alone.
pub const CHECKPOINT: &str = "@constraints.checkpoint";

/// SolidCraft's words for a solid it brings in as surfaces (a feature's `warning`).
const AS_SURFACES: &str = "imported as surfaces";

/// Grounds every occurrence of `design` and gives back their flags as they were; with
/// `again`, puts those flags back.
fn ground_all(design: &mut Value, again: Option<Vec<Value>>) -> Vec<Value> {
    let Some(list) = design["occurrences"].as_array_mut() else {
        return Vec::new();
    };
    match again {
        None => list
            .iter_mut()
            .map(|o| std::mem::replace(&mut o["grounded"], Value::Bool(true)))
            .collect(),
        Some(flags) => {
            for (o, g) in list.iter_mut().zip(flags) {
                o["grounded"] = g;
            }
            Vec::new()
        }
    }
}

/// The time the features of a reply's timeline took, ms.
fn timeline_ms(reply: &Value) -> f64 {
    let timeline = reply.get("timeline").and_then(Value::as_array);
    timeline
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("ms").and_then(Value::as_f64))
        .sum()
}

/// After a refused constraint of a sub-assembly file in an opening whose answer holds the
/// opened assembly's constraints made before the [`CHECKPOINT`] (`partial`): when the
/// constraints of sub-assemblies are no longer asked now (the opening's own time, refusals), the
/// commands of the opened assembly's alone and the opening's answer for them, so that the design
/// is not opened again for them. The commands must be exactly those made before the checkpoint.
fn taken_before(
    plan: &Plan,
    out: &mut Checked,
    prepared: &Prepared,
    reply: &Value,
    next_ms: f64,
) -> Option<(Prepared, Value)> {
    let partial = reply.get("partial")?;
    let made = partial["replies"].as_array()?.len();
    let refused = reply["refused"]["index"].as_u64()? as usize;
    let top = assembly_constraints::top_len(plan);
    if out.inner_off.is_some()
        || refused < made
        || prepared.asks.get(refused)?.constraint < top
        || reply.get("timeline").is_none()
    {
        return None;
    }
    let open_ms =
        selfcheck::Budget::time_of_solid(out.written.step_bytes()).max(out.refused_open_ms);
    let next = next_ms.max(out.refused_open_ms);
    let asking = out.refused_constraints.is_empty()
        || (out.refused_constraints.len() < assembly_constraints::MOST_REFUSED
            && out.refusals_ms + next <= assembly_constraints::MOST_REFUSED_MS);
    let off = assembly_constraints::inner_off(&out.written, open_ms, asking)?;
    let alone = assembly_constraints::prepare(
        plan,
        &out.written,
        &out.refused_constraints,
        !out.stopped_asking,
        Some(&off),
    );
    let before: Vec<Value> = prepared.asks[..made]
        .iter()
        .map(|a| a.command.clone())
        .collect();
    if alone.commands() != before {
        return None;
    }
    out.inner_off = Some(off);
    let mut answer = serde_json::json!({ "timeline": reply["timeline"], "body_count": reply["body_count"], "constraints": partial });
    if answer["body_count"].is_null() {
        answer.as_object_mut()?.remove("body_count");
    }
    Some((alone, answer))
}

/// Why the constraints are not written after an opening that made them took SolidCraft `ms`
/// (more than [`budget::CONSTRAINTS_OPEN_MS`]).
pub fn slow_words(ms: f64) -> String {
    format!(
        "SolidCraft took {:.0} s to open this design and make them, more than the {:.0} s within which constraints are written: proving them opens the design once more, and both openings would take too long",
        ms / 1000.0,
        budget::CONSTRAINTS_OPEN_MS / 1000.0
    )
}

/// Why the constraints of sub-assembly files are not made in `written` by its size alone, as the
/// first opening would decide it: also when SolidCraft is not asked (`--no-run`), so that what
/// is counted to make is what `--check-only` makes (the assembly check takes that route only for
/// a design with constraints to make, and opens it once more when none is made).
fn nested_off_by_size(plan: &Plan, written: &Written) -> Option<assembly_constraints::Left> {
    match plan.nested.is_empty() {
        true => None,
        false => assembly_constraints::inner_off(
            written,
            selfcheck::Budget::time_of_solid(written.step_bytes()),
            true,
        ),
    }
}

/// The loss a refused part's occurrences are gathered under.
pub fn refused_leave(name: &str, file: &str, reason: &str) -> Leave {
    Leave {
        severity: "dropped",
        code: SOLID_REFUSED,
        subject: name.to_string(),
        message: format!("part {file}: SolidCraft does not import its stored solid ({reason})"),
    }
}

/// Writes the design of `plan` and checks it with `host` within `budget`: while SolidCraft
/// names import features that fail, their parts are left out (`PartDef::left_out`, code
/// [`SOLID_REFUSED`]) and the design is written and opened again. `host`: none when
/// SolidCraft is not asked at all (`why_no_host` says why). The check never costs the
/// design: whatever the host answers, a design is given. With `constraints`, the plan's
/// constraints are made by SolidCraft on the design it opens (`assembly_constraints`): one it
/// refuses is left out and the design opened again, at most
/// [`assembly_constraints::MOST_REFUSED_MS`]; the joints it makes are put into the design
/// when SolidCraft finds no conflict for them in the design with them opened once more.
/// With [`Constraints::ByHand`] (the plugin) the joints are written without SolidCraft making
/// them and proved on a stand-in design (`assembly_joints`), and go into the design before it
/// is opened; the constraints are not written.
pub fn check(
    plan: &mut Plan,
    mut host: Option<&mut dyn Host>,
    why_no_host: &str,
    budget: &Budget,
    mode: Constraints,
) -> Checked {
    let constraints = mode == Constraints::Made;
    let mut out = run(plan, host.as_deref_mut(), why_no_host, budget, mode);
    if out.written.history_features > 0 && !out.histories_proved && plan.content == Content::Checked
    {
        // histories that were not seen to hold beside each other are not handed over: the
        // design is then the one of the parts' solids, as it would be without them
        let why = match &out.outcome {
            Outcome::LeftOutUnopened(why) | Outcome::Unchecked(why) => {
                why.lines().next().unwrap_or("").to_string()
            }
            _ => String::new(),
        };
        let written = std::mem::replace(&mut out.written, Written::empty());
        written.give_back(plan);
        for p in plan.parts.iter_mut().filter(|p| p.history.is_some()) {
            p.back_to_solid(
                assembly_history::UNCHECKED,
                format!("the assembled design was not opened with it: {why}"),
            );
        }
        out.written = assembly_design::write(plan);
    }
    if mode == Constraints::ByHand {
        let said = match &out.outcome {
            _ if out.constraints_failed.is_some() => Some(format!(
                "SolidCraft did not open the design with them ({})",
                out.constraints_failed
                    .as_deref()
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or("")
            )),
            Outcome::NothingPlaced => Some("no part is placed".to_string()),
            Outcome::LeftOutUnopened(why) | Outcome::Unchecked(why) => Some(format!(
                "SolidCraft did not open the design with them ({})",
                why.lines().next().unwrap_or("")
            )),
            Outcome::Opened => None,
        };
        if let Some(j) = out.written.json["assembly"].as_object_mut() {
            j.remove("joints");
        }
        let outcome = match (out.hand.take(), &said) {
            (Some(o), None) => o,
            (_, why) => {
                let prepared = assembly_constraints::prepare(plan, &out.written, &[], true, None);
                let why = why.clone().unwrap_or_else(|| why_no_host.to_string());
                assembly_constraints::by_hand(plan, &prepared, &out.written.json, Err(&why))
            }
        };
        assembly_constraints::finish(plan, &mut out.written, outcome, said.as_deref());
        return out;
    }
    let said = match &out.outcome {
        _ if !constraints => Some("not written here yet".to_string()),
        _ if out.constraints_failed.is_some() => Some(format!(
            "SolidCraft gave no answer when asked to make them ({})",
            out.constraints_failed
                .as_deref()
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or("")
        )),
        _ if out.slow_open.is_some() => Some(slow_words(out.slow_open.unwrap_or(0.0))),
        Outcome::Opened => None,
        Outcome::LeftOutUnopened(why) | Outcome::Unchecked(why) => Some(format!(
            "SolidCraft did not open the design with them ({})",
            why.lines().next().unwrap_or("")
        )),
        Outcome::NothingPlaced => Some("no part is placed".to_string()),
    };
    let inner_off = out
        .inner_off
        .clone()
        .or_else(|| nested_off_by_size(plan, &out.written));
    let prepared = match (out.prepared.take(), &out.answer) {
        (Some(p), Some(_)) => p,
        _ => assembly_constraints::prepare(
            plan,
            &out.written,
            &out.refused_constraints,
            !out.stopped_asking,
            inner_off.as_ref(),
        ),
    };
    let answer = out.answer.take();
    let mut outcome = assembly_constraints::adopt(
        plan,
        &prepared,
        answer.as_ref(),
        said.as_deref().unwrap_or(""),
    );
    if !outcome.joints.is_empty() {
        // the proof: the design as it is handed over, opened with its joints
        let design = assembly_constraints::with_joints(&out.written, &outcome);
        let conflicts = match host {
            Some(h) => h.joint_conflicts(&design),
            None => Err("SolidCraft was not asked".into()),
        };
        out.opened += 1;
        assembly_constraints::prove_at_open(&out.written.json, &mut outcome, conflicts);
    }
    assembly_constraints::finish(plan, &mut out.written, outcome, said.as_deref());
    out
}

/// The STEP texts held for the parts that come in with their history: what the design of the
/// solids holds beside the one written.
fn held_for_histories(plan: &Plan) -> usize {
    plan.parts
        .iter()
        .filter(|p| p.history.is_some())
        .filter_map(|p| p.body.as_ref().ok())
        .map(|b| b.step.len())
        .sum()
}

/// Which of the parts' histories hold beside each other, found on the design of the
/// histories alone (the written design without its import features: a body brought in whole
/// neither changes a history nor is changed by one, and the histories stand before them, so
/// that design builds the histories as the whole one does, in the time of the histories and
/// not of the solids). A part with a feature that fails there, or whose bodies are not those
/// its history built alone ([`assembly_history::not_as_alone`]), goes back to its solid and
/// the rest is opened again, [`MOST_HISTORY_PROOFS`] times at most; no answer: every history
/// goes. The whole design is still proved when it is opened. Asked only for two parts with
/// a history or more, with [`Content::Checked`], and while the time pays for this design,
/// the whole one and the one of the solids after it.
fn histories_alone(plan: &mut Plan, host: &mut dyn Host, out: &mut Checked, budget: &Budget) {
    if plan.content != Content::Checked {
        return;
    }
    loop {
        let histories = out.written.history_features;
        if out.written.history_parts.len() < 2 || host.cancelled() {
            return;
        }
        let whole =
            selfcheck::Budget::time_of_solid(out.written.step_bytes()) + out.written.history_ms;
        let after =
            selfcheck::Budget::time_of_solid(out.written.step_bytes() + held_for_histories(plan));
        if plan.checks_ms + out.estimated_ms + out.written.history_ms + whole + after > budget.ms {
            return;
        }
        // the design without the import features (their texts are not copied)
        let all = out.written.json["features"].take();
        let mut design = out.written.json.clone();
        design["features"] = Value::Array(
            all.as_array()
                .map(|a| a[..histories.min(a.len())].to_vec())
                .unwrap_or_default(),
        );
        out.written.json["features"] = all;
        let ids: Vec<Option<u64>> = design["features"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f["id"].as_u64())
            .collect();
        let reply = host.open(&design);
        drop(design);
        out.history_proofs += 1;
        let mut back: Vec<(usize, String)> = Vec::new();
        match reply {
            Ok(reply) => {
                out.estimated_ms += selfcheck::Budget::time(timeline_ms(&reply), 0);
                for (id, name, error) in selfcheck::failed_features(&reply) {
                    let part = ids
                        .iter()
                        .position(|i| *i == Some(id))
                        .and_then(|k| out.written.feature_parts.get(k).copied());
                    if let Some(part) = part.filter(|p| !back.iter().any(|b| b.0 == *p)) {
                        back.push((
                            part,
                            format!(
                                "its feature {name} fails beside the other parts' histories: {}",
                                error.lines().next().unwrap_or("")
                            ),
                        ));
                    }
                }
                if back.is_empty() {
                    let last = ids.last().copied().flatten().unwrap_or(0);
                    match host
                        .history_bodies(last)
                        .and_then(|m| assembly_history::not_as_alone(plan, &out.written, &m))
                    {
                        Ok(differ) => back = differ,
                        Err(e) => {
                            let why = format!("the bodies of the parts' histories beside each other could not be compared with those of the parts alone ({})", e.lines().next().unwrap_or(""));
                            back = out
                                .written
                                .history_parts
                                .iter()
                                .map(|h| (h.0, why.clone()))
                                .collect();
                        }
                    }
                }
            }
            Err(e) => {
                out.estimated_ms += out.written.history_ms;
                let why = format!(
                    "SolidCraft did not open the parts' histories beside each other ({})",
                    e.lines().next().unwrap_or("")
                );
                back = out
                    .written
                    .history_parts
                    .iter()
                    .map(|h| (h.0, why.clone()))
                    .collect();
            }
        }
        if back.is_empty() {
            return;
        }
        let written = std::mem::replace(&mut out.written, Written::empty());
        written.give_back(plan);
        for (part, why) in back {
            plan.parts[part].back_to_solid(assembly_history::COMBINED, why);
        }
        if out.history_proofs >= MOST_HISTORY_PROOFS {
            for p in plan.parts.iter_mut().filter(|p| p.history.is_some()) {
                p.back_to_solid(assembly_history::COMBINED, format!("the parts' histories were opened beside each other {MOST_HISTORY_PROOFS} times and did not come out as alone, and are not opened again"));
            }
        }
        out.written = assembly_design::write(plan);
    }
}

fn run<'h>(
    plan: &mut Plan,
    mut host: Option<&mut (dyn Host + 'h)>,
    why_no_host: &str,
    budget: &Budget,
    mode: Constraints,
) -> Checked {
    let constraints = mode == Constraints::Made;
    // the plugin's joints: whether each (by the plan's constraint) holds on the stand-in design
    let mut held: Option<Result<HashMap<(usize, usize), bool>, String>> = None;
    let mut out = Checked {
        written: assembly_design::write(plan),
        outcome: Outcome::NothingPlaced,
        refused: Vec::new(),
        as_surfaces: Vec::new(),
        bodies: None,
        opened: 0,
        estimated_ms: 0.0,
        refused_constraints: Vec::new(),
        constraints_failed: None,
        refusals_ms: 0.0,
        refused_open_ms: 0.0,
        stopped_asking: false,
        constraints_open_ms: None,
        slow_open: None,
        top_refusals_ms: 0.0,
        top_refusals: 0,
        inner_off: None,
        hand: None,
        proof_failed: None,
        proof_ms: 0.0,
        proof_opened: false,
        history_rounds: 0,
        histories_proved: false,
        history_proofs: 0,
        prepared: None,
        answer: None,
    };
    if let Some(host) = host.as_deref_mut() {
        histories_alone(plan, host, &mut out, budget);
    }
    // the time the next open is taken to cost: before anything is known, from the size
    let mut next_ms =
        selfcheck::Budget::time_of_solid(out.written.step_bytes()) + out.written.history_ms;
    // the checks of the parts' histories took of the same time
    let before_ms = plan.checks_ms;
    loop {
        if out.written.feature_parts.is_empty()
            && out.written.changed_features.is_empty()
            && out.written.bead_features.is_empty()
        {
            if out.refused.is_empty() {
                out.outcome = Outcome::NothingPlaced;
            }
            return out;
        }
        let stop = |why: String, refused: &[Refused]| match refused.is_empty() {
            true => Outcome::Unchecked(why),
            false => Outcome::LeftOutUnopened(why),
        };
        let Some(host) = host.as_deref_mut() else {
            out.outcome = Outcome::Unchecked(why_no_host.to_string());
            return out;
        };
        if host.cancelled() {
            out.outcome = stop("the import was cancelled".into(), &out.refused);
            return out;
        }
        // a design with histories is opened only when the time pays for it and for the design
        // of the solids after it, should the histories not hold beside each other: so the
        // histories never cost the user the opened design
        if out.written.history_features > 0 && plan.content == Content::Checked {
            let after = selfcheck::Budget::time_of_solid(
                out.written.step_bytes() + held_for_histories(plan),
            );
            let spent = before_ms + out.estimated_ms;
            if spent + next_ms + after > budget.ms {
                let why = format!(
                    "opening the assembled design with the parts' histories and, should they not hold there, once more with the solids is estimated to take SolidCraft {:.0} s, and {:.0} s are left of the {:.0} s the import has for everything it asks of SolidCraft",
                    (next_ms + after) / 1000.0,
                    (budget.ms - spent).max(0.0) / 1000.0,
                    budget.ms / 1000.0
                );
                let written = std::mem::replace(&mut out.written, Written::empty());
                written.give_back(plan);
                for p in plan.parts.iter_mut().filter(|p| p.history.is_some()) {
                    p.back_to_solid(assembly_history::OVER_BUDGET, why.clone());
                }
                out.written = assembly_design::write(plan);
                next_ms = selfcheck::Budget::time_of_solid(out.written.step_bytes());
            }
        }
        // (a design opened for the histories does not count among the designs opened for refused solids)
        if out.opened.saturating_sub(out.history_rounds) >= budget.rounds
            || before_ms + out.estimated_ms + next_ms > budget.ms
        {
            let why = format!(
                "opening a design of {:.1} MB is estimated to take SolidCraft {:.0} s, after {:.0} s for {} opened before{}, and the import has {:.0} s for it",
                out.written.step_bytes() as f64 / 1e6,
                next_ms / 1000.0,
                out.estimated_ms / 1000.0,
                out.opened,
                if before_ms > 0.0 { format!(" and {:.0} s for the checks of the parts' histories", before_ms / 1000.0) } else { String::new() },
                budget.ms / 1000.0
            );
            out.outcome = stop(why, &out.refused);
            return out;
        }
        let prepared =
            match constraints && out.constraints_failed.is_none() && out.slow_open.is_none() {
                true => {
                    // the opened assembly's own by its own refusals; those of sub-assembly files by
                    // all refusals and the estimate of this design's opening, so that they never
                    // cost the opened assembly its constraints; for those of sub-assembly files the
                    // estimate is the time SolidCraft took for an opening that ended in a refusal,
                    // when that was longer (one part can take far longer than its size tells)
                    let within = |refused: usize, ms: f64, next: f64| {
                        refused == 0
                            || (refused < assembly_constraints::MOST_REFUSED
                                && ms + next <= assembly_constraints::MOST_REFUSED_MS)
                    };
                    let asking = within(out.top_refusals, out.top_refusals_ms, next_ms);
                    out.stopped_asking |= !asking;
                    if out.inner_off.is_none() && !plan.nested.is_empty() {
                        let open_ms = selfcheck::Budget::time_of_solid(out.written.step_bytes())
                            .max(out.refused_open_ms);
                        out.inner_off = assembly_constraints::inner_off(
                            &out.written,
                            open_ms,
                            within(
                                out.refused_constraints.len(),
                                out.refusals_ms,
                                next_ms.max(out.refused_open_ms),
                            ),
                        );
                    }
                    assembly_constraints::prepare(
                        plan,
                        &out.written,
                        &out.refused_constraints,
                        !out.stopped_asking,
                        out.inner_off.as_ref(),
                    )
                }
                false => Prepared::default(),
            };
        // the opened assembly's constraints first (each part in its own order), then a checkpoint
        // before those of sub-assemblies
        let mut prepared = prepared;
        let top_len = assembly_constraints::top_len(plan);
        prepared.asks.sort_by_key(|a| a.constraint >= top_len);
        let mut commands = prepared.commands();
        let top = prepared
            .asks
            .iter()
            .take_while(|a| a.constraint < top_len)
            .count();
        if top > 0 && top < commands.len() {
            commands.insert(top, serde_json::json!({ "command": CHECKPOINT }));
        }
        // the plugin's joints, proved once on their stand-in design, go into the design opened
        let mut hand = None;
        if mode == Constraints::ByHand && out.constraints_failed.is_none() {
            let prepared = assembly_constraints::prepare(plan, &out.written, &[], true, None);
            let joints: Vec<((usize, usize), Value)> = prepared
                .asks
                .iter()
                .filter(|a| a.command["command"] == "joint.create")
                .map(|a| ((a.constraint, a.copy), a.command.clone()))
                .collect();
            if held.is_none() && !joints.is_empty() {
                let commands: Vec<Value> = joints.iter().map(|j| j.1.clone()).collect();
                let proof = assembly_joints::proof(&commands, &out.written.json);
                out.proof_ms = proof_ms(commands.len());
                out.estimated_ms += out.proof_ms;
                out.proof_opened = true;
                held = Some(
                    host.settle(&proof.design)
                        .and_then(|m| assembly_joints::held(&proof, &m))
                        .map(|ok| joints.iter().map(|j| j.0).zip(ok).collect()),
                );
            }
            let empty = HashMap::new();
            let outcome = match &held {
                Some(Ok(h)) => {
                    assembly_constraints::by_hand(plan, &prepared, &out.written.json, Ok(h))
                }
                None => {
                    assembly_constraints::by_hand(plan, &prepared, &out.written.json, Ok(&empty))
                }
                Some(Err(e)) => {
                    out.proof_failed = Some(format!("not proved: SolidCraft gave no answer when it opened the joints on a stand-in design ({})", e.lines().next().unwrap_or("")));
                    assembly_constraints::by_hand(
                        plan,
                        &prepared,
                        &out.written.json,
                        Err(out.proof_failed.as_deref().unwrap_or("")),
                    )
                }
            };
            if !outcome.joints.is_empty() {
                assembly_constraints::put_joints(&mut out.written.json, outcome.joints.clone());
            }
            hand = Some(outcome);
        }
        let with_joints = hand.as_ref().is_some_and(|o| !o.joints.is_empty());
        let asked = if commands.is_empty() {
            host.open(&out.written.json)
        } else {
            // every occurrence grounded while they are made: each is made exactly where the parts
            // stand, and one that does not hold there is a conflict, not a move (a part inside a
            // sub-assembly is not held by the rigid group; WORKING-NOTES); the design keeps its own
            let held = ground_all(&mut out.written.json, None);
            let asked = host.open_with(&out.written.json, &commands);
            ground_all(&mut out.written.json, Some(held));
            asked
        };
        let mut reply = match asked {
            Ok(reply) => reply,
            Err(e) if with_joints => {
                // the design is opened again without the joints: the check does not depend on them
                out.constraints_failed = Some(e);
                if let Some(j) = out.written.json["assembly"].as_object_mut() {
                    j.remove("joints");
                }
                out.opened += 1;
                out.estimated_ms += next_ms;
                continue;
            }
            Err(e) if !commands.is_empty() => {
                // the design is asked again without them: the check does not depend on them
                out.constraints_failed = Some(e);
                out.opened += 1;
                out.estimated_ms += next_ms;
                continue;
            }
            Err(e) => {
                out.outcome = stop(
                    format!("SolidCraft gave no answer on the design ({e})"),
                    &out.refused,
                );
                return out;
            }
        };
        out.opened += 1;
        let bytes = out.written.step_bytes();
        if let Some(refused) = reply.get("refused") {
            // a constraint SolidCraft does not make ended the run: the same design without it
            let at = refused["index"].as_u64().map(|i| i as usize);
            match at.and_then(|i| prepared.asks.get(i)) {
                Some(ask) => {
                    out.refused_constraints.push((
                        ask.constraint,
                        assembly_constraints::refusal(refused["why"].as_str().unwrap_or("")),
                    ));
                    let took = timeline_ms(&reply);
                    out.constraints_open_ms = Some(took);
                    out.refused_open_ms = out.refused_open_ms.max(took);
                    out.refusals_ms += next_ms.max(took);
                    if ask.constraint < assembly_constraints::top_len(plan) {
                        out.top_refusals += 1;
                        out.top_refusals_ms += next_ms;
                    }
                }
                None => {
                    out.outcome = stop(
                        format!(
                            "SolidCraft refused a command that is none of the constraints ({})",
                            refused["why"].as_str().unwrap_or("")
                        ),
                        &out.refused,
                    );
                    return out;
                }
            }
            let took = timeline_ms(&reply);
            if took > budget::CONSTRAINTS_OPEN_MS && reply.get("timeline").is_some() {
                // so slow an opening that the one proving them would not finish: no constraint
                // is asked again, and this opening's features answer for the design without them
                out.slow_open = Some(took);
                prepared = Prepared::default();
                let mut plain = serde_json::json!({ "timeline": reply["timeline"].take() });
                if let Some(n) = reply.get("body_count").filter(|n| !n.is_null()) {
                    plain["body_count"] = n.clone();
                }
                reply = plain;
            } else {
                match taken_before(plan, &mut out, &prepared, &reply, next_ms) {
                    // the constraints of sub-assemblies are given up: the opening's answer for the
                    // opened assembly's is the answer, as if they had been asked alone
                    Some((alone, answer)) => {
                        prepared = alone;
                        reply = answer;
                    }
                    None => {
                        out.estimated_ms += next_ms;
                        continue;
                    }
                }
            }
        } else if !prepared.asks.is_empty() {
            let took = timeline_ms(&reply);
            out.constraints_open_ms = Some(took);
            if took > budget::CONSTRAINTS_OPEN_MS {
                // the opening that made them was so slow that the one proving them would not
                // finish: they are left out, and this opening answers for the design without them
                out.slow_open = Some(took);
                prepared = Prepared::default();
                if let Some(o) = reply.as_object_mut() {
                    o.remove("constraints");
                }
            }
        }
        out.estimated_ms += selfcheck::Budget::time(timeline_ms(&reply), bytes);
        let Some(timeline) = reply.get("timeline").and_then(Value::as_array) else {
            out.outcome = stop("SolidCraft's answer names no features".into(), &out.refused);
            return out;
        };
        // the features that failed, by their ids: an import feature's part is left out, a
        // part whose history fails beside the others comes in as its solid
        let ids: Vec<Option<u64>> = out.written.json["features"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f["id"].as_u64())
            .collect();
        let at = |id: u64| {
            ids.iter()
                .position(|i| *i == Some(id))
                .filter(|k| *k < out.written.feature_parts.len())
        };
        // a changed solid's import feature (after those of the parts): its entry of `plan.changed`
        let changed_at = |id: u64| {
            let k = ids.iter().position(|i| *i == Some(id))?;
            out.written
                .changed_features
                .get(k.checked_sub(out.written.feature_parts.len())?)
                .copied()
        };
        // a weldment's beads (after the changed solids): its entry of `plan.beads`
        let bead_at = |id: u64| {
            let k = ids.iter().position(|i| *i == Some(id))?;
            out.written
                .bead_features
                .get(k.checked_sub(
                    out.written.feature_parts.len() + out.written.changed_features.len(),
                )?)
                .copied()
        };
        let histories = out.written.history_features;
        let all_failed = selfcheck::failed_features(&reply);
        let mut failed: Vec<(usize, String)> = Vec::new();
        let mut back: Vec<(usize, String)> = Vec::new();
        let mut failed_changed: Vec<(usize, String)> = Vec::new();
        let mut failed_beads: Vec<(usize, String)> = Vec::new();
        for (id, name, error) in &all_failed {
            match at(*id) {
                None if bead_at(*id).is_some() => {
                    failed_beads.push((bead_at(*id).unwrap_or(0), error.clone()))
                }
                None if changed_at(*id).is_some() => {
                    failed_changed.push((changed_at(*id).unwrap_or(0), error.clone()))
                }
                Some(k) if k >= histories => {
                    failed.push((out.written.feature_parts[k], error.clone()))
                }
                Some(k)
                    if plan.content == Content::Checked
                        && !back.iter().any(|b| b.0 == out.written.feature_parts[k]) =>
                {
                    back.push((
                        out.written.feature_parts[k],
                        format!(
                            "its feature {name} fails in the assembled design: {}",
                            error.lines().next().unwrap_or("")
                        ),
                    ));
                }
                _ => {}
            }
        }
        let mut proved = histories == 0 || plan.content != Content::Checked;
        // histories kept on request stay whatever they build beside the others: named only
        let mut noted: Vec<(usize, String)> = Vec::new();
        if plan.content == Content::History {
            for (id, name, error) in &all_failed {
                if let Some(k) = at(*id).filter(|k| {
                    *k < histories && !noted.iter().any(|n| n.0 == out.written.feature_parts[*k])
                }) {
                    noted.push((
                        out.written.feature_parts[k],
                        format!(
                            "its feature {name} fails: {}",
                            error.lines().next().unwrap_or("")
                        ),
                    ));
                }
            }
        }
        if failed.is_empty()
            && back.is_empty()
            && failed_changed.is_empty()
            && failed_beads.is_empty()
        {
            if let Some((_, name, error)) = all_failed
                .iter()
                .find(|f| at(f.0).is_none() && changed_at(f.0).is_none() && bead_at(f.0).is_none())
            {
                // a failed feature that is no part's: nothing to leave out for it
                out.outcome = stop(format!("SolidCraft reports a failed feature that is none of the parts ({name}: {error})"), &out.refused);
                return out;
            }
            if !proved {
                // the proof that the histories hold beside each other: their bodies as alone
                let last = ids.get(histories - 1).copied().flatten().unwrap_or(0);
                match host
                    .history_bodies(last)
                    .and_then(|m| assembly_history::not_as_alone(plan, &out.written, &m))
                {
                    Ok(differ) => back = differ,
                    Err(e) => {
                        let why = format!("the bodies of the assembled design could not be compared with those of the parts alone ({})", e.lines().next().unwrap_or(""));
                        back = out
                            .written
                            .history_parts
                            .iter()
                            .map(|h| (h.0, why.clone()))
                            .collect();
                    }
                }
                proved = back.is_empty();
            }
            if plan.content == Content::History && histories > 0 && noted.is_empty() {
                let last = ids.get(histories - 1).copied().flatten().unwrap_or(0);
                noted = host
                    .history_bodies(last)
                    .and_then(|m| assembly_history::not_as_alone(plan, &out.written, &m))
                    .unwrap_or_default();
            }
            if !noted.is_empty() {
                let names: Vec<String> = noted
                    .iter()
                    .take(5)
                    .map(|(i, why)| format!("{} ({why})", plan.parts[*i].name))
                    .collect();
                let more = if noted.len() > 5 {
                    format!(", and {} more", noted.len() - 5)
                } else {
                    String::new()
                };
                let top = out.written.json["name"].as_str().unwrap_or("").to_string();
                out.written.losses.push(crate::model::Loss {
                    severity: "degraded",
                    subject: top,
                    message: format!("{} with the feature history kept on request do{} not build in the assembled design what the history builds alone (SolidCraft lets a feature of one part reach the bodies of another): {}{more}", if noted.len() == 1 { "1 part".to_string() } else { format!("{} parts", noted.len()) }, if noted.len() == 1 { "es" } else { "" }, names.join(", ")),
                    code: assembly_history::COMBINED,
                });
            }
        }
        if failed.is_empty()
            && back.is_empty()
            && failed_changed.is_empty()
            && failed_beads.is_empty()
        {
            out.histories_proved = proved;
            out.bodies = reply.get("body_count").and_then(Value::as_u64);
            out.as_surfaces = timeline
                .iter()
                .filter_map(|f| {
                    let warning = f.get("warning")?.as_str()?;
                    let said = warning.split("; ").find(|w| w.contains(AS_SURFACES))?;
                    at(f.get("id")?.as_u64()?).filter(|k| *k >= histories)?;
                    Some((
                        f.get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        said.to_string(),
                    ))
                })
                .collect();
            out.outcome = Outcome::Opened;
            out.hand = hand;
            if !prepared.asks.is_empty() {
                out.answer = reply.get("constraints").cloned();
                out.prepared = Some(prepared);
            }
            return out;
        }
        // the design without them: they took no time worth counting, the others theirs
        let failed_ids: Vec<u64> = all_failed.iter().map(|f| f.0).collect();
        let kept_ms: f64 = timeline
            .iter()
            .filter(|f| {
                f.get("id")
                    .and_then(Value::as_u64)
                    .is_none_or(|id| !failed_ids.contains(&id))
            })
            .filter_map(|f| f.get("ms").and_then(Value::as_f64))
            .sum();
        let written = std::mem::replace(&mut out.written, Written::empty());
        written.give_back(plan);
        for (part, reason) in failed {
            let p = &mut plan.parts[part];
            p.left_out = Some(refused_leave(&p.name, &p.file, &reason));
            out.refused.push(Refused {
                part,
                name: p.name.clone(),
                reason,
            });
        }
        // a changed solid SolidCraft does not import: its occurrence is placed as its part
        for (c, reason) in failed_changed {
            if let Some(c) = plan.changed.get_mut(c) {
                c.body = Err(vec![format!(
                    "{CHANGED_REFUSED} ({})",
                    reason.lines().next().unwrap_or("")
                )]);
            }
        }
        // weld beads SolidCraft does not import: not placed, named
        for (b, reason) in failed_beads {
            if let Some(b) = plan.beads.get_mut(b) {
                b.body = Err(vec![format!(
                    "{CHANGED_REFUSED} ({})",
                    reason.lines().next().unwrap_or("")
                )]);
            }
        }
        if !back.is_empty() {
            out.history_rounds += 1;
            for (part, why) in back {
                plan.parts[part].back_to_solid(assembly_history::COMBINED, why);
            }
            if out.history_rounds >= MOST_HISTORY_ROUNDS {
                for p in plan.parts.iter_mut().filter(|p| p.history.is_some()) {
                    p.back_to_solid(assembly_history::COMBINED, format!("the assembled design was opened {MOST_HISTORY_ROUNDS} times with parts' histories that did not come out as alone, and is not opened with them again"));
                }
            }
        }
        out.written = assembly_design::write(plan);
        next_ms = selfcheck::Budget::time(kept_ms, out.written.step_bytes()).max(
            selfcheck::Budget::time_of_solid(out.written.step_bytes()) + out.written.history_ms,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly_design::{AsmDef, Body, PartDef, PlanOcc, Target};
    use crate::occurrences::Placement;
    use serde_json::json;

    fn part(name: &str) -> PartDef {
        PartDef {
            body: Ok(Body {
                step: format!("STEP of {name}"),
                solids: 1,
                faces: 0,
                pieces: 1,
                tolerance: Default::default(),
            }),
            ..PartDef::unread(name.into(), format!("{name}.ipt"))
        }
    }

    fn occ(name: &str, part: usize) -> PlanOcc {
        PlanOcc {
            id: 0,
            name: name.into(),
            target: Target::Part(part),
            placement: Ok(Placement::IDENTITY),
            suppressed: false,
            grounded: Some(false),
            pattern: false,
            weld_beads: false,
        }
    }

    /// `good` twice, `bad` twice, `worse` once, `odd` once.
    fn plan() -> Plan {
        Plan {
            assemblies: vec![AsmDef {
                name: "top".into(),
                file: "top.iam".into(),
                occurrences: Ok(vec![
                    occ("good:1", 0),
                    occ("bad:1", 1),
                    occ("good:2", 0),
                    occ("bad:2", 1),
                    occ("worse:1", 2),
                    occ("odd:1", 3),
                ]),
            }],
            parts: vec![part("good"), part("bad"), part("worse"), part("odd")],
            losses: Vec::new(),
            costs: None,
            constraints: None,
            nested: Vec::new(),
            content: Content::Solids,
            solids_why: String::new(),
            checks_ms: 0.0,
            features: Vec::new(),
            changed: Vec::new(),
            beads: Vec::new(),
        }
    }

    /// A stand-in for SolidCraft: refuses the import features whose STEP text is one of
    /// `refuses`, brings `odd` in as surfaces, and remembers what it was shown.
    struct StandIn {
        refuses: Vec<&'static str>,
        opened: Vec<Vec<String>>,
        fails_at: Option<usize>,
    }

    impl Host for StandIn {
        fn open(&mut self, design: &Value) -> Result<Value, String> {
            if self.fails_at == Some(self.opened.len()) {
                return Err("limit-exceeded".into());
            }
            let features = design["features"].as_array().unwrap();
            self.opened.push(
                features
                    .iter()
                    .map(|f| f["name"].as_str().unwrap().to_string())
                    .collect(),
            );
            let timeline: Vec<Value> = features
                .iter()
                .map(|f| {
                    let name = f["name"].as_str().unwrap();
                    let bad = self.refuses.iter().any(|r| f["step"] == format!("STEP of {r}"));
                    json!({ "id": f["id"], "name": name, "ms": if bad { 5.0 } else { 100.0 },
                            "error": if bad { json!(format!("STEP import: no bodies ({name})")) } else { Value::Null },
                            "warning": if name == "odd" { json!("solid #1: 2 seam edges added; solid #1: imported as surfaces: pcurves failed on 2 of 22 faces") } else { Value::Null } })
                })
                .collect();
            let bodies = design["occurrences"].as_array().unwrap().len() - 1;
            Ok(json!({ "timeline": timeline, "body_count": bodies }))
        }
    }

    #[test]
    fn a_refused_part_is_left_out_with_its_occurrences_and_the_rest_stays() {
        let mut plan = plan();
        let mut host = StandIn {
            refuses: vec!["bad", "worse"],
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut plan,
            Some(&mut host),
            "",
            &Budget::NONE,
            Constraints::Off,
        );
        // opened whole once, then once without the two parts SolidCraft named together
        assert_eq!(
            host.opened,
            [vec!["good", "bad", "worse", "odd"], vec!["good", "odd"]]
        );
        assert_eq!(c.outcome, Outcome::Opened);
        assert_eq!(
            c.refused
                .iter()
                .map(|r| (r.name.as_str(), r.reason.as_str()))
                .collect::<Vec<_>>(),
            [
                ("bad", "STEP import: no bodies (bad)"),
                ("worse", "STEP import: no bodies (worse)")
            ]
        );
        assert_eq!(c.bodies, Some(3));
        assert_eq!(c.opened, 2);
        // the design: the two parts are no components, their three occurrences are counted
        let names: Vec<&str> = c.written.json["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["top", "good", "odd"]);
        assert_eq!(c.written.totals["placed"], 3);
        assert_eq!(
            c.written.totals["left_out"],
            json!({ "part-solid-refused": 3 })
        );
        assert_eq!(c.written.totals["parts_refused"], 2);
        let item = c
            .written
            .losses
            .iter()
            .find(|l| l.code == SOLID_REFUSED && l.subject == "bad")
            .unwrap();
        assert_eq!(item.message, "part bad.ipt: SolidCraft does not import its stored solid (STEP import: no bodies (bad)); 2 occurrences left out: bad:1, bad:2");
        // the texts are held once: those of the parts that stay are in the document again
        assert_eq!(c.written.json["features"][0]["step"], "STEP of good");
        assert_eq!(plan.parts[0].body.as_ref().unwrap().step, "");
        assert_eq!(plan.parts[1].body.as_ref().unwrap().step, "STEP of bad");
        // a solid that comes in as surfaces stays, and is named
        assert_eq!(
            c.as_surfaces,
            [(
                "odd".to_string(),
                "solid #1: imported as surfaces: pcurves failed on 2 of 22 faces".to_string()
            )]
        );
    }

    /// A changed solid that SolidCraft does not import: its occurrence is placed as its part
    /// again, and the feature's item says why; the part stays.
    #[test]
    fn a_refused_changed_solid_places_its_part_again() {
        use crate::assembly_design::ChangedSolid;
        let mut plan = plan();
        plan.assemblies[0].occurrences.as_mut().unwrap()[0].id = 1;
        plan.changed = vec![ChangedSolid {
            assembly: 0,
            path: vec![1],
            body: Ok(Body {
                step: "STEP of bad".into(),
                solids: 1,
                faces: 0,
                pieces: 1,
                tolerance: Default::default(),
            }),
            index: 0,
        }];
        let mut host = StandIn {
            refuses: vec!["bad"],
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut plan,
            Some(&mut host),
            "",
            &Budget::NONE,
            Constraints::Off,
        );
        // the changed solid (named after good:1) and bad refused; then good placed whole
        assert_eq!(
            host.opened,
            [
                vec!["good", "bad", "worse", "odd", "good:1"],
                vec!["good", "worse", "odd"]
            ]
        );
        assert_eq!(c.outcome, Outcome::Opened);
        assert!(c.written.changed_features.is_empty());
        assert_eq!(c.written.instances[0].placed_as, None);
        assert_eq!(
            plan.changed[0].body.as_ref().unwrap_err(),
            &vec![format!(
                "{CHANGED_REFUSED} (STEP import: no bodies (good:1))"
            )]
        );
    }

    /// Weld beads that SolidCraft does not import: the design is opened again without them,
    /// their occurrence left out and named; the parts stay.
    #[test]
    fn refused_weld_beads_are_left_out_and_the_parts_stay() {
        use crate::assembly_design::{no_document, BeadSolid, BEADS_NOT_PLACED};
        let mut plan = plan();
        plan.assemblies[0]
            .occurrences
            .as_mut()
            .unwrap()
            .push(PlanOcc {
                id: 9,
                target: no_document(""),
                weld_beads: true,
                ..occ("", 0)
            });
        plan.beads = vec![BeadSolid {
            assembly: 0,
            occurrence: Ok(9),
            name: "Welds".into(),
            body: Ok(Body {
                step: "STEP of bad".into(),
                solids: 1,
                faces: 0,
                pieces: 1,
                tolerance: Default::default(),
            }),
            index: 1,
        }];
        let mut host = StandIn {
            refuses: vec!["bad"],
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut plan,
            Some(&mut host),
            "",
            &Budget::NONE,
            Constraints::Off,
        );
        assert_eq!(
            host.opened,
            [
                vec!["good", "bad", "worse", "odd", "Welds"],
                vec!["good", "worse", "odd"]
            ]
        );
        assert_eq!(c.outcome, Outcome::Opened);
        assert!(c.written.bead_features.is_empty() && c.written.bead_instances.is_empty());
        assert_eq!(
            plan.beads[0].body.as_ref().unwrap_err(),
            &vec![format!(
                "{CHANGED_REFUSED} (STEP import: no bodies (Welds))"
            )]
        );
        assert_eq!(c.written.totals["left_out"][BEADS_NOT_PLACED], 1);
    }

    #[test]
    fn a_design_without_a_refused_part_is_opened_once() {
        let mut plan = plan();
        let mut host = StandIn {
            refuses: Vec::new(),
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut plan,
            Some(&mut host),
            "",
            &Budget::PLUGIN,
            Constraints::Off,
        );
        assert_eq!(
            (c.outcome, c.opened, host.opened.len()),
            (Outcome::Opened, 1, 1)
        );
        assert!(c.refused.is_empty());
        // 4 features of 100 ms: twice their time and a millisecond for each KB
        assert!((c.estimated_ms - 800.0).abs() < 1.0, "{}", c.estimated_ms);
    }

    #[test]
    fn a_host_that_cannot_be_asked_leaves_the_design_and_says_so() {
        // no host at all
        let mut p = plan();
        let c = check(
            &mut p,
            None,
            "the check is switched off",
            &Budget::PLUGIN,
            Constraints::Off,
        );
        assert_eq!(
            c.outcome,
            Outcome::Unchecked("the check is switched off".into())
        );
        assert_eq!(c.written.json["features"].as_array().unwrap().len(), 4);
        // the host fails on the first design
        let mut p = plan();
        let mut host = StandIn {
            refuses: vec!["bad"],
            opened: Vec::new(),
            fails_at: Some(0),
        };
        let c = check(
            &mut p,
            Some(&mut host),
            "",
            &Budget::PLUGIN,
            Constraints::Off,
        );
        assert!(
            matches!(&c.outcome, Outcome::Unchecked(why) if why.contains("limit-exceeded")),
            "{:?}",
            c.outcome
        );
        assert_eq!(c.written.totals["placed"], 6);
        // the host fails on the second: the refused part stays out, the design is not opened again
        let mut p = plan();
        let mut host = StandIn {
            refuses: vec!["bad"],
            opened: Vec::new(),
            fails_at: Some(1),
        };
        let c = check(
            &mut p,
            Some(&mut host),
            "",
            &Budget::PLUGIN,
            Constraints::Off,
        );
        assert!(
            matches!(&c.outcome, Outcome::LeftOutUnopened(why) if why.contains("limit-exceeded")),
            "{:?}",
            c.outcome
        );
        assert_eq!(c.written.totals["placed"], 4);
        assert_eq!(c.refused.len(), 1);
    }

    #[test]
    fn a_used_up_budget_ends_the_check_with_a_design() {
        // no time for a first design
        let mut p = plan();
        let mut host = StandIn {
            refuses: vec!["bad"],
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut p,
            Some(&mut host),
            "",
            &Budget { ms: 0.0, rounds: 3 },
            Constraints::Off,
        );
        assert!(
            matches!(&c.outcome, Outcome::Unchecked(why) if why.contains("is estimated to take SolidCraft")),
            "{:?}",
            c.outcome
        );
        assert!(host.opened.is_empty());
        // one design only: the refused part is left out, the rest not opened again
        let mut p = plan();
        let c = check(
            &mut p,
            Some(&mut host),
            "",
            &Budget {
                ms: f64::INFINITY,
                rounds: 1,
            },
            Constraints::Off,
        );
        assert!(matches!(c.outcome, Outcome::LeftOutUnopened(_)));
        assert_eq!(
            (host.opened.len(), c.written.totals["placed"].as_u64()),
            (1, Some(4))
        );
    }

    #[test]
    fn the_constraints_of_sub_assemblies_are_not_counted_to_make_in_a_design_too_large_for_them() {
        use crate::assembly_constraints::PlanConstraints;
        let of = || PlanConstraints {
            read: Ok(Vec::new()),
            unread: 0,
            picks: HashMap::new(),
        };
        let mut w = Written::empty();
        let mut p = plan();
        assert!(
            nested_off_by_size(&p, &w).is_none(),
            "no constraints of sub-assemblies"
        );
        p.nested = vec![(1, of())];
        assert!(nested_off_by_size(&p, &w).is_none(), "a small design");
        // 17 MB of solids: 51 s estimated, above the 50 s
        w.json = json!({ "features": [{ "step": "x".repeat(17_000_000) }] });
        let off = nested_off_by_size(&p, &w).unwrap();
        assert!(off.reason.starts_with("not written: opening this design (17.0 MB of solids) is estimated to take SolidCraft 51 s"), "{}", off.reason);
    }

    #[test]
    fn nothing_placed_asks_nothing() {
        let mut p = plan();
        for part in &mut p.parts {
            part.body = Err(vec!["no solid".into()]);
        }
        let mut host = StandIn {
            refuses: Vec::new(),
            opened: Vec::new(),
            fails_at: None,
        };
        let c = check(
            &mut p,
            Some(&mut host),
            "",
            &Budget::PLUGIN,
            Constraints::Off,
        );
        assert_eq!(c.outcome, Outcome::NothingPlaced);
        assert!(host.opened.is_empty());
    }
}
