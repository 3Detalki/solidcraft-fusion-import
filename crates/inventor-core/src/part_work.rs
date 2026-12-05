//! A part's own work planes, axes and points (FORMAT.md "A part's own work planes, axes and
//! points"): the nodes of the assembly's (`assembly_features::work_of`), found through the
//! labels of the part's design segment.

use crate::assembly_features::{self, Nodes, ViewHides, Work};
use crate::container::RawNode;
use crate::layouts::FeatureItemLayout;
use crate::nodes as n;

/// One work plane, axis or point the user made.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// `work plane`, `work axis` or `work point`.
    pub what: &'static str,
    /// Its name in the browser.
    pub name: String,
    /// Where it stands and whether the file shows it, or why that does not read.
    pub work: Result<Work, String>,
}

/// What a part holds beside its features.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartWork {
    /// In the browser's order, the items inside others after them.
    pub items: Vec<Item>,
    /// How many user coordinate systems the part has (not carried over).
    pub ucs: usize,
    /// The part is read for an assembly, which gets none of this: how many items it has.
    pub in_assembly: Option<usize>,
}

impl PartWork {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.ucs == 0 && self.in_assembly.is_none()
    }

    /// The part read for an assembly: the items are counted, not kept.
    pub fn counted(self) -> PartWork {
        let n = self.items.len() + self.ucs;
        PartWork {
            items: Vec::new(),
            ucs: 0,
            in_assembly: (n > 0).then_some(n),
        }
    }
}

/// The work planes, axes and points of the part whose design segment has the nodes `dc`,
/// saved by the release `year`; `view` is what its active design view hides, when it has one.
/// Every such node a label reaches from the root counts, also inside a feature or another
/// work item; those of the origin folder and of a user coordinate system do not.
pub fn read(dc: &[RawNode], view: Option<&ViewHides>, year: u32) -> PartWork {
    let nodes = Nodes {
        nodes: dc,
        l: FeatureItemLayout::for_year(year),
    };
    let mut out = PartWork::default();
    let Some(root) = dc.iter().find(|x| x.type_id == n::ROOT) else {
        return out;
    };
    // what the origin folder and the coordinate systems hold is none of the user's work
    // geometry, also where the label of a feature that uses it lists it again
    let mut theirs = std::collections::HashSet::new();
    let mut stack: Vec<u32> = dc
        .iter()
        .filter(|x| matches!(x.type_id.as_str(), n::ORIGIN | n::UCS))
        .filter_map(|x| nodes.label(x))
        .flat_map(|(children, _)| children)
        .collect();
    while let Some(number) = stack.pop() {
        if theirs.insert(number) {
            stack.extend(nodes.get(number).and_then(|x| nodes.label(x)).map(|l| l.0).unwrap_or_default());
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![root.number];
    while let Some(number) = stack.pop() {
        if !seen.insert(number) || theirs.contains(&number) {
            continue;
        }
        let Some(node) = nodes.get(number) else {
            continue;
        };
        let what = match node.type_id.as_str() {
            n::ORIGIN => continue,
            n::UCS => {
                out.ucs += 1;
                continue;
            }
            n::PLANE => Some("work plane"),
            n::AXIS => Some("work axis"),
            n::WORK_POINT => Some("work point"),
            _ => None,
        };
        let label = nodes.label(node);
        if let (Some(what), Some((_, name))) = (what, &label) {
            let work = match nodes.head(node) {
                Some((_, flags, _, index)) => {
                    assembly_features::work_of(node, (flags, index), view, year)
                }
                None => Err("its header does not read".to_string()),
            };
            out.items.push(Item {
                what,
                name: name.clone(),
                work,
            });
        }
        if let Some((children, _)) = label {
            stack.extend(children.into_iter().rev());
        }
    }
    out
}

/// The counts of `items` by kind, in words: `2 work planes, 1 work axis`.
pub fn counted<'a>(items: impl IntoIterator<Item = &'a Item>) -> String {
    let mut n = [0usize; 3];
    for i in items {
        match i.what {
            "work plane" => n[0] += 1,
            "work axis" => n[1] += 1,
            _ => n[2] += 1,
        }
    }
    let words = [("work plane", "work planes"), ("work axis", "work axes"), ("work point", "work points")];
    let said: Vec<String> = n
        .iter()
        .zip(words)
        .filter(|(n, _)| **n > 0)
        .map(|(n, (one, more))| format!("{n} {}", if *n == 1 { one } else { more }))
        .collect();
    said.join(", ")
}

#[cfg(test)]
mod tests {
    use crate::assembly_features::WorkGeometry as G;

    fn fixture(file: &str) -> Vec<u8> {
        std::fs::read(format!("{}/../../tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// `bar.ipt`: two axes and two planes, all switched off; the origin plane that a feature's
    /// label lists again is none of them. Each axis is the axis of a hole of the stored solid.
    #[test]
    fn the_work_geometry_of_bar() {
        let data = fixture("bar.ipt");
        let part = crate::import(&data, None).unwrap();
        let w = &part.work;
        let named: Vec<(&str, &str)> = w.items.iter().map(|i| (i.what, i.name.as_str())).collect();
        assert_eq!(
            named,
            [("work axis", "Work Axis3"), ("work axis", "Work Axis4"), ("work plane", "Work Plane3"), ("work plane", "Work Plane4")]
        );
        assert!(w.items.iter().all(|i| i.work.as_ref().is_ok_and(|w| !w.shown && !w.by_kind)));
        assert_eq!((w.ucs, w.in_assembly), (0, None));
        let solid = crate::Source::open(&data, None).unwrap();
        let solid = solid.stored_solid().unwrap();
        for i in &w.items[..2] {
            let Ok(crate::assembly_features::Work { geometry: G::Axis { point, direction }, .. }) = i.work else {
                panic!("{i:?}");
            };
            let off = |p: [f64; 3]| {
                let d = [p[0] - point[0], p[1] - point[1], p[2] - point[2]];
                let c = [
                    d[1] * direction[2] - d[2] * direction[1],
                    d[2] * direction[0] - d[0] * direction[2],
                    d[0] * direction[1] - d[1] * direction[0],
                ];
                (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
            };
            let through = solid.surfaces.iter().any(|s| {
                matches!(s, crate::brep::Surface::Cone { centre, axis, .. }
                    if off(*centre) < 1e-6 && off([centre[0] + axis[0], centre[1] + axis[1], centre[2] + axis[2]]) < 1e-6)
            });
            assert!(through, "{} runs through no cylinder of the stored solid", i.name);
        }
    }

    /// NIST CTC 03: three work planes and three coordinate systems, whose planes, axes and
    /// points are not counted as the user's; FTC 06 shows one of its four planes.
    #[test]
    fn coordinate_systems_are_counted_apart() {
        let part = crate::import(&fixture("nist/INV_nist_ctc_03_asme1_2021.ipt"), None).unwrap();
        let named: Vec<&str> = part.work.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(named, ["Work Plane1", "Work Plane2", "Work Plane3"]);
        assert_eq!(part.work.ucs, 3);
        let part = crate::import(&fixture("nist/INV_nist_ftc_06_asme1_2021.ipt"), None).unwrap();
        let shown: Vec<(&str, bool)> =
            part.work.items.iter().map(|i| (i.name.as_str(), i.work.as_ref().is_ok_and(|w| w.shown))).collect();
        assert_eq!(
            shown,
            [("Work Plane1", false), ("Work Plane2", false), ("Work Plane5", false), ("Work Plane6", true)]
        );
        assert_eq!(part.work.ucs, 7);
    }

    #[test]
    fn counts_in_words() {
        let item = |what| super::Item { what, name: String::new(), work: Err(String::new()) };
        let items = [item("work plane"), item("work point"), item("work plane"), item("work axis")];
        assert_eq!(super::counted(&items), "2 work planes, 1 work axis, 1 work point");
        assert_eq!(super::counted(&items[1..2]), "1 work point");
    }
}
