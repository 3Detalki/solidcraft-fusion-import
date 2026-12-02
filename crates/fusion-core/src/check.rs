//! The check of a design's solids (docs/fusion/MAPPING.md "Checking a design"): what the shared
//! reader gives for each blob that holds the design's bodies, how SolidCraft reads the STEP
//! written from it, and the verdict of the design.

use autodesk_core::brep;
use autodesk_core::measure::Measure;

/// What was read of one solid blob.
#[derive(Debug, Clone, PartialEq)]
pub struct BlobCheck {
    pub name: String,
    /// The closed bodies carried over, or why the blob gives none.
    pub read: Result<Carried, String>,
}

/// The closed bodies of a blob as they were carried over.
#[derive(Debug, Clone, PartialEq)]
pub struct Carried {
    pub solids: usize,
    pub faces: usize,
    pub tolerance_mm: f64,
    /// The bodies that were not carried over, each with the reader's reason.
    pub left_out: Vec<String>,
    /// SolidCraft's measure of the STEP, `None` when it found no body or was not asked.
    pub stored: Option<Measure>,
    /// Why SolidCraft's reading of the STEP cannot be the reference; empty when it can.
    pub unusable: Vec<String>,
}

/// The verdict of a design.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every solid body of the design is carried over and SolidCraft reads it as written.
    Solids,
    /// What is carried over is read as written; solid bodies are left out.
    Incomplete,
    /// SolidCraft does not read a blob's solids as written, or a blob cannot be read.
    NoReference,
    /// The design holds no solid body.
    NoSolid,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Solids => "SOLIDS",
            Verdict::Incomplete => "INCOMPLETE",
            Verdict::NoReference => "NO REFERENCE",
            Verdict::NoSolid => "NO SOLID",
        }
    }
}

/// The reader's reasons that say a body is no solid body at all (a surface, a wire, an empty
/// body): it is left out and named, and does not count against the design's solids.
const NOT_A_SOLID: &[&str] = &[
    "solid body is not closed",
    "wire",
    "shell without face",
    "body without lump",
];

/// Whether the reader's reason `why` for leaving a body out says it is no solid body
/// ([`NOT_A_SOLID`]): every part of it must.
pub fn not_a_solid(why: &str) -> bool {
    why.split(", ").all(|part| NOT_A_SOLID.contains(&part))
}

/// What was counted for a design.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Counted {
    /// Solid bodies carried over and read by SolidCraft as written.
    pub solids: usize,
    /// Bodies left out that are no solid bodies ([`not_a_solid`]).
    pub others: usize,
    /// Why the design is not [`Verdict::Solids`], each reason once, in the order found.
    pub reasons: Vec<String>,
}

/// The verdict of a design from its blobs, with what was counted.
pub fn verdict(blobs: &[BlobCheck]) -> (Verdict, Counted) {
    let mut c = Counted::default();
    let (mut refused, mut unread) = (false, false);
    let say = |reasons: &mut Vec<String>, why: &str| {
        if !reasons.iter().any(|r| r == why) {
            reasons.push(why.to_string());
        }
    };
    for blob in blobs {
        match &blob.read {
            // a blob with no closed body: sketches, surfaces
            Err(why) if why == brep::NO_SOLID => {}
            Err(why) => {
                unread = true;
                say(&mut c.reasons, why);
            }
            Ok(carried) => {
                for why in &carried.left_out {
                    if not_a_solid(why) {
                        c.others += 1;
                    } else {
                        refused = true;
                        for part in why.split(", ") {
                            say(&mut c.reasons, part);
                        }
                    }
                }
                match (&carried.stored, carried.unusable.is_empty()) {
                    (Some(_), true) => c.solids += carried.solids,
                    (None, true) => {
                        unread = true;
                        say(
                            &mut c.reasons,
                            "SolidCraft finds no body in the stored solid",
                        );
                    }
                    (_, false) => {
                        unread = true;
                        for why in &carried.unusable {
                            say(&mut c.reasons, why);
                        }
                    }
                }
            }
        }
    }
    let verdict = if unread {
        Verdict::NoReference
    } else if refused {
        Verdict::Incomplete
    } else if c.solids > 0 {
        Verdict::Solids
    } else {
        Verdict::NoSolid
    };
    (verdict, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure() -> Measure {
        Measure {
            bodies: 1,
            volume: 1.0,
            area: 6.0,
            faces: 6,
            kernel_faces: Some(6),
            shells: Some(1),
            pieces: None,
            min: [0.0; 3],
            max: [1.0; 3],
            com: Some([0.5; 3]),
            open: 0,
            closed: 1,
            notes: Vec::new(),
        }
    }

    fn blob(left_out: &[&str], unusable: &[&str]) -> BlobCheck {
        BlobCheck {
            name: "a.smbh".to_string(),
            read: Ok(Carried {
                solids: 1,
                faces: 6,
                tolerance_mm: 0.0,
                left_out: left_out.iter().map(|s| s.to_string()).collect(),
                stored: Some(measure()),
                unusable: unusable.iter().map(|s| s.to_string()).collect(),
            }),
        }
    }

    fn unread(why: &str) -> BlobCheck {
        BlobCheck {
            name: "b.smbh".to_string(),
            read: Err(why.to_string()),
        }
    }

    #[test]
    fn a_design_is_judged_by_its_worst_blob() {
        // carried over whole; a surface left out does not count against it
        let (v, c) = verdict(&[blob(&[], &[]), blob(&["solid body is not closed"], &[])]);
        assert_eq!((v, c.solids, c.others), (Verdict::Solids, 2, 1));
        assert!(c.reasons.is_empty());
        // a solid body the reader refuses
        let (v, c) = verdict(&[
            blob(&["spline-surface (VBL_SURF), wire"], &[]),
            blob(&[], &[]),
        ]);
        assert_eq!(v, Verdict::Incomplete);
        assert_eq!(c.reasons, ["spline-surface (VBL_SURF)", "wire"]);
        // SolidCraft misreads one blob, or a blob cannot be read: no reference, whatever else
        let turned = "SolidCraft turns faces of the stored solid over";
        let (v, c) = verdict(&[
            blob(&["lump with several shells"], &[]),
            blob(&[], &[turned]),
        ]);
        assert_eq!((v, c.solids), (Verdict::NoReference, 1));
        assert_eq!(c.reasons, ["lump with several shells", turned]);
        assert_eq!(verdict(&[unread("unknown tag 1F")]).0, Verdict::NoReference);
        // nothing solid anywhere
        assert_eq!(verdict(&[unread(brep::NO_SOLID)]).0, Verdict::NoSolid);
        assert_eq!(verdict(&[]).0, Verdict::NoSolid);
    }

    #[test]
    fn a_body_is_no_solid_when_every_reason_says_so() {
        assert!(not_a_solid("wire"));
        assert!(not_a_solid("shell without face, wire"));
        assert!(!not_a_solid("wire, spline-surface (cyl_spl_sur)"));
    }
}
