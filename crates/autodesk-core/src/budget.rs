//! The work and the memory counted while a solid is read and written, so that an import in
//! the plugin can stop before SolidCraft stops the plugin (the plans that set the limits are
//! each system's: `inventor_core::budget`).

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

/// Fuel for each byte a part's solid segment unpacks to (unpacked, its records read).
pub const ASSEMBLY_FUEL_PER_SOLID_BYTE: f64 = 90.0;

/// Fuel for each byte of a part's STEP text while it is written.
pub const ASSEMBLY_FUEL_PER_STEP_BYTE: f64 = 250.0;

/// Fuel for each byte of the design at the end (put into the design, staged for the check
/// and handed over), and the design's bytes for each occurrence besides the STEP texts.
pub const ASSEMBLY_FUEL_PER_DESIGN_BYTE: f64 = 100.0;

/// Fuel for each unit of spline work counted ([`spend`]) in an assembly's part.
pub const ASSEMBLY_FUEL_PER_UNIT: f64 = 500.0;

/// Measured with the plugin: `inventor_core::budget` says how.
pub const ASSEMBLY_MEMORY_PER_SOLID_BYTE: f64 = 4.0;

/// Measured with the plugin: `inventor_core::budget` says how.
pub const ASSEMBLY_MEMORY_PER_GRID_BYTE: f64 = 0.7;

/// Measured with the plugin: `inventor_core::budget` says how.
pub const ASSEMBLY_MEMORY_PER_STEP_BYTE: f64 = 1.7;

/// The memory a part takes with a solid of `solid` bytes, `grids` bytes of search grids and
/// `step` bytes of STEP text, without its file and the 1 MiB ([`ASSEMBLY_MEMORY_PART`]).
pub fn part_memory(solid: usize, grids: u64, step: usize) -> f64 {
    ASSEMBLY_MEMORY_PER_SOLID_BYTE * solid as f64
        + ASSEMBLY_MEMORY_PER_GRID_BYTE * grids as f64
        + ASSEMBLY_MEMORY_PER_STEP_BYTE * step as f64
}

/// The fuel of a part's solid and STEP text (counted against its allowance with its work).
pub fn part_fuel_extra(solid: usize, step: usize) -> f64 {
    ASSEMBLY_FUEL_PER_SOLID_BYTE * solid as f64
        + (ASSEMBLY_FUEL_PER_STEP_BYTE + ASSEMBLY_FUEL_PER_DESIGN_BYTE) * step as f64
}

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

// A design of exact solids in the plugin (Fusion; docs/fusion/MAPPING.md "The plugin's
// limits"). Measured through the real plugin (docs/WORKING-NOTES.md "Fusion in the plugin").

/// The share of the fuel limit the estimates of a design may fill. The estimate is rough:
/// the real fuel of eight large designs, found by bisection over copies of the plugin with
/// other fuel limits, was 0.57 to 1.29 times it (docs/WORKING-NOTES.md "Fusion in the
/// plugin"), and a design that runs out of fuel is not imported at all.
const DESIGN_FILL: f64 = 0.7;
/// Fuel of an import whatever the file holds.
const DESIGN_FUEL_BASE: f64 = 0.1e9;
/// Fuel for each byte of the file read from the host.
const DESIGN_FUEL_PER_FILE_BYTE: f64 = 15.0;
/// Fuel for each byte a member of the archive unpacks to (a member design, a design's
/// streams, a solid blob).
const DESIGN_FUEL_PER_UNPACKED_BYTE: f64 = 60.0;
/// Fuel for each byte of STEP text staged for the check (written through once more).
const DESIGN_FUEL_PER_STAGED_BYTE: f64 = 100.0;
/// Fuel for each byte of STEP text of a design's body beyond a part's
/// ([`ASSEMBLY_FUEL_PER_STEP_BYTE`]): the bodies of a design are mostly planes and
/// cylinders, whose reading counts no work, so their fuel follows their text.
const DESIGN_FUEL_PER_STEP_BYTE_MORE: f64 = 550.0;
/// The plugin's memory in use besides the file, the designs unpacked and the STEP texts.
const DESIGN_LIVE_BASE: f64 = 3.0 * MIB;
/// How far the plugin's memory grows while a blob is read beyond what the blob takes
/// (freed memory is not always used again): as measured for the parts of an assembly.
const DESIGN_GROWTH_OVER_MEMORY: f64 = 0.6;
const DESIGN_GROWTH_OVER_LIVE: f64 = 1.4;
const DESIGN_GROWTH_EXTRA: f64 = 5.0 * MIB;
const DESIGN_MEMORY_SLACK: f64 = 4.0 * MIB;
/// What the end takes beyond the texts held (the design staged and handed over in pieces
/// of 1 MiB, SolidCraft's replies, the report).
const DESIGN_MEMORY_END: f64 = 6.0 * MIB;

/// What a body of a design may use while it is read ([`Design::admit`]): the arguments of
/// [`allow_at_most`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyAllowance {
    pub units: u64,
    pub memory: u64,
}

/// What a design of exact solids has cost so far in the plugin: kept while its solid blobs
/// are read one after the other, the smallest first, so that what the limits do not pay for
/// is the largest. The plugin cannot read its fuel, so the fuel is estimated from what was
/// read and written; its memory is read where the plugin can (`memory_now`), else estimated
/// the same way.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    limits: Limits,
    /// Estimated fuel of the work done so far.
    pub fuel: f64,
    /// Bytes held until the design is handed over: the file and the designs unpacked.
    fixed: usize,
    /// Bytes of STEP text held.
    pub held: usize,
    /// Counted work ([`spend`]) of the bodies read so far, those given up included.
    pub work: u64,
    /// The plugin's memory at its highest so far as estimated (where it cannot be read).
    pub estimated_memory: f64,
    /// The plugin's memory at its highest as read by it, when it can.
    pub memory: Option<f64>,
    /// The memory the blob admitted may take.
    room: f64,
    /// The bodies left out, and the blobs whose bodies were not read at all.
    pub bodies_over: usize,
    pub blobs_over: usize,
    /// What the fuel was estimated from, for the report: the bytes unpacked beside the
    /// blobs, the bytes of the blobs admitted, the bodies read.
    pub unpacked: usize,
    pub blob_bytes: usize,
    pub bodies: usize,
}

impl Design {
    /// A file of `file` bytes, read whole.
    pub fn new(limits: &Limits, file: usize) -> Design {
        let mut design = Design {
            limits: *limits,
            fuel: DESIGN_FUEL_BASE + DESIGN_FUEL_PER_FILE_BYTE * file as f64,
            fixed: file,
            held: 0,
            work: 0,
            estimated_memory: 0.0,
            memory: None,
            room: f64::MAX,
            bodies_over: 0,
            blobs_over: 0,
            unpacked: 0,
            blob_bytes: 0,
            bodies: 0,
        };
        design.estimated_memory = design.live();
        design
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    fn live(&self) -> f64 {
        DESIGN_LIVE_BASE + self.fixed as f64 + self.held as f64
    }

    fn top(&self) -> f64 {
        self.limits.memory - DESIGN_MEMORY_SLACK
    }

    /// The fuel of the end with `held` bytes of STEP text: staged once for the check and
    /// handed over once.
    fn end_fuel(&self, held: usize) -> f64 {
        (ASSEMBLY_FUEL_PER_DESIGN_BYTE + DESIGN_FUEL_PER_STAGED_BYTE) * held as f64
    }

    fn fuel_left(&self) -> f64 {
        DESIGN_FILL * self.limits.fuel - self.fuel - self.end_fuel(self.held)
    }

    fn see(&mut self, memory_now: Option<f64>) {
        if let Some(m) = memory_now {
            self.memory = Some(self.memory.unwrap_or(0.0).max(m));
        }
    }

    /// The memory the plugin has now: read, or estimated.
    fn memory_at(&self, memory_now: Option<f64>) -> f64 {
        memory_now.unwrap_or(self.estimated_memory)
    }

    /// What can be taken beside what is in use with the plugin's memory at `memory`.
    fn room_at(&self, memory: f64) -> f64 {
        let over_memory = (self.top() - memory) / DESIGN_GROWTH_OVER_MEMORY;
        let over_live =
            (self.top() - self.live() - DESIGN_GROWTH_EXTRA) / DESIGN_GROWTH_OVER_LIVE;
        over_memory.min(over_live).max(0.0)
    }

    /// Before something of `unpacked` bytes is unpacked and held until the design is
    /// handed over (a member design of an archive), or held only while it is read
    /// (`kept` false: a design's streams): `Err` says why the limits do not pay for it.
    pub fn unpack(
        &mut self,
        unpacked: usize,
        kept: bool,
        memory_now: Option<f64>,
    ) -> Result<(), String> {
        self.see(memory_now);
        let fuel = DESIGN_FUEL_PER_UNPACKED_BYTE * unpacked as f64;
        if fuel > self.fuel_left() {
            return Err(self.fuel_words());
        }
        let room = self.room_at(self.memory_at(memory_now));
        if unpacked as f64 > room {
            return Err(self.memory_words(unpacked as f64, room));
        }
        self.fuel += fuel;
        self.unpacked += unpacked;
        if kept {
            self.fixed += unpacked;
        }
        self.estimated_memory = self
            .estimated_memory
            .max(self.live() + if kept { 0.0 } else { unpacked as f64 });
        Ok(())
    }

    /// Before `bytes` are unpacked and held for a moment beside what is in use (the streams
    /// of a design while its structure is read): `Err` says why the memory does not hold
    /// them. No fuel is counted for them: the reading of a design's structure is in the
    /// file's own share.
    pub fn hold_briefly(&mut self, bytes: usize, memory_now: Option<f64>) -> Result<(), String> {
        self.see(memory_now);
        let room = self.room_at(self.memory_at(memory_now));
        if bytes as f64 > room {
            return Err(self.memory_words(bytes as f64, room));
        }
        self.estimated_memory = self.estimated_memory.max(self.live() + bytes as f64);
        Ok(())
    }

    fn fuel_words(&self) -> String {
        format!(
            "the work done so far is estimated at {:.0} of the {:.0} billion units of work SolidCraft gives the plugin",
            (self.limits.fuel * DESIGN_FILL - self.fuel_left()) / 1e9,
            self.limits.fuel / 1e9
        )
    }

    fn memory_words(&self, takes: f64, room: f64) -> String {
        format!(
            "it is estimated to take {:.0} MB of memory, and the plugin has {:.0} MB left of the {:.0} MB SolidCraft gives it",
            takes / 1e6,
            room / 1e6,
            self.limits.memory / 1e6
        )
    }

    /// Before a solid blob that unpacks to `unpacked` bytes is unpacked and its bodies are
    /// read: what each body of it may use, or why the limits do not pay for the blob.
    pub fn admit(&mut self, unpacked: usize, memory_now: Option<f64>) -> Result<(), String> {
        self.see(memory_now);
        let opening = (DESIGN_FUEL_PER_UNPACKED_BYTE + ASSEMBLY_FUEL_PER_SOLID_BYTE) * unpacked as f64;
        if opening > self.fuel_left() {
            self.blobs_over += 1;
            return Err(self.fuel_words());
        }
        let room = self.room_at(self.memory_at(memory_now));
        let takes = ASSEMBLY_MEMORY_PER_SOLID_BYTE * unpacked as f64;
        if takes > room {
            self.blobs_over += 1;
            return Err(self.memory_words(takes, room));
        }
        self.fuel += opening;
        self.blob_bytes += unpacked;
        self.room = room;
        Ok(())
    }

    /// Before a body of the blob admitted is read ([`allow_at_most`] with what it gives,
    /// then [`hold_solid`] with the blob's bytes).
    pub fn body(&self) -> BodyAllowance {
        let units = (self.fuel_left() / ASSEMBLY_FUEL_PER_UNIT).max(0.0);
        // the texts held since the blob was admitted take from its room
        BodyAllowance {
            units: units as u64,
            memory: self.room.max(0.0) as u64,
        }
    }

    /// After a body is read with `unpacked` bytes of blob behind it: `grids` bytes of
    /// search grids, `text` bytes of STEP text written, `work` counted. `Ok` when its text
    /// is held from now on; `Err` says why the body is left out (the reading was ended, or
    /// the end of the import would not fit beside its text).
    pub fn read(
        &mut self,
        unpacked: usize,
        grids: u64,
        text: usize,
        work: u64,
        stopped: Option<bool>,
    ) -> Result<(), String> {
        self.fuel += (ASSEMBLY_FUEL_PER_STEP_BYTE + DESIGN_FUEL_PER_STEP_BYTE_MORE) * text as f64
            + ASSEMBLY_FUEL_PER_UNIT * work as f64;
        self.work += work;
        self.bodies += 1;
        let took = part_memory(unpacked, grids, text).min(self.room);
        self.estimated_memory = self
            .estimated_memory
            .max(self.live() + DESIGN_GROWTH_OVER_LIVE * took + DESIGN_GROWTH_EXTRA);
        if let Some(for_memory) = stopped {
            self.bodies_over += 1;
            return Err(match for_memory {
                true => self.memory_words(part_memory(unpacked, grids, text), self.room),
                false => self.fuel_words(),
            });
        }
        let fits = self.live() + text as f64 + DESIGN_MEMORY_END <= self.top();
        if !fits {
            self.bodies_over += 1;
            return Err(format!(
                "the STEP texts of the bodies read before it (those of the smaller blobs) and the file take {:.0} MB of the {:.0} MB of memory SolidCraft gives the plugin, and its {:.1} MB would pass them",
                self.live() / 1e6,
                self.limits.memory / 1e6,
                text as f64 / 1e6
            ));
        }
        if self.fuel_left() - self.end_fuel(text) < 0.0 {
            self.bodies_over += 1;
            return Err(self.fuel_words());
        }
        self.held += text;
        self.room -= text as f64;
        Ok(())
    }

    /// Bytes held until now that are freed (the archive once its designs are unpacked, a
    /// design once its bodies are read).
    pub fn free(&mut self, bytes: usize) {
        self.fixed = self.fixed.saturating_sub(bytes);
    }

    /// Bytes of STEP text given back (a body SolidCraft does not confirm is not handed over).
    pub fn release(&mut self, text: usize) {
        self.held = self.held.saturating_sub(text);
    }

    /// The share of the limits used at the end, for the report: estimated fuel, memory
    /// (read, else estimated).
    pub fn facts(&self, memory_now: Option<f64>) -> serde_json::Value {
        let memory = memory_now.or(self.memory);
        serde_json::json!({
            "fuel_estimated": (self.fuel + self.end_fuel(self.held)).round(),
            "fuel_limit": self.limits.fuel,
            "memory_mib": memory.map(|m| (m / MIB * 10.0).round() / 10.0),
            "memory_estimated_mib": (self.estimated_memory / MIB * 10.0).round() / 10.0,
            "memory_limit_mib": self.limits.memory / MIB,
            "step_bytes": self.held,
            "work": self.work,
            "unpacked_bytes": self.unpacked,
            "blob_bytes": self.blob_bytes,
            "bodies_read": self.bodies,
            "bodies_over": self.bodies_over,
            "blobs_over": self.blobs_over,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_design_reads_its_blobs_until_the_memory_is_used() {
        // (fuel for more than the memory holds)
        let limits = Limits {
            fuel: 1e12,
            ..Limits::PLUGIN
        };
        let mut d = Design::new(&limits, 10 << 20);
        // a blob of 2 MiB whose bodies give 6 MiB of text each
        let mut read = 0;
        for _ in 0..40 {
            if d.admit(2 << 20, None).is_err() {
                break;
            }
            let allowed = d.body();
            assert!(allowed.units > 0 && allowed.memory > 0);
            if d.read(2 << 20, 0, 6 << 20, 1000, None).is_err() {
                break;
            }
            read += 1;
        }
        // 128 MiB: the file, the texts held and the room a blob needs beside them
        assert!((10..=18).contains(&read), "{read}");
        assert!(d.estimated_memory <= Limits::PLUGIN.memory, "{}", d.estimated_memory);
        assert_eq!(d.held, read * (6 << 20));
        assert_eq!(d.bodies_over + d.blobs_over, 1);
        // a small one still fits when a large one did not
        assert!(d.admit(1000, None).is_ok() && d.read(1000, 0, 5000, 10, None).is_ok());
    }

    #[test]
    fn bytes_held_for_a_moment_must_fit_beside_the_file() {
        // a file of 90 MiB leaves no room for a stream that unpacks to 70 MiB
        let mut d = Design::new(&Limits::PLUGIN, 90 << 20);
        let why = d.hold_briefly(70 << 20, None).unwrap_err();
        assert!(why.contains("it is estimated to take 73 MB of memory, and the plugin has"), "{why}");
        assert!(d.hold_briefly(1 << 20, None).is_ok());
        // beside a small file it fits, costs no fuel and is counted in the memory's peak
        let mut d = Design::new(&Limits::PLUGIN, 1 << 20);
        let fuel = d.fuel;
        assert!(d.hold_briefly(70 << 20, None).is_ok());
        assert_eq!(d.fuel, fuel);
        assert!(d.estimated_memory >= (71 << 20) as f64);
        // the plugin's memory as read counts: nearly full, nothing more is unpacked
        assert!(d.hold_briefly(70 << 20, Some(100.0 * MIB)).is_err());
    }

    #[test]
    fn a_design_stops_where_the_fuel_is_used() {
        let limits = Limits {
            fuel: 4e9,
            ..Limits::PLUGIN
        };
        let mut d = Design::new(&limits, 1 << 20);
        assert!(d.admit(1 << 20, None).is_ok());
        // 1 MiB of text: 800 a byte written, 200 a byte at the end
        assert!(d.read(1 << 20, 0, 1 << 20, 0, None).is_ok());
        assert!(d.admit(1 << 20, None).is_ok());
        let why = d.read(1 << 20, 0, 3 << 20, 0, None).unwrap_err();
        assert!(why.contains("of the 4 billion units of work"), "{why}");
        // a reading the shared reader ended says which limit
        let mut d = Design::new(&Limits::PLUGIN, 1 << 20);
        d.admit(1 << 20, None).unwrap();
        let why = d.read(1 << 20, 0, 0, 0, Some(true)).unwrap_err();
        assert!(why.contains("MB of memory"), "{why}");
        assert_eq!(d.held, 0);
    }

    #[test]
    fn a_file_too_large_to_unpack_is_refused_with_the_numbers() {
        let mut d = Design::new(&Limits::PLUGIN, 60 << 20);
        let why = d.unpack(80 << 20, true, Some(70.0 * MIB)).unwrap_err();
        assert!(why.contains("84 MB of memory") && why.contains("of the 134 MB"), "{why}");
        assert!(d.unpack(10 << 20, true, Some(70.0 * MIB)).is_ok());
        assert_eq!(d.facts(None)["memory_mib"], 70.0);
    }
}
