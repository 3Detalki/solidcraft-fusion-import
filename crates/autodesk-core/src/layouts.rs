//! The numbers of the stored solid's stream that depend on its version (docs/inventor/FORMAT.md
//! section 6, docs/fusion/FORMAT.md "The solids"). Inventor's other release-dependent numbers
//! are in `inventor_core::layouts`.

/// The stored solid (FORMAT.md section 6): millimetres per stored unit, as its header says.
pub const SOLID_MM_PER_UNIT: f64 = 10.0;
/// Stream versions of the stored solid the layout was worked out on: Inventor 2016 to 2026.
const SOLID_VERSIONS: (u32, u32) = (22100, 23100);

/// The first stream version whose `coedge` records hold a number before the pcurve, and whose
/// tolerant coedges hold more after their curve (FORMAT.md "The stream of releases 2008 to
/// 2013"): Inventor 2013. The streams of 2008 to 2012 (21300 to 21700) have neither.
const SOLID_COEDGE_NUMBERED_FROM: u32 = 21800;

pub fn solid_coedge_numbered(version: u32) -> bool {
    version >= SOLID_COEDGE_NUMBERED_FROM
}

pub fn solid_version_known(version: u32) -> bool {
    (SOLID_VERSIONS.0..=SOLID_VERSIONS.1).contains(&version)
}
