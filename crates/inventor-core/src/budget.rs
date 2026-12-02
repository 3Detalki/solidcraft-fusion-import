//! What an import may cost in the plugin, decided from sizes before the work and from
//! counted work during it (docs/inventor/MAPPING.md "When a part is too large for the plugin").
//!
//! SolidCraft stops the plugin when it has used the fuel, the memory or the time its manifest
//! asks for, and the user then gets no design at all. The plugin cannot read its fuel or a
//! clock, so it cannot stop in time by itself: it estimates what each piece of the work will
//! cost from the size of the file and of the solid stored in it, counts the work that does
//! not follow the size ([`spend`]) and leaves out what does not fit, the least needed first
//! ([`Level`]). `autodesk2sc --as-plugin` decides with the same
//! function, so that the check reports what the plugin would give.

/// Why what a lost feature did to the solid is not known when the proofs are left out
/// ([`Level::NoProofs`], `Source::without_proofs`).
pub const NO_PROOFS: &str =
    "the part is too large for the plugin to read the history kept with its stored solid";

thread_local! {
    /// Spline work done so far and the most allowed ([`spend`], [`allow`]).
    static WORK: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, u64::MAX)) };
    /// Whether the work ends where the count passes what is allowed ([`allow_at_most`]).
    static HARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Bytes held for the search grids of spline surfaces so far and the most memory allowed
    /// for the part ([`hold`], [`allow_at_most`]).
    static GRIDS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, u64::MAX)) };
    /// Bytes the solid segment of the part being read unpacked to ([`hold_solid`]).
    static SOLID: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Bytes of the STEP text written so far for the part being read ([`text`]).
    static TEXT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts `units` of work on spline surfaces (one unit: one control point weighed into a
/// point of a net, or one grid point looked at for the nearest). Testing the vertices and
/// edges of faces against their nets is what the reading of a stored solid costs on parts
/// with many such faces, whatever their size; the count is what the plugin has in place of
/// its fuel there.
pub fn spend(units: usize) {
    WORK.with(|w| {
        let (spent, allowed) = w.get();
        w.set((spent.saturating_add(units as u64), allowed));
    });
}

/// The spline work counted so far.
pub fn spent() -> u64 {
    WORK.with(|w| w.get().0)
}

fn restart(units: u64, memory: u64, hard: bool) {
    WORK.with(|w| w.set((0, units)));
    HARD.with(|h| h.set(hard));
    GRIDS.with(|g| g.set((0, memory)));
    SOLID.with(|s| s.set(0));
    TEXT.with(|t| t.set(0));
}

/// Sets the most spline work allowed from now on (`None`: any) and starts the count again.
pub fn allow(units: Option<u64>) {
    restart(units.unwrap_or(u64::MAX), u64::MAX, false);
}

/// As [`allow`], for a part of an assembly, where one part's work and memory must not cost
/// the other parts their design (the grids of a spring's faces alone took 117 MiB,
/// measured): the reading ends ([`stopped`]) where its fuel, counted in units of spline work
/// (the work itself, its solid and its STEP text: [`hold_solid`], [`text`]), passes `units`,
/// or the memory it is estimated to take (its solid, the search grids of its spline surfaces
/// and its STEP text) passes `memory` bytes. What is read is then worth nothing and must not
/// be used. A part alone is read to the end of the face it is at ([`over`]).
pub fn allow_at_most(units: u64, memory: u64) {
    restart(units, memory, true);
}

/// Counts a part's solid segment that unpacked to `unpacked` bytes: in an assembly its
/// memory and fuel count against what the part may use ([`allow_at_most`]).
pub fn hold_solid(unpacked: usize) {
    SOLID.with(|s| s.set(s.get() + unpacked));
}

/// Counts `bytes` a search grid of a spline surface is about to hold.
pub fn hold(bytes: usize) {
    GRIDS.with(|g| g.set((g.get().0.saturating_add(bytes as u64), g.get().1)));
}

/// Tells how many bytes of STEP text the part being read has so far (`step::write`).
pub fn text(bytes: usize) {
    TEXT.with(|t| t.set(bytes));
}

/// Bytes counted by [`hold`] for search grids since [`allow`] or [`allow_at_most`].
pub fn held() -> u64 {
    GRIDS.with(|g| g.get().0)
}

/// Bytes the solid segment unpacked to since [`allow`] or [`allow_at_most`] ([`hold_solid`]).
pub fn solid_held() -> usize {
    SOLID.with(|s| s.get())
}

/// Bytes of STEP text written since [`allow`] or [`allow_at_most`] ([`text`]).
pub fn text_held() -> usize {
    TEXT.with(|t| t.get())
}

/// The memory the part being read is estimated to take now, bytes ([`part_memory`] of what
/// is counted).
fn memory_now() -> f64 {
    part_memory(solid_held(), held(), text_held())
}

/// Whether the work was ended by [`allow_at_most`]: the spline surfaces answer nothing
/// from then on, no grid is made and no more STEP text is written.
pub fn stopped() -> bool {
    HARD.with(|h| h.get()) && (over() || stopped_for_memory())
}

/// Whether [`stopped`] is for the memory (else for the fuel).
pub fn stopped_for_memory() -> bool {
    HARD.with(|h| h.get()) && memory_now() > GRIDS.with(|g| g.get().1) as f64
}

/// Whether more spline work was done than is allowed (in an assembly: more fuel, in units
/// of spline work). A body is then not read further (reason [`TOO_MUCH_WORK`]).
pub fn over() -> bool {
    let (spent, allowed) = WORK.with(|w| w.get());
    let extra = if HARD.with(|h| h.get()) {
        part_fuel_extra(solid_held(), text_held()) / ASSEMBLY_FUEL_PER_UNIT
    } else {
        0.0
    };
    spent as f64 + extra > allowed as f64
}

/// The reason a body is not read when the work allowed is used up.
pub const TOO_MUCH_WORK: &str = "too much work for the plugin's limits";

/// The plugin's limits: `runtime.limits` of `autodesk-import/plugin.json` (a test of the
/// plugin crate keeps the two equal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub fuel: f64,
    /// Bytes of memory.
    pub memory: f64,
    pub deadline_ms: f64,
}

const MIB: f64 = 1048576.0;

impl Limits {
    pub const PLUGIN: Limits = Limits {
        fuel: 100e9,
        memory: 128.0 * MIB,
        deadline_ms: 600_000.0,
    };
}

/// What the work on a part grows with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// The file, bytes.
    pub file: usize,
    /// The node that holds the stored solid and its history, unpacked, bytes (0: none).
    pub solid: usize,
}

/// How much of the import is done. Each level leaves out what the one before it does, and
/// one thing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Everything.
    Full,
    /// A lost feature is not looked up in the history kept with the stored solid: what it
    /// did to the solid is then not known, which counts as a change (the exact body).
    NoProofs,
    /// And the helps of the check are left out (features SolidCraft refuses are not left
    /// out and named, a refused fillet is not asked another way): the history is measured
    /// as it is written.
    NoHelps,
    /// And the history is not checked against the stored solid at all: the user gets the
    /// exact body with the parameters and sketches.
    ExactBody,
    /// And the stored solid is not read: the user gets the parameters and sketches only.
    SketchesOnly,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Full,
        Level::NoProofs,
        Level::NoHelps,
        Level::ExactBody,
        Level::SketchesOnly,
    ];

    /// As written in the reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Full => "full",
            Level::NoProofs => "no proofs",
            Level::NoHelps => "no helps",
            Level::ExactBody => "exact body unchecked",
            Level::SketchesOnly => "sketches only",
        }
    }

    /// What is left out at this level, the first thing first, in the words of a report.
    pub fn skipped(self) -> Vec<&'static str> {
        const STEPS: [&str; 4] = [
            "the proofs of what lost features did to the solid",
            "the helps of the check (features SolidCraft refuses left out, fillets asked another way)",
            "the check of the feature history against the stored solid",
            "the stored solid",
        ];
        let n = Level::ALL.iter().position(|l| *l == self).unwrap_or(0);
        STEPS[..n].to_vec()
    }
}

/// Fuel for each byte of the file and of the solid node together, for everything that
/// grows with the size: unpacking, splitting, converting, writing STEP and the design.
/// Measured by bisection in copies of the plugin (docs/WORKING-NOTES.md): 125 to 335 on
/// the largest parts without the work counted apart ([`spend`]).
const FUEL_PER_BYTE: f64 = 400.0;
/// Fuel for each byte of the solid node for the proofs (the bodies around the steps of
/// lost features are read out of the stored history): 70 on the part with the largest
/// history.
const PROOFS_FUEL_PER_BYTE: f64 = 100.0;
/// Fuel for each unit of work on spline surfaces and sketch curves ([`spend`]): 300 to 500
/// measured on eleven parts on which that work is nearly all there is.
pub const FUEL_PER_UNIT: f64 = 520.0;
/// The share of the fuel limit the estimates may fill.
const FILL: f64 = 0.9;
/// The share of the fuel limit the size and the counted work together may fill: the rest
/// is for work that neither tells (7 billion on a part of 0.5 MB with one large sketch, 10
/// on one of 6 MB, both measured).
const WORK_FILL: f64 = 0.75;
/// The fuel the helps of the check may use (`selfcheck::Budget::PLUGIN`), as before the
/// limit was raised: what the helps do stays the same for every part.
pub const HELPS_FUEL: f64 = 500e6;
/// Memory the import takes whatever the part (the plugin's own code and tables), bytes.
const MEMORY_BASE: f64 = 8.0 * MIB;
/// Memory for each byte of the file (its packed streams, and its bytes while it is opened).
const MEMORY_PER_FILE_BYTE: f64 = 2.0;
/// Memory for each byte the solid segment unpacks to: the segment while it grows, its
/// records, and the bodies read from it. Measured by lowering and raising `memory_mib` in
/// copies of the plugin: 2.3 to 3.0 on four parts of 17 to 24 MB, 4.2 on the one of 37 MB.
const MEMORY_PER_SOLID_BYTE: f64 = 4.3;
/// Memory for each byte of the solid node that stays while the design is written and
/// checked, and for each byte of the stored solid's STEP text then (the text, the design
/// that holds it, and the same once more while it is handed over). One part measured:
/// 122 MiB with a file of 14.8 MB, a node of 17.4 MB and a text of 17.4 MB.
const MEMORY_PER_SOLID_BYTE_KEPT: f64 = 1.5;
const MEMORY_PER_STEP_BYTE: f64 = 3.2;
/// Time in SolidCraft (ms) to open and measure each byte of a solid given as STEP
/// (`selfcheck::Budget::time_of_solid`); the STEP text is taken to be as large as the
/// solid node, and the history to take as long as the stored solid.
const MS_PER_SOLID_BYTE: f64 = 0.003;

/// The most bytes the solid segment of a file of `file` bytes may unpack to, for the memory
/// the plugin has. A larger one is not unpacked at all ([`Level::SketchesOnly`]).
pub fn solid_limit(file: usize, limits: &Limits) -> usize {
    let left = limits.memory - MEMORY_BASE - MEMORY_PER_FILE_BYTE * file as f64;
    (left / MEMORY_PER_SOLID_BYTE).max(0.0) as usize
}

/// What is done of an import, and the estimates behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub level: Level,
    /// Estimated fuel of everything that grows with the size ([`Level::Full`]).
    pub fuel: f64,
    /// Estimated time (ms) SolidCraft takes for the check.
    pub ms: f64,
    /// The most counted work ([`spend`]) the fuel left by the sizes pays for
    /// ([`allow`] is told this before anything is read).
    pub work: u64,
    /// Why something is left out, when something is.
    pub why: Option<String>,
}

impl Plan {
    /// Whether anything is left out.
    pub fn over_budget(&self) -> bool {
        self.level != Level::Full
    }

    /// For a report: what is left out and why, in one sentence. `None` when nothing is.
    pub fn words(&self) -> Option<String> {
        let why = self.why.as_ref()?;
        Some(format!(
            "The part is too large for everything an import does: {why}. Left out: {}",
            self.level.skipped().join("; ")
        ))
    }

    /// For `NAME.plugin.json` and the plugin's report (`over_budget`); null when nothing
    /// is left out.
    pub fn facts(&self) -> serde_json::Value {
        if !self.over_budget() {
            return serde_json::Value::Null;
        }
        serde_json::json!({ "level": self.level.as_str(), "skipped": self.level.skipped(), "why": self.why,
            "estimated_fuel": self.fuel.round(), "estimated_ms": self.ms.round(), "work_allowed": self.work })
    }
}

/// Why what a lost feature did to the solid is not looked up when the user asked for the
/// exact solid only (`Source::without_proofs`): the history is not checked, so it decides
/// nothing.
pub const NO_PROOFS_CHOSEN: &str = "the history was not checked against the stored solid, on request (import option for the exact solid only)";

/// The plan for an import whose user asked for the exact solid only, without the check
/// (the plugin's option `content` set to `exact`, decided 2026-11-21): nothing is staged or measured,
/// so the level is at least [`Level::ExactBody`]. `why` stays the plan's own: it is the
/// reason the part is too large, which the choice is not.
pub fn exact_only(plan: &Plan) -> Plan {
    Plan {
        level: plan.level.max(Level::ExactBody),
        ..plan.clone()
    }
}

/// The estimated fuel of what grows with the size in an import done to `level`.
pub fn fuel_at(level: Level, sizes: &Sizes) -> f64 {
    let bytes = (sizes.file + sizes.solid) as f64;
    match level {
        Level::Full => {
            FUEL_PER_BYTE * bytes + PROOFS_FUEL_PER_BYTE * sizes.solid as f64 + HELPS_FUEL
        }
        Level::NoProofs => FUEL_PER_BYTE * bytes + HELPS_FUEL,
        Level::NoHelps | Level::ExactBody => FUEL_PER_BYTE * bytes,
        Level::SketchesOnly => FUEL_PER_BYTE * sizes.file as f64,
    }
}

/// Decides before the work how much of the import is done. `solid_left_out`: the solid
/// segment is larger than [`solid_limit`] and was not unpacked. Otherwise the first level
/// whose estimated fuel is within the limit; the check is left out as well when the time
/// SolidCraft would take to measure the stored solid and the history is estimated beyond
/// the deadline. What is left of the fuel is the work allowed ([`Plan::work`]); whether it
/// was enough is known after the work ([`after_solid`]).
pub fn plan(sizes: &Sizes, solid_left_out: bool, limits: &Limits) -> Plan {
    let fuel = fuel_at(Level::Full, sizes);
    let ms = 2.0 * MS_PER_SOLID_BYTE * sizes.solid as f64;
    let billions = |fuel: f64| format!("{:.0} billion", fuel / 1e9);
    let megabytes = |bytes: f64| format!("{:.0} MB", bytes / 1e6);
    let within = FILL * limits.fuel;
    if solid_left_out {
        let why = format!(
            "the solid stored in it unpacks to more than {}, which is what fits the {} of memory SolidCraft gives the plugin with a file of {}",
            megabytes(solid_limit(sizes.file, limits) as f64),
            megabytes(limits.memory),
            megabytes(sizes.file as f64)
        );
        return Plan {
            level: Level::SketchesOnly,
            fuel,
            ms,
            work: 0,
            why: Some(why),
        };
    }
    let by_fuel = Level::ALL
        .into_iter()
        .find(|&level| fuel_at(level, sizes) <= within)
        .unwrap_or(Level::SketchesOnly);
    let by_time = if ms > limits.deadline_ms {
        Level::ExactBody
    } else {
        Level::Full
    };
    let level = by_fuel.max(by_time);
    let why = match level {
        Level::Full => None,
        _ if by_fuel >= by_time => Some(format!(
            "with a file of {} and a stored solid of {} the whole import is estimated at {} units of work, and SolidCraft stops the plugin at {}",
            megabytes(sizes.file as f64),
            megabytes(sizes.solid as f64),
            billions(fuel),
            billions(limits.fuel)
        )),
        _ => Some(format!(
            "measuring a stored solid of {} and the history is estimated to take SolidCraft {:.0} s, and it stops the plugin after {:.0} s",
            megabytes(sizes.solid as f64),
            ms / 1000.0,
            limits.deadline_ms / 1000.0
        )),
    };
    let work = ((WORK_FILL * limits.fuel - fuel_at(level, sizes)) / FUEL_PER_UNIT).max(0.0) as u64;
    Plan {
        level,
        fuel,
        ms,
        work,
        why,
    }
}

/// `plan` looked at again once the stored solid is read and written as STEP. `step`: the
/// bytes of the text. `unread`: the solid was not read because the work allowed was used
/// up before it was through (its reasons hold [`TOO_MUCH_WORK`]). `over`: [`over`].
///
/// - The work was used up while the solid was read, or the design with the exact body
///   would not fit the memory: there is no exact body to give and nothing to check
///   against, only the sketches and parameters are left.
/// - The work was used up later, on the history kept with the solid (the bodies features
///   brought in or left behind, the proofs for lost features, which come last): what was
///   still asked then is not known, and the import goes on at least as
///   [`Level::NoProofs`].
pub fn after_solid(
    plan: Plan,
    sizes: &Sizes,
    step: usize,
    unread: bool,
    over: bool,
    limits: &Limits,
) -> Plan {
    if plan.level == Level::SketchesOnly {
        return plan;
    }
    let used_up = format!(
        "used up the work SolidCraft's limit of {:.0} billion leaves the plugin for it ({} million units; a part with many spline faces or large sketches needs more than its size tells)",
        limits.fuel / 1e9,
        plan.work / 1_000_000
    );
    if unread {
        let why = format!("reading the solid stored in it {used_up}");
        return Plan {
            level: Level::SketchesOnly,
            why: Some(why),
            ..plan
        };
    }
    let memory = MEMORY_BASE
        + MEMORY_PER_FILE_BYTE * sizes.file as f64
        + MEMORY_PER_SOLID_BYTE_KEPT * sizes.solid as f64
        + MEMORY_PER_STEP_BYTE * step as f64;
    if memory > limits.memory {
        let why = format!(
            "the solid stored in it is {:.0} MB as STEP text, and the design that holds it is estimated to need {:.0} MB of memory where SolidCraft gives the plugin {:.0} MB",
            step as f64 / 1e6,
            memory / 1e6,
            limits.memory / 1e6
        );
        return Plan {
            level: Level::SketchesOnly,
            why: Some(why),
            ..plan
        };
    }
    if over && plan.level < Level::NoProofs {
        let why = format!("reading the history kept with its stored solid {used_up}");
        return Plan {
            level: Level::NoProofs,
            why: Some(why),
            ..plan
        };
    }
    plan
}

// --- assemblies (docs/inventor/MAPPING.md "Assemblies: the plugin") ---
//
// Measured on 86 assemblies through the real plugin (2026-11-23, docs/WORKING-NOTES.md
// "Assemblies in the plugin: what the limits allow"): fuel by bisection, memory by the
// plugin's own allocator counts and `memory_size(0)` in a probe build.

/// Fuel of an assembly import whatever its parts (the plugin's start, the mapping file).
const ASSEMBLY_FUEL_BASE: f64 = 0.1e9;
/// Fuel for each byte of the assembly files read (the opened one and its sub-assemblies).
const ASSEMBLY_FUEL_PER_ASSEMBLY_BYTE: f64 = 60.0;
/// Fuel for each part file read, whatever its size (opened, its properties read).
const ASSEMBLY_FUEL_PER_PART: f64 = 9e6;
/// Fuel for each byte of a part file (only three of its segments are unpacked).
const ASSEMBLY_FUEL_PER_FILE_BYTE: f64 = 15.0;
/// Fuel for each byte a part's solid segment unpacks to (unpacked, its records read).
const ASSEMBLY_FUEL_PER_SOLID_BYTE: f64 = 90.0;
/// Fuel for each byte of a part's STEP text while it is written.
const ASSEMBLY_FUEL_PER_STEP_BYTE: f64 = 250.0;
/// Fuel for each byte of the design at the end (put into the design, staged for the check
/// and handed over), and the design's bytes for each occurrence besides the STEP texts.
const ASSEMBLY_FUEL_PER_DESIGN_BYTE: f64 = 100.0;
const ASSEMBLY_DESIGN_BYTES_PER_OCCURRENCE: f64 = 1000.0;
/// Fuel for each unit of spline work counted ([`spend`]) in an assembly's part.
pub const ASSEMBLY_FUEL_PER_UNIT: f64 = 500.0;
/// What a part of the files still to read is taken to need, for the share of a part
/// with more work than its size tells: the median of the parts of more than 1 MB measured.
const ASSEMBLY_FUEL_TYPICAL_PER_FILE_BYTE: f64 = 1000.0;
/// The least share of the fuel left that a part may use when the parts after it would
/// need the rest.
const ASSEMBLY_WORK_SHARE: f64 = 0.25;

/// Memory a part takes while it is read (bytes), the larger of two phases: its file opened
/// (3.0 for each byte of the file: its bytes and the packed solid segment copied out of them,
/// measured 2.7 on a file of 14.7 MB that is nearly all solid segment; 1.14 where the segment
/// is small) and its solid read and written (4.0 for each byte the
/// solid unpacks to, 0.7 for each byte of the search grids of its spline surfaces, 1.7 for
/// each byte of its STEP text), and 1 MiB besides. Over the 25 000 parts measured it was
/// never below what they took (the median part took 0.65 of it).
const ASSEMBLY_MEMORY_PART: f64 = MIB;
const ASSEMBLY_MEMORY_PER_FILE_BYTE: f64 = 3.0;
const ASSEMBLY_MEMORY_PER_SOLID_BYTE: f64 = 4.0;
const ASSEMBLY_MEMORY_PER_GRID_BYTE: f64 = 0.7;
const ASSEMBLY_MEMORY_PER_STEP_BYTE: f64 = 1.7;
/// Memory for each byte of a solid segment's limit while it is unpacked beside its packed
/// data (taken as 1.2 a byte of the file).
const ASSEMBLY_MEMORY_UNPACKING: f64 = 3.0;
const ASSEMBLY_MEMORY_PACKED_PER_FILE_BYTE: f64 = 1.2;
/// The plugin's memory in use besides the STEP texts held: 2 MiB and 2.5 KiB a part
/// (measured: at most 4.7 MiB with 1347 parts).
const ASSEMBLY_LIVE_BASE: f64 = 2.0 * MIB;
const ASSEMBLY_LIVE_PER_PART: f64 = 2560.0;
/// How far the plugin's memory grows while a part is read, which is more than the part
/// takes because freed memory cannot always be used again: at most 0.6 of the part beyond
/// the memory it had, or 1.4 of the part and 5 MiB beyond what is in use, whichever is more
/// (exceeded by at most 3.3 MiB on the parts measured), and the slack below for that.
const ASSEMBLY_GROWTH_OVER_MEMORY: f64 = 0.6;
const ASSEMBLY_GROWTH_OVER_LIVE: f64 = 1.4;
const ASSEMBLY_GROWTH_EXTRA: f64 = 5.0 * MIB;
const ASSEMBLY_MEMORY_SLACK: f64 = 4.0 * MIB;
/// What the end takes beyond the texts held (the design handed over in pieces of 1 MiB,
/// the report): measured at most 2 MiB more than the texts.
const ASSEMBLY_MEMORY_END: f64 = 4.0 * MIB;

// A part's feature history inside an assembly (docs/inventor/MAPPING.md "Assemblies: parts with their
// history"): its file is read once more, converted and checked alone, as a part opened alone
// is, beside everything the assembly holds by then.

/// Memory while a part's history is converted and checked: for each byte of its file, of what
/// its solid segment unpacks to, and of its STEP text (the design that holds it while SolidCraft
/// measures the stored solid, and its staged bytes). The first two are a part's opened alone
/// ([`MEMORY_PER_FILE_BYTE`], [`MEMORY_PER_SOLID_BYTE`]).
const HISTORY_MEMORY_PER_STEP_BYTE: f64 = 2.2;
/// Memory a history kept takes until the design is handed over, for each byte of its features
/// as compact JSON: they are held as values, which take several times their text (numbers of
/// a few characters each). Taken, not measured part by part; the plugin's memory is read
/// before each part.
pub const HISTORY_MEMORY_PER_FEATURE_BYTE: f64 = 8.0;
/// The share of the fuel left that one part's history may use for counted work ([`spend`]).
const HISTORY_WORK_SHARE: f64 = 0.1;
/// Time in SolidCraft a part's check is taken to need before it is asked (ms): the stored
/// solid and the history each as long as the solid's text tells
/// (`selfcheck::Budget::time_of_solid`, twice), and for each KB of the file and whatever the
/// part besides. From corpus parts through `autodesk2sc --as-plugin` (2026-11-24), SolidCraft's own
/// times beyond the solid's twice: 500 parts on a machine under load 6.7 ms a KB of the file
/// at the median, 47 for nine in ten, and all together 3400 s against 3814 s by this rule; 120
/// of them on the idle machine 3.2 and 18, together 348 s against 960 s. One part in a hundred
/// takes several times the rule (a single design that SolidCraft builds for a minute):
/// [`HISTORY_SURPRISE_MS`] is kept back for one such.
const HISTORY_MS_PER_FILE_KB: f64 = 20.0;
const HISTORY_MS_PER_PART: f64 = 300.0;
/// How often a history that is kept is built again after its check (in the design of the
/// histories alone and in the whole design), how often the design of the solids may have to
/// be opened after the checks (the whole design and, should its histories not hold, the one
/// of the solids alone; a further design with histories is opened only when the time then
/// pays for it and the one of the solids after it), and the time kept for a check that takes
/// far longer than its size tells, ms.
pub const HISTORY_OPENINGS: f64 = 2.0;
pub const HISTORY_SOLID_OPENINGS: f64 = 2.0;
pub const HISTORY_SURPRISE_MS: f64 = 60_000.0;

/// The constraints and joints of sub-assembly files are made only in a design whose opening
/// is estimated to take at most this, ms (`selfcheck::Budget::time_of_solid`: 3 s for each MB
/// of the solids' STEP text, so 16.7 MB). Making them makes an opening 1.5 to 2.6 times as
/// long, and the design is opened once more to prove them: on 80 assemblies with such
/// constraints (2026-11-25), three designs of 18 to 42 MB that took 205 to 285 s before ran
/// past 300 s with them, while one of 15 MB took 34 s more for 377 of them. After an opening that
/// ended in a refused constraint, the time SolidCraft gives for its features counts when it is
/// longer (`assembly_check`: a part can take far longer than its size tells).
pub const NESTED_CONSTRAINTS_OPEN_MS: f64 = 50_000.0;

/// The constraints and joints of an assembly are written only when SolidCraft's opening of
/// the design that made them took at most this, ms (the features' times of its timeline;
/// `assembly_check::slow_words`): they are proved by opening the design once more, which
/// cannot finish within the 300 s a corpus check gives an assembly after an opening of 80 % of
/// it (the share at which the check marks an input as not finishing). Chosen on run 52's
/// answers (2026-11-26): the slowest opening that made constraints took 219 s (237 written),
/// those of the 240 assemblies of 10 to 100 MB with constraints that finish up to 147 s; a
/// third of the limit (100 s) would have cost 11 of those 561 constraints, and the five that
/// run out of time took 93 to 189 s, so no share leaves out theirs alone.
pub const CONSTRAINTS_OPEN_MS: f64 = 240_000.0;

/// The largest design file SolidCraft opens by default (0.49.1: "the limit for design files is
/// 256 MB", Preferences > General > Largest file to open, or `--max-file-size`), bytes: a
/// design written beyond it is named ([`crate::assembly_design::over_open_limit`]).
pub const DESIGN_OPEN_LIMIT_BYTES: usize = 256 << 20;

/// The time a part's check is taken to need before it is asked, ms ([`HISTORY_MS_PER_FILE_KB`]).
pub fn history_ms(file: u64, step: usize) -> f64 {
    2.0 * MS_PER_SOLID_BYTE * step as f64
        + HISTORY_MS_PER_FILE_KB * file as f64 / 1000.0
        + HISTORY_MS_PER_PART
}

/// What a part's history may use ([`Assembly::admit_history`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoryAllowance {
    /// Counted work ([`allow_at_most`]).
    pub units: u64,
    /// Memory for what the counted work holds ([`allow_at_most`]), bytes.
    pub memory: u64,
    /// The fuel the helps of its check may use (`selfcheck::Budget::fuel`).
    pub helps: f64,
}

/// The memory a part takes with a solid of `solid` bytes, `grids` bytes of search grids and
/// `step` bytes of STEP text, without its file and the 1 MiB ([`ASSEMBLY_MEMORY_PART`]).
fn part_memory(solid: usize, grids: u64, step: usize) -> f64 {
    ASSEMBLY_MEMORY_PER_SOLID_BYTE * solid as f64
        + ASSEMBLY_MEMORY_PER_GRID_BYTE * grids as f64
        + ASSEMBLY_MEMORY_PER_STEP_BYTE * step as f64
}

/// The fuel of a part's solid and STEP text (counted against its allowance with its work).
fn part_fuel_extra(solid: usize, step: usize) -> f64 {
    ASSEMBLY_FUEL_PER_SOLID_BYTE * solid as f64
        + (ASSEMBLY_FUEL_PER_STEP_BYTE + ASSEMBLY_FUEL_PER_DESIGN_BYTE) * step as f64
}

/// What a part of an assembly may use ([`Assembly::admit`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Allowance {
    /// Its fuel in units of spline work, its work and its solid and text together
    /// ([`allow_at_most`]).
    pub units: u64,
    /// The memory its solid, grids and STEP text may take ([`allow_at_most`]), bytes.
    pub memory: u64,
    /// The most bytes its solid segment may unpack to, and whether the fuel sets it (else
    /// the memory).
    pub solid_limit: usize,
    pub solid_by_fuel: bool,
}

/// What the parts of an assembly have cost so far: kept while they are read one after the
/// other, the smallest file first, so that what the limits do not pay for is the largest.
/// The plugin cannot read its fuel, so the fuel is estimated from what each part read held
/// (its file, solid, STEP text and work); its memory is read where the plugin can
/// ([`Assembly::admit`]'s `memory_now`), else estimated the same way.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembly {
    limits: Limits,
    /// Estimated fuel of the work done so far.
    pub fuel: f64,
    /// Bytes of STEP text held.
    pub held: usize,
    /// Counted work ([`spend`]) of the parts read so far, those given up included.
    pub work: u64,
    parts: usize,
    occurrences: usize,
    /// The plugin's memory at its highest so far as estimated from the parts read (where
    /// it cannot be read).
    pub estimated_memory: f64,
    /// The plugin's memory at its highest as read by it, when it can.
    pub memory: Option<f64>,
    /// Fuel the parts still to read after the one admitted are taken to need.
    ahead: f64,
    /// The memory the part admitted may take ([`Assembly::admit`]).
    room: f64,
    /// The parts whose feature history is held, and the bytes of their features.
    pub histories: usize,
    pub history_bytes: usize,
}

impl Assembly {
    /// An assembly whose files (the opened one and its sub-assemblies) were `assembly_bytes`
    /// bytes, with `parts` part files to read and `occurrences` occurrences.
    pub fn new(limits: &Limits, assembly_bytes: u64, parts: usize, occurrences: usize) -> Assembly {
        let fuel = ASSEMBLY_FUEL_BASE + ASSEMBLY_FUEL_PER_ASSEMBLY_BYTE * assembly_bytes as f64;
        let live = ASSEMBLY_LIVE_BASE + ASSEMBLY_LIVE_PER_PART * parts as f64;
        Assembly {
            limits: *limits,
            fuel,
            held: 0,
            work: 0,
            parts,
            occurrences,
            estimated_memory: live,
            memory: None,
            ahead: 0.0,
            room: f64::MAX,
            histories: 0,
            history_bytes: 0,
        }
    }

    /// The memory in use besides a part being read.
    fn live(&self) -> f64 {
        ASSEMBLY_LIVE_BASE + ASSEMBLY_LIVE_PER_PART * self.parts as f64 + self.held as f64
    }

    /// The fuel of the end with `held` bytes of STEP text.
    fn end_fuel(&self, held: usize) -> f64 {
        ASSEMBLY_FUEL_PER_DESIGN_BYTE
            * (held as f64 + ASSEMBLY_DESIGN_BYTES_PER_OCCURRENCE * self.occurrences as f64)
    }

    /// The fuel left for the parts and the end within the share of the limit the estimates
    /// may fill.
    fn fuel_left(&self) -> f64 {
        FILL * self.limits.fuel - self.fuel - self.end_fuel(self.held)
    }

    /// The most a part may take of memory (bytes, [`part_memory`] with its file phase and
    /// the 1 MiB) with the plugin's memory at `memory`: its growth must leave the slack.
    fn part_room(&self, memory: f64) -> f64 {
        let top = self.limits.memory - ASSEMBLY_MEMORY_SLACK;
        let over_memory = (top - memory) / ASSEMBLY_GROWTH_OVER_MEMORY;
        let over_live = (top - self.live() - ASSEMBLY_GROWTH_EXTRA) / ASSEMBLY_GROWTH_OVER_LIVE;
        over_memory.min(over_live).max(0.0)
    }

    /// Before a part file of `file` bytes is read, with `ahead` parts of `ahead_bytes` bytes
    /// still to read after it: what it may use ([`allow_at_most`] and the solid's limit), or
    /// why the limits do not pay for it. `memory_now`: the plugin's memory now (bytes) where
    /// it can read it; else the estimate is used.
    pub fn admit(
        &mut self,
        file: u64,
        ahead: usize,
        ahead_bytes: u64,
        memory_now: Option<f64>,
    ) -> Result<Allowance, String> {
        if let Some(m) = memory_now {
            self.memory = Some(self.memory.unwrap_or(0.0).max(m));
        }
        let left = self.fuel_left();
        let opening = ASSEMBLY_FUEL_PER_PART + ASSEMBLY_FUEL_PER_FILE_BYTE * file as f64;
        if opening > left {
            return Err(format!(
                "the parts read before it (the smaller files) are estimated at {:.0} of the {:.0} billion units of work SolidCraft gives the plugin, and this file of {:.1} MB would pass them",
                (self.limits.fuel * FILL - left) / 1e9,
                self.limits.fuel / 1e9,
                file as f64 / 1e6
            ));
        }
        let room =
            self.part_room(memory_now.unwrap_or(self.estimated_memory)) - ASSEMBLY_MEMORY_PART;
        let file_phase = ASSEMBLY_MEMORY_PER_FILE_BYTE * file as f64;
        if file_phase > room {
            return Err(format!(
                "its file of {:.1} MB is too large for the memory the plugin has left ({:.0} MB of the {:.0} MB SolidCraft gives it are in use or kept for the parts read before it, the smaller files)",
                file as f64 / 1e6,
                (self.limits.memory - room.max(0.0)) / 1e6,
                self.limits.memory / 1e6
            ));
        }
        self.ahead = ASSEMBLY_FUEL_PER_PART * ahead as f64
            + ASSEMBLY_FUEL_TYPICAL_PER_FILE_BYTE * ahead_bytes as f64;
        let share = (left - self.ahead).max(ASSEMBLY_WORK_SHARE * left);
        let units = ((share - opening) / ASSEMBLY_FUEL_PER_UNIT).max(0.0);
        let solid_by_fuel = (share - opening) / ASSEMBLY_FUEL_PER_SOLID_BYTE;
        // a segment that unpacks to more than allowed is unpacked up to it while its packed
        // data is held: 2.5 times the limit and the file at most (measured 38 MiB for a file
        // of 14.7 MB stopped at 7.6 MB), 3 times taken
        let packed = ASSEMBLY_MEMORY_PACKED_PER_FILE_BYTE * file as f64;
        let solid_by_memory = (room / ASSEMBLY_MEMORY_PER_SOLID_BYTE)
            .min((room - packed) / ASSEMBLY_MEMORY_UNPACKING);
        self.room = room + ASSEMBLY_MEMORY_PART;
        Ok(Allowance {
            units: units as u64,
            memory: room as u64,
            solid_limit: solid_by_fuel.min(solid_by_memory).max(0.0) as usize,
            solid_by_fuel: solid_by_fuel < solid_by_memory,
        })
    }

    /// After a part is read: its file of `file` bytes, its solid of `solid` bytes, `grids`
    /// bytes of search grids, `text` bytes of STEP text written and `work` counted; `step`
    /// bytes of STEP text are held for it (0: none, it is left out or has no solid).
    pub fn read(
        &mut self,
        file: u64,
        solid: usize,
        grids: u64,
        text: usize,
        work: u64,
        step: usize,
    ) {
        let live = self.live();
        self.fuel += ASSEMBLY_FUEL_PER_PART
            + ASSEMBLY_FUEL_PER_FILE_BYTE * file as f64
            + ASSEMBLY_FUEL_PER_SOLID_BYTE * solid as f64
            + ASSEMBLY_FUEL_PER_STEP_BYTE * text as f64
            + ASSEMBLY_FUEL_PER_UNIT * work as f64;
        // a part ended where it passed its room counted the grid it did not make
        let took = (ASSEMBLY_MEMORY_PART
            + (ASSEMBLY_MEMORY_PER_FILE_BYTE * file as f64).max(part_memory(solid, grids, text)))
        .min(self.room);
        // where the plugin cannot read its memory: the growth over what is in use, freed
        // memory used again
        self.estimated_memory = self
            .estimated_memory
            .max(live + ASSEMBLY_GROWTH_OVER_LIVE * took + ASSEMBLY_GROWTH_EXTRA);
        self.held += step;
        self.work += work;
    }

    /// Whether `step` more bytes of STEP text can be held until the design is handed over:
    /// the end (the design written in pieces, the report) must fit beside all the texts.
    pub fn holds(&self, step: usize) -> bool {
        let top = self.limits.memory - ASSEMBLY_MEMORY_SLACK;
        self.live() + step as f64 + ASSEMBLY_MEMORY_END <= top
            && self.fuel_left() - ASSEMBLY_FUEL_PER_DESIGN_BYTE * step as f64 >= 0.0
    }

    /// The fuel of a part's history without its counted work and its helps: the file opened
    /// whole and converted, the proofs, and the designs staged for its check.
    fn history_fuel(file: u64, solid: usize, step: usize) -> f64 {
        FUEL_PER_BYTE * (file as f64 + solid as f64)
            + PROOFS_FUEL_PER_BYTE * solid as f64
            + 2.0 * ASSEMBLY_FUEL_PER_DESIGN_BYTE * step as f64
    }

    /// Before the history of a part is read (its file of `file` bytes, its solid of `solid`
    /// bytes unpacked, `step` bytes of STEP text held for it): what it may use, or why the
    /// limits do not pay for it. Everything read before stays paid: the fuel left is what
    /// the parts' solids and the design's end leave.
    pub fn admit_history(
        &mut self,
        file: u64,
        solid: usize,
        step: usize,
        memory_now: Option<f64>,
    ) -> Result<HistoryAllowance, String> {
        if let Some(m) = memory_now {
            self.memory = Some(self.memory.unwrap_or(0.0).max(m));
        }
        let left = self.fuel_left();
        let need = Self::history_fuel(file, solid, step);
        if need > (1.0 - HISTORY_WORK_SHARE) * left {
            return Err(format!(
                "the work done so far is estimated at {:.0} of the {:.0} billion units SolidCraft gives the plugin, and reading this part again for its history would pass them",
                (self.limits.fuel * FILL - left) / 1e9,
                self.limits.fuel / 1e9
            ));
        }
        let room =
            self.part_room(memory_now.unwrap_or(self.estimated_memory)) - ASSEMBLY_MEMORY_PART;
        let takes = MEMORY_PER_FILE_BYTE * file as f64
            + MEMORY_PER_SOLID_BYTE * solid as f64
            + HISTORY_MEMORY_PER_STEP_BYTE * step as f64;
        if takes > room {
            return Err(format!(
                "reading this part again for its history is estimated to take {:.0} MB of memory, and the plugin has {:.0} MB left of the {:.0} MB SolidCraft gives it",
                takes / 1e6,
                room.max(0.0) / 1e6,
                self.limits.memory / 1e6
            ));
        }
        self.room = room + ASSEMBLY_MEMORY_PART;
        let helps = HELPS_FUEL.min(left - need);
        Ok(HistoryAllowance {
            units: (HISTORY_WORK_SHARE * left / FUEL_PER_UNIT) as u64,
            memory: room as u64,
            helps,
        })
    }

    /// After a part's history is read and checked: `work` counted, `helps` fuel of its
    /// check's helps, `staged` bytes of designs staged for it, and `kept` bytes of features
    /// held for it from now on (0: it comes in as its solid).
    pub fn history(
        &mut self,
        file: u64,
        solid: usize,
        step: usize,
        work: u64,
        helps: f64,
        staged: usize,
        kept: usize,
    ) {
        let live = self.live();
        self.fuel += Self::history_fuel(file, solid, step)
            + FUEL_PER_UNIT * work as f64
            + helps
            + ASSEMBLY_FUEL_PER_DESIGN_BYTE * staged as f64;
        let took = (ASSEMBLY_MEMORY_PART
            + MEMORY_PER_FILE_BYTE * file as f64
            + MEMORY_PER_SOLID_BYTE * solid as f64
            + HISTORY_MEMORY_PER_STEP_BYTE * step as f64)
            .min(self.room);
        self.estimated_memory = self
            .estimated_memory
            .max(live + ASSEMBLY_GROWTH_OVER_LIVE * took + ASSEMBLY_GROWTH_EXTRA);
        self.held += (HISTORY_MEMORY_PER_FEATURE_BYTE * kept as f64) as usize;
        self.histories += usize::from(kept > 0);
        self.history_bytes += kept;
    }

    /// Whether a history of `kept` bytes of features can be held until the design is handed
    /// over ([`Assembly::holds`]).
    pub fn holds_history(&self, kept: usize) -> bool {
        self.holds((HISTORY_MEMORY_PER_FEATURE_BYTE * kept as f64) as usize)
    }

    /// For a report: the estimates, and the plugin's memory at its highest where it was read.
    pub fn facts(&self) -> serde_json::Value {
        let fuel = self.fuel + self.end_fuel(self.held);
        let step =
            self.held - (HISTORY_MEMORY_PER_FEATURE_BYTE * self.history_bytes as f64) as usize;
        let mut facts = serde_json::json!({ "estimated_fuel": fuel.round(), "work": self.work, "step_bytes": step, "estimated_memory": self.estimated_memory.round(),
            "memory": self.memory.map(f64::round), "fuel_limit": self.limits.fuel, "memory_limit": self.limits.memory });
        if self.histories > 0 {
            facts["histories"] = serde_json::json!(self.histories);
            facts["history_bytes"] = serde_json::json!(self.history_bytes);
        }
        facts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB_U: u64 = 1 << 20;

    #[test]
    fn an_assembly_part_may_use_what_the_limits_leave() {
        let limits = Limits::PLUGIN;
        // 1 MB of assembly files, 10 parts, 20 occurrences: 0.1 + 0.06 billion so far, and
        // the end of the design (20 000 bytes at 100) kept back
        let mut a = Assembly::new(&limits, 1_000_000, 10, 20);
        assert_eq!(a.fuel, 0.16e9);
        // the last part (nothing ahead): all the fuel left, less its opening, in units of 500
        let last = a.admit(1_000_000, 0, 0, None).unwrap();
        let left = 0.9 * 100e9 - 0.16e9 - 100.0 * 20_000.0;
        assert_eq!(last.units, ((left - 9e6 - 15e6) / 500.0) as u64);
        // memory: 124 MiB less what is in use (2 MiB and 2.5 KiB a part) and 5 MiB, by 1.4,
        // less the 1 MiB of every part
        let room = (124.0 * MIB - 2.0 * MIB - 25_600.0 - 5.0 * MIB) / 1.4 - MIB;
        assert_eq!(last.memory, room as u64);
        assert_eq!(last.solid_limit, (room / 4.0) as usize);
        // with parts ahead it leaves them what they are taken to need, but keeps a quarter
        let some = a.admit(1_000_000, 9, 9_000_000, None).unwrap();
        assert_eq!(some.units, ((left - 81e6 - 9e9 - 24e6) / 500.0) as u64);
        let many = a.admit(1_000_000, 9, 1_000_000_000, None).unwrap();
        assert_eq!(many.units, ((0.25 * left - 24e6) / 500.0) as u64);
    }

    #[test]
    fn what_a_part_used_is_fed_back() {
        let limits = Limits::PLUGIN;
        let mut a = Assembly::new(&limits, 0, 2, 1);
        let before = a.admit(1_000_000, 1, 1_000_000, None).unwrap();
        // file 1 MB, solid 2 MB, grids 0.5 MB, text 3 MB, work 10 million units; its text is held
        a.read(
            1_000_000, 2_000_000, 500_000, 3_000_000, 10_000_000, 3_000_000,
        );
        assert_eq!(a.fuel, 0.1e9 + 9e6 + 15e6 + 180e6 + 750e6 + 5e9);
        assert_eq!((a.held, a.work), (3_000_000, 10_000_000));
        // the text held is in use: the next part has less memory, and the fuel spent and
        // the end of the text held are gone from its allowance
        let after = a.admit(1_000_000, 0, 0, None).unwrap();
        assert!((before.memory - after.memory).abs_diff((3_000_000.0 / 1.4) as u64) <= 1);
        assert!(after.units < before.units + 3_000_000);
        // the estimate of the memory: what was in use and 1.4 of what the part took, and 5 MiB
        let took = MIB + 4.0 * 2e6 + 0.7 * 5e5 + 1.7 * 3e6;
        assert_eq!(
            a.estimated_memory,
            2.0 * MIB + 5120.0 + 1.4 * took + 5.0 * MIB
        );
        assert_eq!(
            a.facts()["estimated_fuel"],
            (a.fuel + 100.0 * (3e6 + 1000.0)).round()
        );
    }

    #[test]
    fn the_memory_read_counts_where_the_plugin_can_read_it() {
        let limits = Limits::PLUGIN;
        let mut a = Assembly::new(&limits, 0, 2, 1);
        let guessed = a.admit(10_000_000, 0, 0, None).unwrap();
        // after a large part the plugin's memory is at 100 MiB: growth beyond it is 0.6 of the part
        let read = a.admit(10_000_000, 0, 0, Some(100.0 * MIB)).unwrap();
        assert_eq!(read.memory, ((24.0 * MIB) / 0.6 - MIB) as u64);
        assert!(read.memory < guessed.memory);
        assert_eq!(a.facts()["memory"], 100.0 * MIB);
        // a large file beside a solid segment that may not unpack whole: the segment is
        // unpacked up to its limit while the file's data is held, so the limit leaves room for it
        let large = a.admit(14_700_000, 0, 0, Some(90.0 * MIB)).unwrap();
        assert_eq!(
            large.solid_limit,
            ((large.memory as f64 - 1.2 * 14.7e6) / 3.0) as usize
        );
        // and a file opened takes 3 bytes a byte (its bytes and its packed segment copied out)
        assert!(a.admit(14_700_000, 0, 0, Some(105.0 * MIB)).is_err());
        assert!(large.solid_limit < (large.memory / 4) as usize);
        // a file whose opening alone does not fit is left out before it is read
        let why = a.admit(40_000_000, 0, 0, Some(110.0 * MIB)).unwrap_err();
        assert!(why.contains("40.0 MB is too large for the memory"), "{why}");
    }

    #[test]
    fn nothing_more_is_read_or_held_beyond_the_limits() {
        let limits = Limits::PLUGIN;
        let mut a = Assembly::new(&limits, 0, 3, 1);
        // fuel: 85 billion estimated so far leaves 5 less the end
        a.read(0, 0, 0, 0, 170_000_000, 0);
        assert!(a.admit(1_000, 0, 0, None).is_ok());
        a.read(0, 0, 0, 0, 10_000_000, 0);
        let why = a.admit(1_000, 0, 0, None).unwrap_err();
        assert!(
            why.contains("of the 100 billion units") && why.contains("0.0 MB"),
            "{why}"
        );
        // memory: the texts held and the end must fit 124 MiB
        let b = Assembly::new(&limits, 0, 3, 1);
        assert!(b.holds(100 * MIB_U as usize) && !b.holds(120 * MIB_U as usize));
    }

    #[test]
    fn work_allowed_at_most_ends_where_it_is_passed() {
        allow_at_most(10, 100);
        spend(10);
        hold(100);
        assert!(!over() && !stopped());
        spend(1);
        assert!(over() && stopped() && !stopped_for_memory());
        // or where the grids would hold more than allowed (0.7 of their bytes)
        allow_at_most(10, 100);
        hold(143);
        assert!(!over() && stopped() && stopped_for_memory());
        // in an assembly the solid and the STEP text count with the work: 4 and 1.7 bytes of
        // memory a byte, 90 and 350 fuel a byte in units of 500
        allow_at_most(1000, 1000);
        hold_solid(200);
        text(110);
        assert!(!stopped());
        text(120);
        assert!(stopped() && stopped_for_memory());
        // (90 * 100 + 350 * 100) / 500 = 88 units
        allow_at_most(88, 1 << 30);
        hold_solid(100);
        text(100);
        assert!(!over());
        spend(1);
        assert!(over() && stopped() && !stopped_for_memory());
        assert_eq!((solid_held(), text_held(), spent()), (100, 100, 1));
        // a part alone: counted, never ended
        allow(Some(10));
        spend(11);
        assert!(over() && !stopped());
        allow(None);
        assert!(!over() && !stopped());
    }

    const MB: usize = 1_000_000;

    fn level(file: usize, solid: usize, fuel: f64) -> Level {
        plan(
            &Sizes { file, solid },
            false,
            &Limits {
                fuel,
                ..Limits::PLUGIN
            },
        )
        .level
    }

    #[test]
    fn what_is_left_out_grows_with_the_part() {
        // nearly every part: everything is done
        let small = plan(
            &Sizes {
                file: MB,
                solid: 3 * MB,
            },
            false,
            &Limits::PLUGIN,
        );
        assert_eq!(
            (
                small.level,
                small.over_budget(),
                small.words(),
                small.facts().is_null()
            ),
            (Level::Full, false, None, true)
        );
        // (75 - 1.6 - 0.3 - 0.5) billion at 520 a unit
        assert_eq!(small.work, 139_615_384);
        // the largest parts of the corpus (file 5.5 to 15 MB, solid 17 to 37 MB) by their size
        assert_eq!(level(15 * MB, 17 * MB, 100e9), Level::Full);
        assert_eq!(level(7 * MB, 37 * MB, 100e9), Level::Full);
        // with less fuel, one thing after the other
        let levels: Vec<Level> = [25e9, 21e9, 20e9, 19e9]
            .iter()
            .map(|&fuel| level(7 * MB, 37 * MB, fuel))
            .collect();
        assert_eq!(
            levels,
            [
                Level::Full,
                Level::NoProofs,
                Level::NoHelps,
                Level::SketchesOnly
            ]
        );
        // the levels are in the order of what they leave out, each one thing more
        assert!(Level::ALL
            .windows(2)
            .all(|w| w[0] < w[1] && w[0].skipped().len() + 1 == w[1].skipped().len()));
        assert_eq!(Level::NoHelps.skipped().len(), 2);
    }

    #[test]
    fn the_estimate_never_falls_with_the_level_left_out() {
        let sizes = Sizes {
            file: 4 * MB,
            solid: 20 * MB,
        };
        let fuel: Vec<f64> = Level::ALL.iter().map(|&l| fuel_at(l, &sizes)).collect();
        assert!(fuel.windows(2).all(|w| w[0] >= w[1]), "{fuel:?}");
    }

    #[test]
    fn a_smaller_limit_leaves_out_more_and_says_why() {
        let old = Limits {
            fuel: 5e9,
            ..Limits::PLUGIN
        };
        let sizes = Sizes {
            file: 5 * MB,
            solid: 5 * MB + MB / 2,
        };
        let plan = plan(&sizes, false, &old);
        assert_eq!(plan.level, Level::NoHelps);
        let words = plan.words().unwrap();
        assert!(
            words.contains("estimated at 5 billion units of work")
                && words.contains("stops the plugin at 5 billion"),
            "{words}"
        );
        assert!(words.ends_with("Left out: the proofs of what lost features did to the solid; the helps of the check (features SolidCraft refuses left out, fillets asked another way)"), "{words}");
        assert_eq!(plan.facts()["level"], "no helps");
        assert_eq!(plan.facts()["skipped"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_solid_that_does_not_fit_the_memory_is_not_unpacked() {
        let limits = Limits::PLUGIN;
        // 128 MiB less 8 MiB, less twice the file, by 4.3
        assert_eq!(solid_limit(5 * MB, &limits), 26_937_004);
        assert!(solid_limit(100 * MB, &limits) == 0);
        let plan = plan(
            &Sizes {
                file: 5 * MB,
                solid: 0,
            },
            true,
            &limits,
        );
        assert_eq!((plan.level, plan.work), (Level::SketchesOnly, 0));
        assert!(
            plan.words().unwrap().contains("unpacks to more than 27 MB"),
            "{:?}",
            plan.words()
        );
        assert_eq!(plan.level.skipped().len(), 4);
        // the largest solid of the corpus (37 MB in a file of 6.8 MB) does not fit, the next (24 MB in 5.5 MB) does
        assert!(
            solid_limit(6_754_816, &limits) < 37_121_560
                && solid_limit(5_493_248, &limits) > 24_117_306
        );
    }

    #[test]
    fn a_step_text_too_large_for_the_design_leaves_the_sketches() {
        let limits = Limits::PLUGIN;
        let sizes = Sizes {
            file: 15 * MB,
            solid: 17 * MB,
        };
        let full = plan(&sizes, false, &limits);
        // the largest file of the corpus: 17.4 MB of STEP fits (measured: 122 of 128 MiB)
        assert_eq!(
            after_solid(full.clone(), &sizes, 17_400_000, false, false, &limits),
            full
        );
        let large = after_solid(full.clone(), &sizes, 30 * MB, false, false, &limits);
        assert_eq!(large.level, Level::SketchesOnly);
        assert!(
            large.words().unwrap().contains("30 MB as STEP text"),
            "{:?}",
            large.words()
        );
    }

    #[test]
    fn work_used_up_leaves_out_what_was_still_to_read() {
        let limits = Limits::PLUGIN;
        let sizes = Sizes {
            file: MB,
            solid: 3 * MB,
        };
        let full = plan(&sizes, false, &limits);
        // on the history: the proofs (they come last) and what else was still asked
        let later = after_solid(full.clone(), &sizes, 4 * MB, false, true, &limits);
        assert_eq!(later.level, Level::NoProofs);
        let words = later.words().unwrap();
        assert!(words.contains("reading the history kept with its stored solid used up the work SolidCraft's limit of 100 billion leaves the plugin for it (139 million units"), "{words}");
        // on the stored solid itself: nothing to give but the sketches
        let unread = after_solid(full.clone(), &sizes, 0, true, true, &limits);
        assert_eq!(unread.level, Level::SketchesOnly);
        assert!(unread
            .words()
            .unwrap()
            .contains("reading the solid stored in it used up the work"));
        // a level that leaves out more already stays
        let no_helps = Plan {
            level: Level::NoHelps,
            why: Some("x".into()),
            ..full
        };
        assert_eq!(
            after_solid(no_helps.clone(), &sizes, 4 * MB, false, true, &limits),
            no_helps
        );
    }

    #[test]
    fn the_exact_solid_only_leaves_out_the_check_and_says_no_more() {
        let limits = Limits::PLUGIN;
        let full = plan(
            &Sizes {
                file: MB,
                solid: 3 * MB,
            },
            false,
            &limits,
        );
        let chosen = exact_only(&full);
        assert_eq!((chosen.level, chosen.work), (Level::ExactBody, full.work));
        // a choice, not a part too large: no `too-large` words of its own
        assert_eq!(chosen.words(), None);
        // a level that leaves out more stays, with its reason
        let sketches = plan(
            &Sizes {
                file: 5 * MB,
                solid: 0,
            },
            true,
            &limits,
        );
        assert_eq!(exact_only(&sketches), sketches);
    }

    #[test]
    fn work_is_counted_and_stops_at_what_is_allowed() {
        allow(Some(10));
        spend(4);
        assert_eq!((spent(), over()), (4, false));
        spend(7);
        assert_eq!((spent(), over()), (11, true));
        allow(None);
        assert_eq!((spent(), over()), (0, false));
        spend(usize::MAX);
        spend(usize::MAX);
        assert!(!over());
        allow(None);
    }

    #[test]
    fn a_check_that_would_run_into_the_deadline_is_left_out() {
        // 120 MB of solid: 2 x 3 ms per KB = 720 s
        let limits = Limits {
            fuel: 1e15,
            memory: 1e12,
            ..Limits::PLUGIN
        };
        let plan = plan(
            &Sizes {
                file: MB,
                solid: 120 * MB,
            },
            false,
            &limits,
        );
        assert_eq!(plan.level, Level::ExactBody);
        assert!(
            plan.words()
                .unwrap()
                .contains("estimated to take SolidCraft 720 s"),
            "{:?}",
            plan.words()
        );
    }
}
