//! The feature histories of an assembly's parts (docs/inventor/MAPPING.md "Assemblies: parts with their
//! history"). Once every part's stored solid is read (`assembly_design::read`), each placed
//! part is read once more, the smallest file first: its history is converted and checked
//! alone against its stored solid by `selfcheck`, as for a part opened alone, and kept when
//! that rule keeps it. Whatever the rule does not keep comes in as the stored solid read
//! before and is named. That the histories kept also
//! hold beside each other in one design is proved by `assembly_check`
//! ([`not_as_alone`]).

use serde_json::Value;

use crate::assembly_design::{Built, Content, History, Kept, Plan, Target, Written};
use crate::oracle::Given;
use crate::{document, selfcheck, Reference};

/// What opens and measures the design of one part alone.
pub trait Hosts {
    /// Calls `check` with the host for the part named `name` (the check of a part opened
    /// alone asks the same of it).
    fn with(&mut self, name: &str, check: &mut dyn FnMut(&mut dyn selfcheck::Host));
    /// Whether the user gave up; the parts not asked yet then come in as their solids.
    fn cancelled(&mut self) -> bool {
        false
    }
}

/// How the histories are asked for.
pub struct Asking<'a> {
    /// `Checked` or `History` (with `Solids` nothing is read).
    pub content: Content,
    pub hosts: &'a mut dyn Hosts,
    /// Told before each part is read again: how many are done, of how many. `false` ends it.
    pub progress: &'a mut dyn FnMut(usize, usize) -> bool,
}

pub const DIFFERS: &str = "part-history-differs";
pub const LOST: &str = "part-history-lost-features";
pub const UNCHECKED: &str = "part-history-unchecked";
pub const COMBINED: &str = "part-history-combined";
pub const BODIES: &str = "part-history-bodies";
pub const UNREAD: &str = "part-history-unread";
pub const NONE: &str = "part-history-none";
pub const CANCELLED: &str = "part-history-cancelled";

/// Which parts some occurrence places (a part no occurrence places is not in the design).
fn placed(plan: &Plan) -> Vec<bool> {
    let mut out = vec![false; plan.parts.len()];
    for a in &plan.assemblies {
        for o in a.occurrences.iter().flatten() {
            if let (Target::Part(i), false, Ok(_)) = (&o.target, o.suppressed, &o.placement) {
                out[*i] = true;
            }
        }
    }
    out
}

/// A host that remembers what SolidCraft said of each design as it was opened.
struct Recording<'a> {
    inner: &'a mut dyn selfcheck::Host,
    /// The design that is open (a number made of its bytes).
    open: u64,
    /// Per design looked at to its end: its number, its bodies, its features' time (ms).
    looks: Vec<(u64, Vec<Built>, f64)>,
}

fn number(bytes: &[u8]) -> u64 {
    // FNV-1a
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The bodies of a reply of `inspect.measure`; none when one has no volume or no centre (an
/// open body, one that could not be measured): such a history cannot be found again.
pub fn bodies(reply: &Value) -> Option<Vec<Built>> {
    reply
        .get("bodies")?
        .as_array()?
        .iter()
        .map(|b| {
            let com = b.get("center_of_mass")?.as_array()?;
            Some(Built {
                volume: b.get("volume_mm3")?.as_f64()?,
                area: b.get("area_mm2")?.as_f64()?,
                com: [
                    com.first()?.as_f64()?,
                    com.get(1)?.as_f64()?,
                    com.get(2)?.as_f64()?,
                ],
            })
        })
        .collect()
}

fn timeline_ms(reply: &Value) -> f64 {
    reply
        .get("timeline")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("ms").and_then(Value::as_f64))
        .sum()
}

impl selfcheck::Host for Recording<'_> {
    fn open(&mut self, document: &Value, bytes: &[u8]) -> Result<(), String> {
        self.open = number(bytes);
        self.inner.open(document, bytes)
    }

    fn look(&mut self, after: Option<u64>) -> Result<Value, String> {
        let reply = self.inner.look(after)?;
        if after.is_none() && self.open != 0 {
            if let Some(built) = bodies(&reply) {
                self.looks.retain(|l| l.0 != self.open);
                self.looks.push((self.open, built, timeline_ms(&reply)));
            }
        }
        Ok(reply)
    }

    fn solid(&mut self, step: &str, stored: bool) -> Result<Value, String> {
        self.open = 0;
        self.inner.solid(step, stored)
    }

    fn cancelled(&mut self) -> bool {
        self.inner.cancelled()
    }
}

/// The history of the part `i` of `plan` from its file's bytes, checked alone, or why the
/// part stays its solid (code, words).
fn one(
    plan: &mut Plan,
    i: usize,
    data: Vec<u8>,
    prefix: &str,
    asking: &mut Asking,
    used_ms: &mut f64,
) -> Result<(History, Kept), (&'static str, String)> {
    let opened = crate::container::PartFile::open(&data, None)
        .map_err(|e| (UNREAD, format!("the file cannot be read again ({e})")))?;
    drop(data);
    let source = crate::Source::of(opened);
    let part = source
        .import_named(&[], &[], prefix)
        .map_err(|e| (UNREAD, format!("its history cannot be converted ({e})")))?;
    if part.import_only() {
        return Err((NONE, String::new()));
    }
    if !part.bodies.is_empty() {
        return Err((BODIES, String::new()));
    }
    let name = plan.parts[i].name.clone();
    let written = document::write(&part, &name);
    // a lost feature that counts is known before SolidCraft is asked, and the rule gives the
    // exact solid for it whatever the history measures: nothing is asked
    let lost =
        crate::oracle::lost_that_count(&part.features, part.losses.iter().chain(&written.losses));
    if !lost.is_empty() && asking.content != Content::History {
        return Err((LOST, lost.join(", ")));
    }
    let Ok(body) = plan.parts[i].body.as_mut() else {
        return Err((UNCHECKED, "the part has no stored solid".into()));
    };
    // the text held for the part is the reference: lent to the check, not written again
    let reference: Result<Reference, Vec<String>> = Ok(Reference {
        step: std::mem::take(&mut body.step),
        solids: body.solids,
        faces: body.faces,
        pieces: body.pieces,
        tolerance: body.tolerance,
    });
    let mut asked = Some((part, written));
    let mut found = None;
    asking.hosts.with(&name, &mut |host| {
        let Some((part, written)) = asked.take() else {
            return;
        };
        let mut recording = Recording {
            inner: host,
            open: 0,
            looks: Vec::new(),
        };
        let mut after = |feature: u32| source.body_after(feature, &name);
        let checked = selfcheck::check(
            part,
            written,
            &name,
            &reference,
            &mut recording,
            &mut after,
        );
        // the bodies of the design as it is kept, as SolidCraft built them alone
        let bytes = serde_json::to_vec(&checked.document).unwrap_or_default();
        let at = number(&bytes);
        let mut built = recording
            .looks
            .iter()
            .find(|l| l.0 == at && checked.looked_at)
            .map(|l| (l.1.clone(), l.2));
        let mut again = 0.0;
        if built.is_none()
            && matches!(
                checked.given(),
                Given::HistoryExact | Given::HistoryWithinTolerance
            )
        {
            use selfcheck::Host;
            if let Ok(reply) = recording
                .open(&checked.document, &bytes)
                .and_then(|()| recording.look(None))
            {
                again = selfcheck::open_ms(timeline_ms(&reply), bytes.len());
                built = bodies(&reply).map(|b| (b, timeline_ms(&reply)));
            }
        }
        found = Some((checked, built, bytes.len(), again));
    });
    if let (Ok(r), Ok(body)) = (reference, plan.parts[i].body.as_mut()) {
        body.step = r.step;
    }
    let Some((mut checked, built, bytes, again)) = found else {
        return Err((UNCHECKED, "SolidCraft was not asked".into()));
    };
    *used_ms = checked.spent.ms + again;
    let given = checked.given();
    let differences = || match &checked.compared {
        selfcheck::Compared::Solid { differences, .. } => differences.join(", "),
        selfcheck::Compared::Failed(e) => e.lines().next().unwrap_or("").to_string(),
        _ => String::new(),
    };
    let other_count = match (&checked.compared, &built) {
        (selfcheck::Compared::Solid { want, .. }, Some((b, _))) => {
            other_bodies(b.len(), want.bodies)
        }
        _ => None,
    };
    let not = match given {
        Given::HistoryExact | Given::HistoryWithinTolerance if built.is_none() => Some((
            UNCHECKED,
            "SolidCraft could not measure the bodies its history builds one by one".to_string(),
        )),
        Given::HistoryExact | Given::HistoryWithinTolerance if other_count.is_some() => {
            other_count.map(|why| (DIFFERS, why))
        }
        Given::HistoryExact | Given::HistoryWithinTolerance => None,
        Given::ExactBodyDiffers => Some((DIFFERS, differences())),
        Given::ExactBodyLost => Some((LOST, checked.lost_that_count().join(", "))),
        other => Some((
            UNCHECKED,
            format!("{} {}", other.reason(), differences())
                .trim()
                .to_string(),
        )),
    };
    let although = match not {
        Some(not) if asking.content != Content::History => return Err(not),
        Some((code, why)) => Some(format!(
            "{}{}",
            words(code),
            if why.is_empty() {
                String::new()
            } else {
                format!(" ({why})")
            }
        )),
        None => None,
    };
    let (hidden_sketches, shown_sketches) = document::sketch_visibility(&checked.document);
    let features = checked.document["features"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    let used = document::used_sketches(&features);
    let hidden_unused = hidden_sketches.iter().filter(|id| !used.contains(id)).count();
    if features.iter().any(names_bodies) {
        return Err((BODIES, String::new()));
    }
    let params = checked.document["params"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    let text_params = checked.document["text_params"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    let repeats = features
        .iter()
        .any(|f| matches!(f["type"].as_str(), Some("mirror" | "pattern")));
    let (bodies, ms) = match built {
        Some((b, ms)) => (Some(b), ms),
        None => (None, checked.spent.ms / 4.0),
    };
    let losses: Vec<&'static str> = checked.all_losses().map(|l| l.code).collect();
    let edge_gap = match &checked.compared {
        selfcheck::Compared::Solid { .. } => checked.edge_gap_mm,
        _ => 0.0,
    };
    let history = History {
        features,
        base: 0,
        hidden_sketches,
        shown_sketches,
        hidden_unused,
        params,
        text_params,
        prefix: prefix.to_string(),
        built: bodies,
        ms: selfcheck::open_ms(ms, bytes),
        bytes,
        repeats,
        losses,
        edge_gap,
    };
    let reason = match given {
        _ if although.is_some() => "kept on request",
        Given::HistoryWithinTolerance => "within tolerance",
        _ => "exact",
    };
    Ok((
        history,
        Kept::History {
            reason: reason.to_string(),
            although,
        },
    ))
}

/// Why a history that builds `got` bodies where the stored solid has `want` is not kept in an
/// assembly. Alone such a history counts as equal (the stored solid's bodies in pieces made one,
/// or one stored body's pieces each a body: `oracle::verdict`); in an assembly each placed body
/// is compared with the stored solid's body where it stands, which needs the same bodies.
pub fn other_bodies(got: usize, want: usize) -> Option<String> {
    (got != want).then(|| format!("its history builds {got} bodies, the stored solid has {want}: equal for the part alone, not body by body as an assembly needs"))
}

/// Whether a feature names the bodies it makes or works on (a part of several bodies, a
/// split): body names are the design's, not the part's.
fn names_bodies(feature: &Value) -> bool {
    let filled = |key: &str| {
        feature
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    };
    filled("body_names")
        || filled("participants")
        || filled("bodies")
        || feature
            .get("body")
            .and_then(Value::as_str)
            .is_some_and(|b| !b.is_empty())
}

/// The words of a code of [`crate::assembly_design::HISTORY_CODES`].
pub fn words(code: &str) -> &'static str {
    crate::assembly_design::HISTORY_CODES
        .iter()
        .find(|c| c.0 == code)
        .map_or("", |c| c.2)
}

/// Reads and checks the histories of the parts of `plan` that are placed (`files`: the bytes
/// of a part's file by its entry in `Plan::parts`, or why it is not read: a code of this
/// module and words), the smallest file first, so that the most parts have theirs when the
/// user ends it. Each part's `history` and `kept` say what became of it.
pub fn read(
    plan: &mut Plan,
    files: &mut dyn FnMut(usize) -> Result<Vec<u8>, (&'static str, String)>,
    asking: &mut Asking,
) {
    plan.content = asking.content;
    if asking.content == Content::Solids {
        return;
    }
    let placed = placed(plan);
    let ready = |p: &crate::assembly_design::PartDef| p.left_out.is_none() && p.body.is_ok();
    let mut order: Vec<usize> = (0..plan.parts.len())
        .filter(|&i| placed[i] && ready(&plan.parts[i]))
        .collect();
    order.sort_by_key(|&i| (plan.parts[i].bytes.unwrap_or(0), i));
    let mut prefixes: Vec<String> = Vec::new();
    let mut cancelled = false;
    for (done, &i) in order.iter().enumerate() {
        cancelled = cancelled || !(asking.progress)(done, order.len()) || asking.hosts.cancelled();
        if cancelled {
            plan.parts[i].back_to_solid(CANCELLED, String::new());
            continue;
        }
        let prefix = document::parameter_prefix(&plan.parts[i].name, &mut prefixes);
        let mut used_ms = 0.0;
        let outcome = match files(i) {
            Ok(data) => one(plan, i, data, &prefix, asking, &mut used_ms),
            Err(why) => Err(why),
        };
        plan.checks_ms += used_ms;
        match outcome {
            Ok((h, kept)) => {
                plan.parts[i].history = Some(h);
                plan.parts[i].kept = kept;
            }
            Err((code, why)) => {
                prefixes.pop();
                plan.parts[i].back_to_solid(code, why);
            }
        }
    }
}

/// The parts with a history whose bodies are not among `measured` (the reply of
/// `inspect.measure` on the design of `written` with only the histories' features built) as
/// each history built them alone, moved by each of the part's placements: with why. A
/// feature of one part can reach the bodies of another in one design (WORKING-NOTES), so this
/// is the proof that the histories hold beside each other. `Err`: bodies no part accounts
/// for, or none at all.
pub fn not_as_alone(
    plan: &Plan,
    written: &Written,
    measured: &Value,
) -> Result<Vec<(usize, String)>, String> {
    let Some(list) = measured.get("bodies").and_then(Value::as_array) else {
        return Err("SolidCraft's answer holds no bodies".into());
    };
    let got: Vec<Option<Built>> = list
        .iter()
        .map(|b| bodies(&serde_json::json!({ "bodies": [b] })).and_then(|mut b| b.pop()))
        .collect();
    let mut taken = vec![false; got.len()];
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()) + 1e-6;
    let mut out: Vec<(usize, String)> = Vec::new();
    // (a placement with a changed solid of its assembly in place of the part has no history body)
    for instance in written.instances.iter().filter(|i| i.placed_as.is_none()) {
        let Some(built) = plan.parts[instance.part]
            .history
            .as_ref()
            .and_then(|h| h.built.as_ref())
        else {
            continue;
        };
        for b in built {
            let at = instance.placement.apply(b.com);
            let found = got.iter().enumerate().position(|(k, g)| {
                !taken[k]
                    && g.as_ref().is_some_and(|g| {
                        near(g.volume, b.volume)
                            && near(g.area, b.area)
                            && (0..3).all(|x| (g.com[x] - at[x]).abs() <= 1e-4 + 1e-7 * at[x].abs())
                    })
            });
            match found {
                Some(k) => taken[k] = true,
                None if out.iter().any(|o| o.0 == instance.part) => {}
                None => out.push((
                    instance.part,
                    format!("its body of {:.3} mm³ is not at [{:.3}, {:.3}, {:.3}] in the assembled design, where {} places it", b.volume, at[0], at[1], at[2], instance.path.last().map_or("", String::as_str)),
                )),
            }
        }
    }
    if out.is_empty() && taken.iter().any(|t| !t) {
        return Err(format!(
            "the assembled design builds {} bodies that no part's history builds alone",
            taken.iter().filter(|t| !**t).count()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly_check::{self, Constraints, Outcome};
    use crate::assembly_design::{AsmDef, Body, PartDef, PlanOcc};
    use crate::occurrences::Placement;
    use serde_json::json;

    /// A part with a stored solid, and with `history` one feature that builds a body of
    /// `volume` mm³ at [1, 2, 3] in the part.
    fn part(name: &str, history: Option<f64>) -> PartDef {
        let mut p = PartDef {
            body: Ok(Body {
                step: format!("STEP of {name}"),
                solids: 1,
                faces: 6,
                pieces: 1,
                tolerance: Default::default(),
            }),
            ..PartDef::unread(name.into(), format!("{name}.ipt"))
        };
        if let Some(volume) = history {
            p.history = Some(History {
                features: vec![
                    json!({ "type": "sketch", "id": 1, "name": "Sketch1", "component": 3 }),
                    json!({ "type": "extrude", "id": 2, "name": "Extrusion1", "sketch": 1, "component": 3 }),
                ],
                base: 0,
                hidden_sketches: vec![1],
                shown_sketches: Vec::new(),
                hidden_unused: 0,
                params: vec![json!({ "name": format!("{name}__d0"), "expr": "5 mm" })],
                text_params: vec![json!({ "name": format!("{name}__note"), "text": name })],
                prefix: format!("{name}__"),
                built: Some(vec![Built {
                    volume,
                    area: 6.0 * volume,
                    com: [1.0, 2.0, 3.0],
                }]),
                ms: 100.0,
                bytes: 200,
                repeats: false,
                losses: Vec::new(),
                edge_gap: 0.0,
            });
            p.kept = Kept::History {
                reason: "exact".into(),
                although: None,
            };
        }
        p
    }

    fn at(name: &str, part: usize, z: f64) -> PlanOcc {
        let placement = Placement {
            translation: [0.0, 0.0, z],
            ..Placement::IDENTITY
        };
        PlanOcc {
            id: 0,
            name: name.into(),
            target: Target::Part(part),
            placement: Ok(placement),
            suppressed: false,
            grounded: Some(false),
            pattern: false,
            weld_beads: false,
        }
    }

    /// `a` (history) twice, `b` (solid only), `c` (history).
    fn plan() -> Plan {
        Plan {
            assemblies: vec![AsmDef {
                name: "top".into(),
                file: "top.iam".into(),
                occurrences: Ok(vec![
                    at("a:1", 0, 0.0),
                    at("a:2", 0, 50.0),
                    at("b:1", 1, 0.0),
                    at("c:1", 2, 10.0),
                ]),
            }],
            parts: vec![
                part("a", Some(10.0)),
                part("b", None),
                part("c", Some(20.0)),
            ],
            content: Content::Checked,
            ..Plan::default()
        }
    }

    fn body(volume: f64, z: f64) -> Value {
        json!({ "volume_mm3": volume, "area_mm2": 6.0 * volume, "center_of_mass": [1.0, 2.0, 3.0 + z] })
    }

    /// Opens every design; says of the histories' bodies what it is told to, one answer a design.
    struct StandIn {
        opened: Vec<Vec<String>>,
        bodies: Vec<Result<Vec<Value>, String>>,
        rolled_to: Vec<u64>,
    }

    impl assembly_check::Host for StandIn {
        fn open(&mut self, design: &Value) -> Result<Value, String> {
            let features = design["features"].as_array().unwrap();
            self.opened.push(
                features
                    .iter()
                    .map(|f| {
                        format!(
                            "{} {}",
                            f["type"].as_str().unwrap(),
                            f["name"].as_str().unwrap()
                        )
                    })
                    .collect(),
            );
            let timeline: Vec<Value> = features.iter().map(|f| json!({ "id": f["id"], "name": f["name"], "ms": 10.0, "error": null, "warning": null })).collect();
            Ok(json!({ "timeline": timeline, "body_count": 4 }))
        }
        fn history_bodies(&mut self, last: u64) -> Result<Value, String> {
            self.rolled_to.push(last);
            self.bodies.remove(0).map(|b| json!({ "bodies": b }))
        }
    }

    fn host(bodies: Vec<Result<Vec<Value>, String>>) -> StandIn {
        StandIn {
            opened: Vec::new(),
            bodies,
            rolled_to: Vec::new(),
        }
    }

    #[test]
    fn histories_that_build_beside_each_other_what_they_build_alone_are_handed_over() {
        let mut plan = plan();
        let alone = || Ok(vec![body(20.0, 10.0), body(10.0, 50.0), body(10.0, 0.0)]);
        let mut host = host(vec![alone(), alone()]);
        let c = assembly_check::check(
            &mut plan,
            Some(&mut host),
            "",
            Constraints::Off,
        );
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_proofs,
                c.history_rounds,
                c.histories_proved
            ),
            (Outcome::Opened, 1, 1, 0, true)
        );
        // first the histories alone, without the solid of the part that has none; then the
        // whole design: the features of the histories first, each part's in its component and
        // its own ids, then the import feature
        let histories = vec![
            "sketch Sketch1",
            "extrude Extrusion1",
            "sketch Sketch1",
            "extrude Extrusion1",
        ];
        assert_eq!(
            host.opened,
            [histories.clone(), [histories, vec!["import b"]].concat()]
        );
        assert_eq!(host.rolled_to, [4, 4]);
        let f = c.written.json["features"].as_array().unwrap();
        let component = |name: &str| {
            c.written.json["components"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["name"] == name)
                .unwrap()["id"]
                .clone()
        };
        assert_eq!(
            (
                &f[0]["id"],
                &f[1]["id"],
                &f[1]["sketch"],
                &f[1]["component"]
            ),
            (&json!(1), &json!(2), &json!(1), &component("a"))
        );
        assert_eq!(
            (
                &f[2]["id"],
                &f[3]["id"],
                &f[3]["sketch"],
                &f[3]["component"]
            ),
            (&json!(3), &json!(4), &json!(3), &component("c"))
        );
        assert_eq!(
            (&f[4]["id"], &f[4]["step"], &f[4]["component"]),
            (&json!(5), &json!("STEP of b"), &component("b"))
        );
        assert_eq!(
            c.written.json["params"],
            json!([{ "name": "a__d0", "expr": "5 mm" }, { "name": "c__d0", "expr": "5 mm" }])
        );
        // each part's hidden sketch, by the id it has in the design; a feature uses each,
        // so the report says nothing of them
        assert_eq!(
            c.written.json["visibility"],
            json!({ "hidden_sketches": [1, 3] })
        );
        let said: Vec<&str> = c
            .written
            .losses
            .iter()
            .filter(|l| l.code == "sketches-hidden")
            .map(|l| l.message.as_str())
            .collect();
        assert!(said.is_empty());
        assert_eq!(
            (
                c.written.history_features,
                c.written.history_parts.clone(),
                c.written.totals["parts_with_history"].clone()
            ),
            (4, vec![(0, 2), (2, 2)], json!(2))
        );
        // the solids of the parts with a history stay with the plan, and every part has its file
        assert_eq!(plan.parts[0].body.as_ref().unwrap().step, "STEP of a");
        assert_eq!(
            c.written.step_files,
            [
                Some("a.step".to_string()),
                Some("b.step".to_string()),
                Some("c.step".to_string())
            ]
        );
        let item = c
            .written
            .losses
            .iter()
            .find(|l| l.code == "assembly-part-histories")
            .unwrap();
        assert!(item.message.starts_with("2 of the 3 parts come in with their feature history, sketches and parameters, 1 as their stored solid"), "{}", item.message);
        assert!(
            item.message.contains("a__d0 for its d0"),
            "{}",
            item.message
        );
        // coloured by status (option `status_colors`): each part's component once, a history
        // kept on request although it differs red
        let id = |name: &str| component(name).as_u64().unwrap();
        use crate::status_colors::Status;
        assert_eq!(
            crate::assembly_import::looks(&c.written, &plan),
            [
                (id("a"), Status::Verified),
                (id("c"), Status::Verified),
                (id("b"), Status::ExactSolid)
            ]
        );
        plan.parts[2].kept = Kept::History {
            reason: "kept on request".into(),
            although: Some("it differs".into()),
        };
        assert_eq!(
            crate::assembly_import::looks(&c.written, &plan)[1],
            (id("c"), Status::Differs)
        );
    }

    #[test]
    fn a_history_that_builds_something_else_beside_the_others_goes_and_the_solid_comes() {
        let mut plan = plan();
        // c's body is another one beside a's history; the whole design then holds a's history alone
        let mut host = host(vec![
            Ok(vec![body(10.0, 0.0), body(10.0, 50.0), body(19.0, 10.0)]),
            Ok(vec![body(10.0, 0.0), body(10.0, 50.0)]),
        ]);
        let c = assembly_check::check(
            &mut plan,
            Some(&mut host),
            "",
            Constraints::Off,
        );
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_proofs,
                c.history_rounds,
                c.histories_proved
            ),
            (Outcome::Opened, 1, 1, 0, true)
        );
        assert_eq!(host.opened[0].len(), 4);
        assert_eq!(
            host.opened[1],
            [
                "sketch Sketch1",
                "extrude Extrusion1",
                "import b",
                "import c"
            ]
        );
        assert_eq!(c.written.json["features"][3]["step"], "STEP of c");
        // its colour follows: the solid's, not the history's
        let looks = crate::assembly_import::looks(&c.written, &plan);
        assert_eq!(
            looks.iter().map(|l| l.1).collect::<Vec<_>>(),
            [
                crate::status_colors::Status::Verified,
                crate::status_colors::Status::ExactSolid,
                crate::status_colors::Status::ExactSolid
            ]
        );
        assert!(
            matches!(&plan.parts[2].kept, Kept::Solid { code: COMBINED, why } if why.contains("its body of 20.000 mm³ is not at [1.000, 2.000, 13.000]") && why.contains("c:1")),
            "{:?}",
            plan.parts[2].kept
        );
        let item = c
            .written
            .losses
            .iter()
            .find(|l| l.code == COMBINED)
            .unwrap();
        assert!(item.message.starts_with("1 part comes in as the stored solid, without the feature history: the history gives the part's solid alone, but not inside the assembled design"), "{}", item.message);
        assert_eq!(item.severity, "dropped");
    }

    #[test]
    fn a_history_that_differs_in_the_whole_design_goes_too() {
        // beside each other c differs; in the whole design a does: every part is its solid,
        // and that design is opened
        let mut plan = plan();
        let mut host = host(vec![
            Ok(vec![body(10.0, 0.0), body(10.0, 50.0), body(19.0, 10.0)]),
            Ok(vec![body(10.0, 0.0), body(9.0, 50.0)]),
        ]);
        let c = assembly_check::check(
            &mut plan,
            Some(&mut host),
            "",
            Constraints::Off,
        );
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_proofs,
                c.history_rounds
            ),
            (Outcome::Opened, 2, 1, 1)
        );
        assert_eq!(host.opened[2], ["import a", "import b", "import c"]);
        assert_eq!(
            (c.written.history_features, c.written.json["params"].clone()),
            (0, json!([]))
        );
        assert!(plan.parts.iter().all(|p| p.history.is_none()));
        // one part with a history: there is nothing to open beside it, the whole design proves it
        let mut plan = self::plan();
        plan.parts[2] = part("c", None);
        let mut host = self::host(vec![Ok(vec![body(10.0, 0.0), body(10.0, 50.0)])]);
        let c = assembly_check::check(
            &mut plan,
            Some(&mut host),
            "",
            Constraints::Off,
        );
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_proofs,
                c.histories_proved,
                c.written.history_features
            ),
            (Outcome::Opened, 1, 0, true, 2)
        );
    }

    #[test]
    fn histories_that_were_not_seen_to_hold_are_not_handed_over() {
        // bodies no part accounts for: every history goes
        let mut p = plan();
        let mut h = host(vec![Ok(vec![
            body(10.0, 0.0),
            body(10.0, 50.0),
            body(20.0, 10.0),
            body(1.0, 0.0),
        ])]);
        let c = assembly_check::check(&mut p, Some(&mut h), "", Constraints::Off);
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_proofs,
                c.written.history_features
            ),
            (Outcome::Opened, 1, 1, 0)
        );
        assert!(
            matches!(&p.parts[0].kept, Kept::Solid { code: COMBINED, why } if why.contains("1 bodies that no part's history builds alone")),
            "{:?}",
            p.parts[0].kept
        );
        // the host cannot measure them
        let mut p = plan();
        let mut h = host(vec![Err("limit-exceeded".into())]);
        let c = assembly_check::check(&mut p, Some(&mut h), "", Constraints::Off);
        assert_eq!(
            (c.outcome.clone(), c.opened, c.written.history_features),
            (Outcome::Opened, 1, 0)
        );
        assert_eq!(h.opened[1], ["import a", "import b", "import c"]);
        // the design of the solids is opened after the one whose history differs
        let mut p = plan();
        p.parts[2] = part("c", None);
        let mut h = host(vec![Ok(vec![body(10.0, 0.0), body(9.0, 50.0)])]);
        let c = assembly_check::check(&mut p, Some(&mut h), "", Constraints::Off);
        assert_eq!(
            (
                c.outcome.clone(),
                c.opened,
                c.history_rounds,
                c.written.history_features
            ),
            (Outcome::Opened, 2, 1, 0)
        );
        // no host at all
        let mut p = plan();
        let c = assembly_check::check(
            &mut p,
            None,
            "the check is switched off",
            Constraints::Off,
        );
        assert_eq!(c.written.history_features, 0);
        assert!(
            matches!(&p.parts[0].kept, Kept::Solid { code: UNCHECKED, why } if why.contains("the check is switched off")),
            "{:?}",
            p.parts[0].kept
        );
    }

    #[test]
    fn a_history_kept_on_request_stays_and_is_named_when_it_differs_beside_the_others() {
        let mut plan = plan();
        plan.content = Content::History;
        let mut host = host(vec![Ok(vec![
            body(10.0, 0.0),
            body(10.0, 50.0),
            body(19.0, 10.0),
        ])]);
        let c = assembly_check::check(
            &mut plan,
            Some(&mut host),
            "",
            Constraints::Off,
        );
        assert_eq!(
            (c.outcome.clone(), c.opened, c.written.history_features),
            (Outcome::Opened, 1, 4)
        );
        let item = c
            .written
            .losses
            .iter()
            .find(|l| l.code == COMBINED)
            .unwrap();
        assert!(item.message.starts_with("1 part with the feature history kept on request does not build in the assembled design what the history builds alone"), "{}", item.message);
        assert!(
            item.message.contains("c (its body of 20.000 mm³"),
            "{}",
            item.message
        );
    }

    #[test]
    fn with_the_solids_on_request_no_part_is_asked_for_its_history() {
        struct Never;
        impl Hosts for Never {
            fn with(&mut self, _: &str, _: &mut dyn FnMut(&mut dyn selfcheck::Host)) {
                panic!("no part is asked");
            }
        }
        let mut every = |_: usize, _: usize| true;
        // with the solids on request nothing is asked or said
        let mut plan = self::plan();
        let mut asking = Asking {
            content: Content::Solids,
            hosts: &mut Never,
            progress: &mut every,
        };
        read(&mut plan, &mut |_| panic!("no file is read"), &mut asking);
        assert_eq!(plan.content, Content::Solids);
    }

    #[test]
    fn a_history_of_another_number_of_bodies_is_not_kept() {
        // the stored solid's two bodies built as one body of two pieces: equal alone, not here
        assert!(other_bodies(1, 2)
            .is_some_and(|w| w.starts_with("its history builds 1 bodies, the stored solid has 2")));
        assert!(other_bodies(3, 1).is_some());
        assert_eq!(other_bodies(2, 2), None);
    }

    #[test]
    fn bodies_are_looked_for_where_each_placement_puts_them() {
        let plan = plan();
        let mut p = plan.clone();
        let written = crate::assembly_design::write(&mut p);
        // every body where it belongs, in any order
        let all = json!({ "bodies": [body(20.0, 10.0), body(10.0, 50.0), body(10.0, 0.0)] });
        assert_eq!(not_as_alone(&p, &written, &all), Ok(Vec::new()));
        // one of a's two placements holds another body: a is named once
        let one = json!({ "bodies": [body(20.0, 10.0), body(10.0, 50.0), body(10.5, 0.0)] });
        let differ = not_as_alone(&p, &written, &one).unwrap();
        assert_eq!(differ.iter().map(|d| d.0).collect::<Vec<_>>(), [0]);
        // a body that cannot be measured is none of them
        let open = json!({ "bodies": [body(20.0, 10.0), body(10.0, 50.0), { "area_mm2": 60.0 }] });
        assert_eq!(not_as_alone(&p, &written, &open).unwrap().len(), 1);
        assert!(not_as_alone(&p, &written, &json!({})).is_err());
    }
}
