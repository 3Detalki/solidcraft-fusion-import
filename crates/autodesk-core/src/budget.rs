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
