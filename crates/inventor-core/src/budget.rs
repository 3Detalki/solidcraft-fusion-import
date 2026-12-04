//! The work counted while a solid is read ([`spend`]), and the times of SolidCraft's opening
//! of a design above which the constraints of an assembly are not made
//! (docs/inventor/MAPPING.md "Assemblies: constraints and joints").

pub use autodesk_core::budget::*;

/// Why what a lost feature did to the solid is not looked up when the user asked for the
/// exact solid only (`Source::without_proofs`): the history is not checked, so it decides
/// nothing.
pub const NO_PROOFS_CHOSEN: &str = "the history was not checked against the stored solid, on request (import option for the exact solid only)";

/// The constraints and joints of sub-assembly files are made only in a design whose opening
/// is estimated to take at most this, ms (`selfcheck::solid_open_ms`: 3 s for each MB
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

/// The largest design file SolidCraft opens by default, bytes: a design written beyond it is
/// named ([`crate::assembly_design::over_open_limit`]).
pub use autodesk_core::design::OPEN_LIMIT_BYTES as DESIGN_OPEN_LIMIT_BYTES;
