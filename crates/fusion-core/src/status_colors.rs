//! Each component coloured by how its solids came in: the import option `status_colors`
//! (docs/fusion/MAPPING.md "Colours by import result"). Off by default. The colour is the
//! component's appearance (`autodesk_core::design::color_components`), shared by every
//! occurrence of it; Inventor's colours and their order, Fusion's meanings.

use serde_json::{json, Value};

/// How a component's solids came in, from the best to the worst.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Every solid body of it, each read by SolidCraft as written.
    Confirmed,
    /// Every solid body of it, not checked by SolidCraft (`solids-unchecked`).
    Unchecked,
    /// Solid bodies of it left out (not read, not confirmed, over the limits).
    LeftOut,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Confirmed, Status::Unchecked, Status::LeftOut];

    /// Inventor's colours (the Okabe-Ito palette): green, yellow, red.
    pub fn color(self) -> [u8; 3] {
        match self {
            Status::Confirmed => [0, 158, 115],
            Status::Unchecked => [240, 228, 66],
            Status::LeftOut => [213, 94, 0],
        }
    }

    /// The appearance's name, as the app lists it.
    pub fn name(self) -> &'static str {
        match self {
            Status::Confirmed => "Fusion import: solids confirmed",
            Status::Unchecked => "Fusion import: solids not checked",
            Status::LeftOut => "Fusion import: solids left out",
        }
    }

    /// The colour and what it means, for the legend.
    pub fn words(self) -> &'static str {
        match self {
            Status::Confirmed => "green: every solid of the component, each read by SolidCraft as stored in the file",
            Status::Unchecked => "yellow: every solid of the component, not checked by SolidCraft",
            Status::LeftOut => "red: solids of the component left out (listed below)",
        }
    }
}

/// The status of each component of `components` (id, bodies written, bodies left out:
/// `import::Imported::components`); `checked`: SolidCraft confirmed the bodies written.
pub fn looks(components: &[(u64, usize, usize)], checked: bool) -> Vec<(u64, Status)> {
    components
        .iter()
        .map(|&(id, _, short)| {
            let status = match (short, checked) {
                (1.., _) => Status::LeftOut,
                (0, true) => Status::Confirmed,
                (0, false) => Status::Unchecked,
            };
            (id, status)
        })
        .collect()
}

/// `looks` written into `document` as the components' appearances.
pub fn apply(document: &mut Value, looks: &[(u64, Status)]) {
    let looks: Vec<(u64, [u8; 3], &str)> = looks.iter().map(|&(id, s)| (id, s.color(), s.name())).collect();
    autodesk_core::design::color_components(document, &looks);
}

/// The report's item that gives the legend: the colours in use with how many components
/// have each, then the others.
pub fn item(looks: &[(u64, Status)]) -> Value {
    let used: Vec<String> = Status::ALL
        .iter()
        .filter_map(|&s| {
            let n = looks.iter().filter(|(_, l)| *l == s).count();
            (n > 0).then(|| format!("{} ({n})", s.words()))
        })
        .collect();
    let message = if used.is_empty() {
        "The option to colour components by the import result is on, but no component has a solid to colour".to_string()
    } else {
        let others: Vec<&str> = Status::ALL
            .iter()
            .filter(|s| !looks.iter().any(|(_, l)| l == *s))
            .map(|s| s.words())
            .collect();
        let mut message = format!("Coloured by the import result, as the appearance of each component: {}.", used.join("; "));
        if !others.is_empty() {
            message.push_str(&format!(" The colours of the other results: {}.", others.join("; ")));
        }
        message.push_str(" Change or remove them with Appearance like any other");
        message
    };
    json!({ "severity": "info", "title": "Colours by import result", "subject": "components",
            "message": message, "code": "status-colors" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_component_that_lost_a_solid_is_red_whether_or_not_the_rest_was_checked() {
        let components = [(4, 2, 0), (5, 1, 1), (6, 0, 3)];
        assert_eq!(
            looks(&components, true),
            [(4, Status::Confirmed), (5, Status::LeftOut), (6, Status::LeftOut)]
        );
        assert_eq!(looks(&components, false)[0], (4, Status::Unchecked));
        let mut d = json!({ "components": [] });
        apply(&mut d, &looks(&components, true));
        assert_eq!(
            d["appearances"]["components"]["4"],
            json!({ "color": [0, 158, 115], "name": "Fusion import: solids confirmed", "opacity": 1.0 })
        );
        assert_eq!(d["appearances"]["components"]["6"]["name"], "Fusion import: solids left out");
    }

    #[test]
    fn the_legend_names_the_colours_in_use_with_their_counts_first() {
        let told = item(&[(1, Status::Confirmed), (2, Status::LeftOut), (3, Status::LeftOut)]);
        assert_eq!((told["code"].as_str(), told["severity"].as_str()), (Some("status-colors"), Some("info")));
        let message = told["message"].as_str().unwrap();
        assert!(message.contains("as stored in the file (1); red: solids of the component left out (listed below) (2). The colours of the other results: yellow"), "{message}");
        assert!(item(&[])["message"].as_str().unwrap().contains("no component has a solid"));
    }
}
