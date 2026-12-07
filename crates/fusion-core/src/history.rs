//! The history of a Fusion design as SolidCraft features (docs/fusion/FORMAT.md "The
//! history", docs/fusion/MAPPING.md "History"): the user parameters, the sketches (lines,
//! circles and arcs, with decoded rules or named fixed-geometry fallback),
//! distance/planar To Object extrudes, face profiles,
//! equal-distance chamfers and constant-radius fillets. Component-local
//! feature lists are checked independently. Whatever is not read by a rule of the docs is a
//! [`Refusal`]: the design then stays its exact solids, and the refusal says why. Whether
//! the history gives the stored solids is not decided here (`selfcheck::history`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::cell::RefCell;
use std::f64::consts::TAU;

use autodesk_core::geom::{num, Shape, V2, V3};
use autodesk_core::regions::{self, Loop, Piece};
use serde_json::{json, Value};

use crate::structure::{self, Cursor, Loss, Meta, Ref};
use crate::tracking::Inputs;
use crate::edge_binding::{self,Geometry as EdgeGeometry,Selection as EdgeSelection};
use crate::face_binding::Selection as FaceSelection;
#[path="sketch_rules.rs"]
mod sketch_rules;

const FEATURES: &str = "2F4C1849";
const PARAMETER: &str = "7A6A3D31";
const ITEM: &str = "D91D429C";
const SKETCH_FEATURE: &str = "8DA771B7";
const SKETCH: &str = "44A64366";
const PLACEMENT: &str = "7B6C3C2D";
const CURRENT_FRAME: &str = "F47A46FB";
const LINE: &str = "DCA267ED";
const CIRCLE: &str = "F0130424";
const EXTRUDE: &str = "DD405BC2";
const PROFILE: &str = "2CA5A1CD";
const SELECTION: &str = "4BD53E5A";
const PIECES: &str = "0D57BD2F";
const FACES_PROFILE: &str = "5662F619";
const CHAMFER: &str = "F757D611";
const CHAMFER_SET: &str = "0D383DB2";
const FILLET: &str = "A07D5F17";
const FILLET_SET: &str = "4A557CE2";
const TRACKED_LINE: &str = "50AEE8B4";
const TRACKED_CIRCLE: &str = "B0B3FA59";
const RECTANGULAR: &str = "AE12AD3F";
const PATTERN_DATA: &str = "EA0E146E";
const PATTERN_DIRECTION: &str = "F2A7590D";
const COMPONENT_FEATURE: &str = "54F9ACE8";
const WORK_PLANE: &str = "D869265F";
/// Sketch curves that are not read: (class, what it is).
const CURVES_NOT_READ: [(&str, &str); 10] = [
    ("D82E012F", "spline"),
    ("FF23079A", "ellipse"),
    ("111A78C2", "curve of class 111A78C2"),
    ("EE518F9E", "curve of class EE518F9E"),
    ("CC039B2C", "curve of class CC039B2C"),
    ("16DEFC4D", "line of subclass 16DEFC4D"),
    ("F279874A", "line of subclass F279874A"),
    ("AE42BAB6", "line of subclass AE42BAB6"),
    ("EA3B930A", "line of subclass EA3B930A"),
    ("58751243", "line of subclass 58751243"),
];
/// The feature kinds a refusal names (FORMAT.md "Kinds in the feature lists").
const KINDS: [(&str, &str); 44] = [
    ("54F9ACE8", "component made or placed"),
    ("D7015B81", "BaseFeature"),
    ("8DFDD543", "Joint"),
    ("A07D5F17", "Fillet"),
    ("D57B1A22", "PasteInstance"),
    ("F757D611", "Chamfer"),
    ("428B5C6E", "component inserted from another design"),
    ("8EE00B00", "Position snapshot"),
    ("64E40C8E", "Move"),
    ("29EF07D3", "DeleteFace"),
    ("D869265F", "WorkPlane"),
    ("2A94257F", "Combine"),
    ("AA8B3D40", "As-built joint"),
    ("66E375EA", "DerivedInstance"),
    ("D087EFE5", "OffsetFaces"),
    ("A917FE80", "timeline group"),
    ("D3DC9613", "RemoveInstance"),
    ("BA3059E4", "PasteBodies"),
    ("AE12AD3F", "RectangularPattern"),
    ("1C037A07", "Hole"),
    ("56225BC7", "ComponentFromBodies"),
    ("4A782808", "RemoveBody"),
    ("65CA3206", "Split"),
    ("D1728651", "Mirror"),
    ("584D9526", "Thread"),
    ("21B67709", "MoveFace"),
    ("E3849A15", "Revolve"),
    ("11F1A5CE", "CircularPattern"),
    ("21E03EC1", "Ground"),
    ("71BBEDD5", "MirrorComponent"),
    ("F4163A07", "Draft"),
    ("E8063467", "Shell"),
    ("FCBB1707", "Sweep"),
    ("99F6967E", "base mesh feature"),
    ("02E8AA49", "JointOrigin"),
    ("D45FD6C4", "Scale"),
    ("0EE4A83E", "Canvas"),
    ("C3A9ECCE", "Emboss"),
    ("F193B033", "Box"),
    ("B6678572", "Loft"),
    ("8ACBA2E5", "ExternalDerived"),
    ("6AA4C36C", "Cylinder"),
    ("803DEC43", "WorkAxis"),
    ("5F40832C", "WorkPoint"),
];
const ATTRIBUTE: &[u8] = b"IntrinsicMetaTypeuint64";
/// File lengths are cm.
const MM: f64 = 10.0;
/// Units SolidCraft reads in an expression as Fusion does (tried on 0.54.1: `2 cm` is 20 mm,
/// `1 in` 25.4 mm, `1 ft` 304.8 mm, `30 deg` 30 degrees).
const UNITS: [&str; 6] = ["mm", "cm", "m", "in", "ft", "deg"];
/// Fusion's units of a length.
const LENGTHS: [&str; 5] = ["mm", "cm", "m", "in", "ft"];
/// Names not given to a parameter. SolidCraft 0.54.1 takes any name, these too, but in an
/// expression they would stand for a unit, a constant or a function.
const RESERVED: [&str; 22] = [
    "mm", "cm", "m", "in", "ft", "deg", "rad", "pi", "e", "sin", "cos", "tan", "asin", "acos",
    "atan", "sqrt", "abs", "min", "max", "floor", "ceil", "round",
];

/// Why a design's history is not written: the design stays its exact solids.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// The kind of the reason.
    pub code: &'static str,
    /// What of that kind, short, the same text for the same case in every design (the
    /// feature kinds, the curve's kind); may be empty.
    pub what: String,
    pub message: String,
}

fn refusal(code: &'static str, what: &str, message: String) -> Refusal {
    Refusal {
        code,
        what: what.to_string(),
        message,
    }
}

/// A feature of the history.
#[derive(Debug, Clone, PartialEq)]
pub enum Feature {
    Sketch {
        name: String,
        /// (origin, x axis, y axis) in mm; none: the origin's XY plane.
        plane: Option<[[f64; 3]; 3]>,
        /// Native points, curves and decoded constraints, or a named fixed-geometry fallback.
        sketch: Value,
    },
    FaceProfile {
        name:String,
        selection:FaceSelection,
        face_name:String,
        at:V3,
        names_first:u64,
    },
    Fillet {
        name:String,
        groups:Vec<(String,Vec<EdgeSelection>)>,
        edges:Vec<V3>,
        edge_names:Vec<String>,
        edge_radii:Vec<String>,
        names_first:u64,
    },
    Extrude {
        name: String,
        /// The sketch feature, by its place among the features.
        sketch: usize,
        /// One point inside each region of the profile, sketch coordinates in mm.
        points: Vec<V2>,
        /// The length as an expression (a parameter's name or a length).
        distance: String,
        /// Along the sketch's normal.
        positive: bool,
        symmetric: bool,
        operation: &'static str,
    },
    Chamfer {
        name: String,
        edges: Vec<V3>,
        distance: String,
        two_distances: Option<crate::chamfer_sides::TwoDistances>,
        selections: Vec<EdgeSelection>,
        edge_names: Vec<String>,
        names_first: u64,
    },
    RectangularPattern {
        name: String,
        features: Vec<usize>,
        bodies: Vec<u64>,
        axes: [PatternAxis; 2],
    },
    WorkPlane {
        name: String,
        base: [V3; 3],
        distance: String,
    },
    CornerAnchor {name:String,anchor:crate::compound::Anchor},
    CornerTool {name:String,anchors:[usize;3],radius:String,value:f64},
    CornerTrim {name:String,sketch:usize,body:u64,positive:bool},
    SketchBoundary {name:String,source:usize,curves:Vec<String>},
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatternAxis {
    pub direction: V3,
    pub count: String,
    pub distance: String,
    pub total_extent: bool,
}

impl PatternAxis {
    fn spacing(&self) -> String {
        if self.total_extent { format!("({}) / max(({}) - 1, 1)", self.distance, self.count) }
        else { self.distance.clone() }
    }
}

/// The history of a design, ready to write.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    /// SolidCraft parameters: `{"name", "expr", "unit"}`.
    pub params: Vec<Value>,
    /// Source parameter object ids, scoped to the member design by the caller.
    pub parameter_ids: BTreeMap<String, u64>,
    pub features: Vec<Feature>,
    /// Native sketch -> earlier construction plane, after rebasing its curves.
    pub sketch_planes: BTreeMap<usize, usize>,
    pub sketch_faces:BTreeMap<usize,FaceAttachment>,
    /// Exact source body object -> native feature making its sole output body.
    pub body_sources: BTreeMap<u64, usize>,
    /// Associative end faces of To Object extrudes, in their component's frame.
    pub extrude_ends:BTreeMap<usize,FaceEnd>,
    pub extrude_profiles:BTreeMap<usize,Value>,
    pub chamfer_batches:BTreeMap<usize,usize>,
    pub chamfer_sizes:BTreeMap<usize,f64>,
    pub compound_corners:BTreeMap<usize,Vec<(u64,V3)>>,
    /// Each parameter's value in the file, as SolidCraft says a value (mm, radians, or the
    /// plain number): the check compares them.
    pub values: Vec<(String, f64)>,
    /// What the history does not carry over (it gives the same solids all the same).
    pub losses: Vec<Loss>,
}

#[derive(Debug,Clone,PartialEq)]
pub struct FaceEnd {
    pub selection:FaceSelection,
    pub offset:String,
    pub face_name:String,
    pub at:V3,
    pub names_first:u64,
}

#[derive(Debug,Clone,PartialEq)]
pub struct FaceAttachment {pub selection:FaceSelection,pub face_name:String,pub at:V3,pub names_first:u64}

/// One parameter namespace for an assembled document. A shared parameter is identified
/// by its source design and object id, never by equal names or evaluated values.
#[derive(Default)]
pub(crate) struct ParameterNames {
    taken: BTreeSet<String>,
    sources: BTreeMap<(usize, u64), (String, Value)>,
}

impl History {
    pub fn sketches(&self) -> usize {
        let is = |f: &&Feature| matches!(f, Feature::Sketch { .. }|Feature::FaceProfile {..}|Feature::CornerAnchor {..}|Feature::CornerTool {..}|Feature::SketchBoundary {..});
        self.features.iter().filter(is).count()
    }

    /// Gives each parameter whose name is in `taken` (another component's) a name of its
    /// own, `NAME_2`, in every expression and feature that names it (a loss,
    /// `parameter-renamed`), and adds this history's names to `taken`: a design's
    /// parameters are one list for all its components.
    pub fn distinct(&mut self, taken: &mut BTreeSet<String>) {
        self.name_parameters(taken, None);
    }

    pub(crate) fn in_design(&mut self, source: usize, names: &mut ParameterNames) {
        self.name_parameters(&mut names.taken, Some((source, &mut names.sources)));
    }

    fn name_parameters(
        &mut self,
        taken: &mut BTreeSet<String>,
        mut shared: Option<(usize, &mut BTreeMap<(usize, u64), (String, Value)>)>,
    ) {
        let own: BTreeSet<String> = self.params.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
        let mut new: HashMap<String, String> = HashMap::new();
        for name in &own {
            let definition = self.params.iter().find(|p| p["name"].as_str() == Some(name));
            let identity = self.parameter_ids.get(name).copied();
            let previous = shared.as_ref().and_then(|(source, sources)| {
                let (given, original) = sources.get(&(*source, identity?))?;
                (Some(original) == definition).then(|| given.clone())
            });
            let given = match previous {
                Some(given) => given,
                None => {
                    let mut given = name.clone();
                    let mut n = 1;
                    while taken.contains(&given) || (given != *name && own.contains(&given)) {
                        n += 1;
                        given = format!("{name}_{n}");
                    }
                    if let (Some((source, sources)), Some(id), Some(definition)) =
                        (shared.as_mut(), identity, definition)
                    {
                        // A conflicting decode is not allowed to overwrite the first
                        // identity binding or silently merge distinct definitions.
                        sources.entry((*source, id)).or_insert((given.clone(), definition.clone()));
                    }
                    given
                }
            };
            taken.insert(given.clone());
            if given != *name {
                new.insert(name.clone(), given);
            }
        }
        if new.is_empty() {
            return;
        }
        let swapped = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            let (mut out, mut k) = (String::with_capacity(text.len() + 8), 0);
            while k < chars.len() {
                let start = k;
                if chars[k].is_ascii_digit() || chars[k] == '.' {
                    // a number with its exponent is no name
                    while k < chars.len() && (chars[k].is_ascii_digit() || chars[k] == '.') {
                        k += 1;
                    }
                    let exponent = k + 1 < chars.len()
                        && (chars[k] == 'e' || chars[k] == 'E')
                        && (chars[k + 1].is_ascii_digit() || (matches!(chars[k + 1], '+' | '-') && chars.get(k + 2).is_some_and(char::is_ascii_digit)));
                    if exponent {
                        k += 2;
                        while k < chars.len() && chars[k].is_ascii_digit() {
                            k += 1;
                        }
                    }
                    out.extend(&chars[start..k]);
                } else if chars[k].is_ascii_alphabetic() || chars[k] == '_' {
                    while k < chars.len() && (chars[k].is_ascii_alphanumeric() || chars[k] == '_') {
                        k += 1;
                    }
                    let word: String = chars[start..k].iter().collect();
                    out.push_str(new.get(&word).unwrap_or(&word));
                } else {
                    out.push(chars[k]);
                    k += 1;
                }
            }
            out
        };
        for p in &mut self.params {
            for key in ["name", "expr"] {
                if let Some(text) = p[key].as_str().map(swapped) {
                    p[key] = json!(text);
                }
            }
        }
        for (name, _) in &mut self.values {
            if let Some(given) = new.get(name) {
                *name = given.clone();
            }
        }
        self.parameter_ids = std::mem::take(&mut self.parameter_ids).into_iter()
            .map(|(name, id)| (new.get(&name).cloned().unwrap_or(name), id)).collect();
        for end in self.extrude_ends.values_mut(){end.offset=swapped(&end.offset);}
        for f in &mut self.features {
            match f {
                Feature::Sketch {sketch,..}=>{
                    if let Some(points)=sketch["points"].as_array_mut(){for p in points {for key in ["x","y"] {
                        if let Some(expr)=p["exprs"][key].as_str(){let expr=swapped(expr);p["exprs"][key]=json!(expr);}
                    }}}
                    if let Some(constraints)=sketch["constraints"].as_array_mut(){for c in constraints {
                        if let Some(param)=c["param"].as_str(){let param=swapped(param);c["param"]=json!(param);}
                    }}
                },
                Feature::Chamfer {distance,two_distances,..}=>{
                    *distance=swapped(distance);
                    if let Some(two)=two_distances {two.distance=swapped(&two.distance);}
                },
                Feature::Extrude { distance, .. } | Feature::WorkPlane { distance, .. } =>
                    *distance = swapped(distance),
                Feature::RectangularPattern { axes, .. } => {
                    for axis in axes { axis.count = swapped(&axis.count); axis.distance = swapped(&axis.distance); }
                },
                Feature::Fillet {groups,edge_radii,..}=>{
                    for (radius,_) in groups {*radius=swapped(radius);}
                    for radius in edge_radii {*radius=swapped(radius);}
                },
                Feature::CornerAnchor {anchor,..}=>{for expr in &mut anchor.offsets {*expr=swapped(expr);}},
                Feature::CornerTool {radius,..}=>*radius=swapped(radius),
                _ => {},
            }
        }
        let mut first: Vec<(&String, &String)> = new.iter().collect();
        first.sort();
        self.losses.push(Loss {
            code: "parameter-renamed",
            count: new.len(),
            message: format!("parameters with a name another component's parameter has get a number behind it (the first: {} is {})", first[0].0, first[0].1),
        });
    }

    /// The features as the design document holds them, with the ids `first`, `first` + 1,
    /// ... and in the component `component`.
    pub fn written(&self, first: u64, component: u64) -> Vec<Value> {
        let mut out:Vec<Value> = Vec::with_capacity(self.features.len());
        for (k, feature) in self.features.iter().enumerate() {
            let id = first + k as u64;
            out.push(match feature {
                Feature::SketchBoundary {name,source,curves}=>json!({"type":"sketch","id":id,"name":name,"component":component,
                    "plane":out[*source]["plane"].clone(),"sketch":{"points":[{"id":"origin","pos":[0.,0.],"fixed":true}],"curves":[],"constraints":[],
                        "links":curves.iter().enumerate().map(|(i,c)|json!({"id":format!("b{i}"),"kind":"project","source":{"type":"sketch_curve","sketch":first+*source as u64,"curve":c}})).collect::<Vec<_>>()}}),
                Feature::CornerAnchor {name,anchor}=>{
                    let mut value=anchor.sketch(first);
                    for (key,v) in [("type",json!("sketch")),("id",json!(id)),("name",json!(name)),("component",json!(component))]{value[key]=v;}
                    value
                },
                Feature::CornerTool {name,anchors,radius,value:r}=>{
                    let points=vec![json!({"id":"origin","pos":[0.,0.],"fixed":true})].into_iter().chain(
                        [[-1.,-1.],[1.,-1.],[1.,1.],[-1.,1.]].iter().enumerate().map(|(i,p)|json!({"id":format!("p{}",i+1),
                            "pos":[p[0]*r,p[1]*r],"fixed":true,"exprs":{"x":format!("{} * ({radius})",p[0]),"y":format!("{} * ({radius})",p[1])}}))).collect::<Vec<_>>();
                    json!({"type":"sketch","id":id,"name":name,"component":component,
                        "plane":{"type":"three_points","a":{"type":"sketch_point","sketch":first+anchors[0] as u64,"point":"p1"},
                            "b":{"type":"sketch_point","sketch":first+anchors[1] as u64,"point":"p1"},"c":{"type":"sketch_point","sketch":first+anchors[2] as u64,"point":"p1"}},
                        "sketch":{"points":points,"curves":(0..4).map(|i|json!({"id":format!("l{i}"),"type":"line","a":i+1,"b":(i+1)%4+1,"construction":false})).collect::<Vec<_>>(),"constraints":[]}})
                },
                Feature::CornerTrim {name,sketch,body,positive}=>json!({"type":"extrude","id":id,"name":name,"component":component,
                    "sketch":first+*sketch as u64,"profiles":{"type":"points","points":[[0.,0.]]},"operation":"cut","targets":[format!("Fusion_{component}_{body}")],
                    "extent":{"distance":"1 mm","convention":"total_distance","through_all":true,"direction":if *positive {"positive"}else{"negative"}}}),
                Feature::Sketch { name, plane, sketch } => json!({
                    "type": "sketch", "id": id, "name": name,
                    "plane": if let Some(parent) = self.sketch_planes.get(&k) {
                        json!({"type":"construction", "feature":first + *parent as u64})
                    } else { match plane {
                        None => json!({ "type": "origin", "name": "XY" }),
                        Some([o, x, y]) => json!({ "type": "custom", "plane": { "origin": o, "x_dir": x, "y_dir": y } }),
                    } },
                    "sketch": sketch, "component": component,
                }),
                Feature::FaceProfile {name,selection,face_name,at,names_first}=>{
                    let face_name=edge_binding::relocate(face_name,*names_first,first);
                    json!({"type":"sketch","id":id,"name":name,"component":component,
                        "plane":{"type":"face","plane":{"origin":selection.plane[0],"x_dir":selection.plane[1],"y_dir":selection.plane[2]},
                            "at":at,"name":face_name},
                        "sketch":{"points":[{"id":"origin","pos":[0.,0.],"fixed":true}],"curves":[],"constraints":[],
                            "links":[{"id":"j1","kind":"project","source":{"type":"face","body":format!("Fusion_{component}_{}",selection.body),"at":at},
                                "face_name":face_name}]}})
                },
                Feature::Extrude { name, sketch, points, distance, positive, symmetric, operation } => {
                    let mut value=json!({
                    "type": "extrude", "id": id, "name": name, "sketch": first + *sketch as u64,
                    "profiles":if matches!(self.features.get(*sketch),Some(Feature::SketchBoundary {..})) {json!({"type":"all"})}
                    else if matches!(self.features.get(*sketch),Some(Feature::FaceProfile {..})) {
                        json!({"type":"linked_faces","links":["j1"]})
                    }else{self.extrude_profiles.get(&k).cloned().unwrap_or_else(||json!({ "type": "points", "points": points }))},
                    "extent": { "distance": distance, "convention": "total_distance",
                                "direction": if *symmetric { "symmetric" } else if *positive { "positive" } else { "negative" } },
                    "operation": operation, "component": component,
                    });
                    if let Some(Feature::FaceProfile {selection,..})=self.features.get(*sketch) {
                        if *operation!="new_body" {value["targets"]=json!([format!("Fusion_{component}_{}",selection.body)]);}
                    }
                    if let Some(end)=self.extrude_ends.get(&k) {
                        value["extent"]["to"]=json!(end.at);
                        value["face_names"]=json!([edge_binding::relocate(&end.face_name,end.names_first,first)]);
                        value["extent"]["to_offset"]=json!(end.offset);
                    }
                    value
                },
                Feature::Chamfer { name, edges, distance,two_distances,edge_names,names_first,.. } => {
                    let mut value=json!({
                    "type": "chamfer", "id": id, "name": name, "component": component,
                    "edges": edges, "distance": distance, "tangent_chain": false,
                    "edge_names":edge_names.iter().map(|name|edge_binding::relocate(name,*names_first,first)).collect::<Vec<_>>(),
                });
                    if let Some(two)=two_distances {
                        value["distance2"]=json!(two.distance);value["flip"]=json!(two.flip);
                        value["tangent_chain"]=json!(two.tangent_chain);
                    }
                    value
                },
                Feature::Fillet {name,groups,edges,edge_names,edge_radii,names_first}=>json!({
                    "type":"fillet","id":id,"name":name,"component":component,"edges":edges,
                    "radius":groups.first().map(|g|g.0.as_str()).unwrap_or("0 mm"),
                    "edge_radii":edge_radii,"tangent_chain":false,"fit":"exact","turn":"mitre",
                    "edge_names":edge_names.iter().map(|name|edge_binding::relocate(name,*names_first,first)).collect::<Vec<_>>(),
                }),
                Feature::RectangularPattern { name, features, bodies, axes } => json!({
                    "type": "pattern", "id": id, "name": name, "component": component,
                    "features": features.iter().map(|index| first + *index as u64).collect::<Vec<_>>(),
                    "bodies": bodies.iter().map(|body| format!("Fusion_{component}_{body}")).collect::<Vec<_>>(),
                    "join":false,
                    "pattern": {"type": "rectangular", "dir1": axes[0].direction, "dir2": axes[1].direction,
                        "count1": axes[0].count, "count2": axes[1].count,
                        "spacing1": axes[0].spacing(), "spacing2": axes[1].spacing(),
                        "distance1": "count_spacing", "distance2": "count_spacing"},
                }),
                Feature::WorkPlane { name, base: [origin,x,y], distance } => json!({
                    "type":"construction_plane", "id":id, "name":name, "component":component,
                    "plane":{"type":"offset", "base":{"type":"custom", "plane":{
                        "origin":origin, "x_dir":x, "y_dir":y}}, "distance":distance},
                }),
            });
            if let Some((&body,_)) = self.body_sources.iter().find(|(_,place)| **place == k) {
                out.last_mut().unwrap()["body_names"] = json!([format!("Fusion_{component}_{body}")]);
            }
            if let Some(face)=self.sketch_faces.get(&k) {
                let plane=out[k]["plane"]["plane"].clone();
                if !plane.is_null(){out[k]["plane"]=json!({"type":"face","plane":plane,"at":face.at,"name":edge_binding::relocate(&face.face_name,face.names_first,first)});}
            }
        }
        out
    }
}

/// The objects of a design's streams.
struct Design<'a> {
    version: u32,
    objects: HashMap<u64, &'a [u8]>,
    /// The first group of each object's class GUID and the class version.
    class: HashMap<u64, (&'a str, u32)>,
    ids: BTreeSet<u64>,
}

impl<'a> Design<'a> {
    fn new(meta: &'a Meta, bulk: &'a [u8]) -> Result<Self, String> {
        let objects = structure::objects(meta, bulk)?;
        let mut class = HashMap::with_capacity(objects.len());
        for c in &meta.classes {
            let group = c.guid.split('-').next().unwrap_or_default();
            for id in &c.objects {
                class.insert(*id, (group, c.version));
            }
        }
        let ids = objects.keys().copied().collect();
        Ok(Design {
            version: meta.version,
            objects,
            class,
            ids,
        })
    }

    fn group(&self, id: u64) -> &'a str {
        self.class.get(&id).map_or("", |c| c.0)
    }

    fn class_version(&self, id: u64) -> u32 {
        self.class.get(&id).map_or(0, |c| c.1)
    }

    fn bytes(&self, id: u64) -> &'a [u8] {
        self.objects.get(&id).copied().unwrap_or_default()
    }

    /// The objects of exactly the class `group`, by id.
    fn of(&self, group: &str) -> Vec<u64> {
        let mut out: Vec<u64> = self.class.iter().filter(|(_, c)| c.0 == group).map(|(id, _)| *id).collect();
        out.retain(|id| self.objects.contains_key(id));
        out.sort_unstable();
        out
    }

    /// The objects `id` holds a reference to, each once, in order.
    fn refs(&self, id: u64) -> Vec<u64> {
        let mut seen = BTreeSet::new();
        let found = structure::references_at(self.bytes(id), &self.ids, self.version);
        found.into_iter().map(|(to, _)| to).filter(|to| seen.insert(*to)).collect()
    }

    fn refs_of(&self, id: u64, group: &str) -> Vec<u64> {
        self.refs(id).into_iter().filter(|r| self.group(*r) == group).collect()
    }

    fn reference(&self, c: &mut Cursor) -> Option<Ref> {
        structure::reference(c, self.version)
    }

    fn owner(&self, id: u64) -> Option<u64> {
        structure::last_reference(self.bytes(id), self.version)?.id()
    }

    fn component_of(&self, mut id: u64) -> Option<u64> {
        let mut seen = BTreeSet::new();
        while seen.insert(id) {
            if self.group(id) == "E03784ED" {
                return Some(id);
            }
            id = self.owner(id)?;
        }
        None
    }
}

fn find(d: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let d = d.get(from..)?;
    d.windows(what.len()).position(|w| w == what).map(|p| p + from)
}

fn rfind(d: &[u8], what: &[u8]) -> Option<usize> {
    d.windows(what.len()).rposition(|w| w == what)
}

fn f64s<const N: usize>(c: &mut Cursor) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    for v in &mut out {
        *v = c.f64()?;
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// The features in order: the one list that holds any.
fn feature_list(design: &Design) -> Result<Vec<u64>, Refusal> {
    for id in design.of(FEATURES) {
        let d = design.bytes(id);
        let read = || -> Option<Vec<u64>> {
            let (_, p) = structure::header(d, id)?;
            let mut c = Cursor { d, p };
            c.take(2)?;
            design.reference(&mut c)?;
            let n = c.count(11)?;
            (0..n).map(|_| design.reference(&mut c)?.id()).collect()
        };
        match read() {
            None => return Err(refusal("feature-list", "", format!("the feature list (object {id}) is not read"))),
            Some(list) if list.is_empty() => {}
            Some(list) => return Ok(list),
        }
    }
    Err(refusal("no-features", "", "the design has no feature list that holds a feature".into()))
}

/// (the kind's name, its number, the user's name) of the feature `d`: the last text of
/// letters that a number and a text follow.
fn feature_name(d: &[u8]) -> Option<(String, u64, String)> {
    let mut best = None;
    for p in 19..d.len().saturating_sub(16) {
        let mut c = Cursor { d, p };
        let n = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
        if !(3..=40).contains(&n) {
            continue;
        }
        let Some(text) = c.s16() else { continue };
        if !text.chars().all(|c| c.is_alphabetic() || c == ' ') {
            continue;
        }
        let (Some(number), Some(user)) = (c.u64(), c.s16()) else {
            continue;
        };
        if number < 100000 {
            best = Some((text, number, user));
        }
    }
    best
}

/// The name a feature gets: the user's, else the kind's name with its number.
fn named(d: &[u8], kind: &str, place: usize) -> String {
    match feature_name(d) {
        Some((_, _, user)) if !user.trim().is_empty() => user,
        Some((kind, number, _)) => format!("{kind}{number}"),
        None => format!("{kind}{}", place + 1),
    }
}

/// A parameter as its object says it.
#[derive(Debug, Clone, PartialEq)]
struct Parameter {
    object: u64,
    name: String,
    expression: String,
    /// cm, or radians.
    value: f64,
    unit: String,
    role: String,
    /// The parameter item it belongs to; none: a user parameter.
    item: Option<u64>,
}

/// (bytes in front of the comment, bytes behind the expression, one more text) by the
/// class version.
fn parameter_layout(version: u32) -> Option<(usize, usize, bool)> {
    Some(match version {
        5 => (3, 5, false),
        6 => (7, 5, false),
        7 => (8, 9, true),
        8 => (8, 10, true),
        9 => (12, 10, true),
        10 => (12, 11, true),
        _ => return None,
    })
}

fn parameter(design: &Design, id: u64) -> Option<Parameter> {
    let d = design.bytes(id);
    let (lead, mid, extra) = parameter_layout(design.class_version(id))?;
    let (_, p) = structure::header(d, id)?;
    let mut c = Cursor { d, p };
    c.take(lead)?;
    c.s16()?;
    c.u32()?;
    let item = design.reference(&mut c)?.id();
    let expression = c.s16()?;
    c.take(mid)?;
    let role = c.s16()?;
    if extra {
        c.s16()?;
    }
    let unit = c.s16()?;
    let name = c.s16()?;
    let value = c.f64()?;
    c.take(1)?;
    design.reference(&mut c)?;
    (c.p == d.len() && !name.is_empty() && value.is_finite()).then_some(Parameter {
        object: id,
        name,
        expression,
        value,
        unit,
        role,
        item,
    })
}

/// A sketch curve in mm, run as the file runs it.
#[derive(Debug, Clone, PartialEq)]
struct Curve {
    object: u64,
    primary: Option<u64>,
    secondary: Option<u64>,
    piece: Piece,
}

fn attribute(d: &[u8], name: &[u8]) -> Option<u64> {
    let p = find(d, name, 0)?;
    let p = find(d, ATTRIBUTE, p)? + ATTRIBUTE.len();
    Some(u64::from_le_bytes(d.get(p..p + 8)?.try_into().ok()?))
}

/// Where an entity's fields start: behind its last attribute.
fn fields(d: &[u8]) -> Option<usize> {
    Some(rfind(d, ATTRIBUTE)? + ATTRIBUTE.len() + 8)
}

/// How far a length may be from zero and count as zero, in cm.
const FLAT: f64 = 1e-9;

/// A line or a circle of a sketch: `Ok(None)` when it has no length.
fn curve(design: &Design, id: u64) -> Result<Option<Curve>, String> {
    let d = design.bytes(id);
    let unread = || format!("object {id} is not read");
    let mut c = Cursor { d, p: fields(d).ok_or_else(unread)? };
    let piece = if design.group(id) == LINE {
        let v: [f64; 6] = f64s(&mut c).ok_or_else(unread)?;
        c.take(if design.class_version(id) >= 2 { 48 } else { 24 }).ok_or_else(unread)?;
        for _ in 0..2 {
            design.reference(&mut c).ok_or_else(unread)?;
        }
        if v[2].abs() > FLAT || v[5].abs() > FLAT {
            return Err(format!("the line {id} leaves the sketch's plane"));
        }
        let a = [v[0] * MM, v[1] * MM];
        Piece::Line(a, [a[0] + v[3] * MM, a[1] + v[4] * MM])
    } else {
        let v: [f64; 12] = f64s(&mut c).ok_or_else(unread)?;
        design.reference(&mut c).ok_or_else(unread)?;
        let flat = v[2].abs() <= FLAT && v[3].abs() <= FLAT && v[4].abs() <= FLAT && v[8].abs() <= FLAT;
        let unit = ((v[5].abs() - 1.0).abs() <= FLAT) && ((v[6] * v[6] + v[7] * v[7]).sqrt() - 1.0).abs() <= 1e-6;
        if !flat || !unit {
            return Err(format!("the circle {id} is not in the sketch's plane"));
        }
        let mut sweep = v[11] - v[10];
        if sweep <= 0.0 {
            sweep += TAU;
        }
        if !(sweep > 0.0 && sweep <= TAU + 1e-9) {
            return Err(format!("the angles of the arc {id} are not read"));
        }
        // counter-clockwise about its normal: clockwise in the sketch when that is -z
        let turn = v[5].signum();
        Piece::Arc {
            c: [v[0] * MM, v[1] * MM],
            r: v[9] * MM,
            from: v[7].atan2(v[6]) + turn * v[10],
            sweep: turn * sweep.min(TAU),
        }
    };
    let long = match piece {
        Piece::Line(a, b) => (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-7,
        Piece::Arc { r, sweep, .. } => r > 1e-7 && r * sweep.abs() > 1e-7,
        Piece::Free { .. } => false,
    };
    Ok(long.then(|| Curve {
        object: id,
        primary: attribute(d, b"crv_primary_id"),
        secondary: attribute(d, b"crv_secondary_id"),
        piece,
    }))
}

fn full(piece: &Piece) -> bool {
    matches!(piece, Piece::Arc { sweep, .. } if sweep.abs() >= TAU - 1e-9)
}

fn shape(piece: &Piece) -> Shape {
    match *piece {
        Piece::Line(a, b) => Shape::Segment(a, b),
        Piece::Arc { c, r, .. } if full(piece) => Shape::Circle(c, r),
        Piece::Arc { c, r, from, sweep } if sweep > 0.0 => Shape::Arc(c, r, from, from + sweep),
        Piece::Arc { c, r, from, sweep } => Shape::Arc(c, r, from + sweep, from),
        Piece::Free { ref c, .. } => Shape::Free(c.clone()),
    }
}

/// The sketch's tables for the curves: every point fixed where the file has it.
fn tables(curves: &[Curve]) -> Value {
    let mut points = vec![json!({ "id": "origin", "pos": [0.0, 0.0], "fixed": true })];
    let mut at: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    at.insert((0, 0), 0);
    let mut point = |p: V2| -> usize {
        let key = ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64);
        *at.entry(key).or_insert_with(|| {
            points.push(json!({ "id": format!("p{}", points.len()), "pos": [num(p[0]), num(p[1])], "fixed": true }));
            points.len() - 1
        })
    };
    let mut written = Vec::new();
    let (mut lines, mut circles, mut arcs) = (0, 0, 0);
    for curve in curves {
        let piece = &curve.piece;
        written.push(match *piece {
            Piece::Line(a, b) => {
                lines += 1;
                json!({ "type": "line", "a": point(a), "b": point(b), "id": format!("l{lines}"), "construction": false })
            }
            Piece::Arc { c, r, .. } if full(piece) => {
                circles += 1;
                json!({ "type": "circle", "c": point(c), "r": num(r), "id": format!("c{circles}"), "construction": false })
            }
            Piece::Arc { c, sweep, .. } => {
                arcs += 1;
                let (start, end) = (point(piece.at(0.0)), point(piece.at(1.0)));
                // stored counter-clockwise; `reversed` keeps start and end as drawn
                match sweep > 0.0 {
                    true => json!({ "type": "arc", "c": point(c), "a": start, "b": end, "id": format!("a{arcs}"), "construction": false }),
                    false => json!({ "type": "arc", "c": point(c), "a": end, "b": start, "reversed": true, "id": format!("a{arcs}"), "construction": false }),
                }
            }
            Piece::Free { .. } => continue,
        });
    }
    json!({ "points": points, "curves": written, "constraints": [] })
}

/// The 16 numbers of a sketch feature's placement, by rows; none stored: the identity.
fn placement(design: &Design, feature: u64) -> Option<[f64; 16]> {
    for id in design.refs_of(feature, PLACEMENT) {
        let d = design.bytes(id);
        for p in 19..d.len().saturating_sub(128).min(90) {
            let Some(m) = f64s::<16>(&mut Cursor { d, p }) else { continue };
            let column = |a: usize, b: usize| (0..3).map(|k| m[4 * k + a] * m[4 * k + b]).sum::<f64>();
            let orthonormal = (0..3).all(|a| (0..3).all(|b| (column(a, b) - f64::from(a == b)).abs() < 1e-9));
            if m[12..] == [0.0, 0.0, 0.0, 1.0] && orthonormal {
                return Some(m);
            }
        }
    }
    None
}

/// Current sketch coordinates, which may differ from its creation placement.
fn current_frame(design: &Design, sketch: u64) -> Result<Option<[f64; 16]>, String> {
    let frames = design.refs_of(sketch, CURRENT_FRAME);
    match frames.as_slice() {
        [] => Ok(None),
        [id] if design.class_version(*id) == 0 => {
            read_current_frame(design.bytes(*id), *id, design.version)
                .map(Some).ok_or_else(|| "current sketch frame is malformed".into())
        }
        _ => Err("current sketch frame is ambiguous or its version is unsupported".into()),
    }
}

fn selected_entity(design: &Design<'_>, selection: u64) -> Option<u64> {
    if design.group(selection) != "5A1BF548" || design.class_version(selection) != 1 {return None;}
    let recipe = match design.refs_of(selection,"90055C05").as_slice() {[id] => *id, _ => return None};
    if design.class_version(recipe) != 0 {return None;}
    let d = design.bytes(recipe); let (_,p) = structure::header(d,recipe)?;
    let mut c = Cursor {d,p};
    if c.take(2)? != [0,0] {return None;}
    let id = c.u64()?;
    (c.p == d.len() && design.objects.contains_key(&id)).then_some(id)
}

fn plane_frame(values: [f64;9]) -> Option<[V3;3]> {
    let frame = [[values[0]*MM,values[1]*MM,values[2]*MM],
        [values[3],values[4],values[5]],[values[6],values[7],values[8]]];
    let dot = |a:V3,b:V3| (0..3).map(|i| a[i]*b[i]).sum::<f64>();
    (values.iter().all(|v| v.is_finite()) && (dot(frame[1],frame[1])-1.).abs()<1e-9
        && (dot(frame[2],frame[2])-1.).abs()<1e-9 && dot(frame[1],frame[2]).abs()<1e-9).then_some(frame)
}

struct OffsetPlane {geometry:u64, base:[V3;3], current:[V3;3], item:u64}

fn offset_plane(design:&Design<'_>, feature:u64) -> Option<OffsetPlane> {
    if design.class_version(feature) != 2 {return None;}
    let d = design.bytes(feature); let (_,p) = structure::header(d,feature)?;
    let mut c = Cursor {d,p};
    if c.u8()? != 0 {return None;}
    match c.u8()? {0 => {}, 1 => {if c.take(4)? != [0;4] {return None;}}, _ => return None}
    if c.u8()? != 1 || c.u32()? != 0 || c.u8()? != 1 {return None;}
    let geometry = local_reference(design,&mut c)??;
    let placed = local_reference(design,&mut c)??;
    if design.group(geometry) != "8D424E29" || design.refs_of(geometry,WORK_PLANE) != [feature]
        || design.refs_of(feature,PLACEMENT) != [placed] || design.refs_of(placed,WORK_PLANE) != [feature]
        || !design.refs_of(feature,FACES_PROFILE).is_empty() {return None;}
    let selection = match design.refs_of(feature,"5A1BF548").as_slice() {[id] => *id, _ => return None};
    if design.component_of(selection) != design.component_of(feature) {return None;}
    let base_entity = selected_entity(design,selection)?;
    // A frame picked from an origin datum, not a frozen face or another offset plane.
    if design.group(base_entity) != "8D424E29"
        || design.group(design.owner(base_entity)?) != "2972A3B8" {return None;}
    let frame = match design.refs_of(selection,"CC54ECAD").as_slice() {[id] => *id, _ => return None};
    if design.class_version(frame) != 0 {return None;}
    let d = design.bytes(frame); let (_,p) = structure::header(d,frame)?;
    let mut c = Cursor {d,p}; if c.take(3)? != [0;3] {return None;}
    let base = plane_frame(f64s::<9>(&mut c)?)?;
    let m = placement(design,feature)?;
    let current = [[m[3]*MM,m[7]*MM,m[11]*MM],[m[0],m[4],m[8]],[m[1],m[5],m[9]]];
    if (1..3).any(|axis| (0..3).any(|i| (current[axis][i]-base[axis][i]).abs()>1e-9)) {return None;}
    let item = match design.refs_of(feature,ITEM).as_slice() {[id] => *id, _ => return None};
    if design.refs_of(item,WORK_PLANE) != [feature] {return None;}
    Some(OffsetPlane {geometry,base,current,item})
}

/// Re-express fixed curves on their source construction plane; keep source identities.
fn rebase_curves(curves:&mut [Curve], from:[V3;3], to:[V3;3]) -> Option<()> {
    let dot = |a:V3,b:V3| (0..3).map(|i| a[i]*b[i]).sum::<f64>();
    let delta = std::array::from_fn(|i| from[0][i]-to[0][i]);
    let normal = cross(to[1],to[2]);
    if dot(delta,normal).abs()>1e-6 || dot(from[1],normal).abs()>1e-9 || dot(from[2],normal).abs()>1e-9 {return None;}
    let axes = [[dot(from[1],to[1]),dot(from[2],to[1])], [dot(from[1],to[2]),dot(from[2],to[2])]];
    let shift = [dot(delta,to[1]),dot(delta,to[2])];
    let det = axes[0][0]*axes[1][1]-axes[0][1]*axes[1][0];
    if (det.abs()-1.).abs()>1e-9 {return None;}
    let point = |p:V2| std::array::from_fn(|i| shift[i]+axes[i][0]*p[0]+axes[i][1]*p[1]);
    for curve in curves {
        curve.piece = match &curve.piece {
            Piece::Line(a,b) => Piece::Line(point(*a),point(*b)),
            Piece::Arc {c,r,from,sweep} => {
                let start = point([c[0]+r*from.cos(),c[1]+r*from.sin()]);
                let c = point(*c);
                Piece::Arc {c,r:*r,from:(start[1]-c[1]).atan2(start[0]-c[0]),sweep:sweep*det.signum()}
            },
            Piece::Free {..} => return None,
        };
    }
    Some(())
}

fn read_current_frame(d: &[u8], id: u64, version: u32) -> Option<[f64; 16]> {
    let (_, at) = structure::header(d, id)?;
    let mut c = Cursor { d, p: at };
    if c.take(2)? != [0, 0] { return None; }
    let m = match c.u8()? {
        1 => [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.],
        0 => f64s::<16>(&mut c)?,
        _ => return None,
    };
    let dot = |a: usize, b: usize| (0..3).map(|k| m[4*k+a]*m[4*k+b]).sum::<f64>();
    if !m.iter().all(|v| v.is_finite()) || m[12..] != [0.,0.,0.,1.]
        || !(0..3).all(|a| (0..3).all(|b| (dot(a,b)-f64::from(a==b)).abs()<1e-9)) {
        return None;
    }
    if c.u8()? != 0 { return None; }
    structure::reference(&mut c, version)?.id()?;
    (c.p == d.len()).then_some(m)
}

/// Do not resolve an external reference by its coincidentally equal local id.
fn local_reference(design: &Design<'_>, c: &mut Cursor<'_>) -> Option<Option<u64>> {
    match design.reference(c)? {
        Ref::Null => Some(None),
        Ref::Here(id) => Some(Some(id)),
        Ref::Other { .. } => None,
    }
}

struct ChamferInput {
    item: u64,
    second: Option<u64>,
    mode: u32,
    flipped: bool,
    chain: bool,
    edges: Option<u64>,
    faces: Option<u64>,
}

fn chamfer_input(design: &Design<'_>, id: u64, feature: u64) -> Option<ChamferInput> {
    if design.group(id) != CHAMFER_SET || design.class_version(id) != 2 { return None; }
    let d = design.bytes(id);
    let (_, p) = structure::header(d, id)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0,0] {return None;}
    let chain=match c.u8()? {0=>false,1=>true,_=>return None};
    let flipped=match c.u8()? {0=>false,1=>true,_=>return None};
    if c.u8()?!=0 {return None;}
    let item = local_reference(design, &mut c)??;
    let second = local_reference(design, &mut c)?;
    let mode = c.u32()?;
    let edges = local_reference(design, &mut c)?;
    let faces = local_reference(design, &mut c)?;
    if design.group(item) != ITEM || second.is_some_and(|id| design.group(id) != ITEM)
        || edges.is_some_and(|id| design.group(id) != PROFILE)
        || faces.is_some_and(|id| design.group(id) != PROFILE) || c.u8()? != 0 {
        return None;
    }
    c.u32()?; // set number
    if c.take(3)? != [1, 0, 0] { return None; }
    let state = local_reference(design, &mut c)??;
    if design.group(state) != "6CCF41D5" || c.u8()? != 0
        || local_reference(design, &mut c)?? != feature { return None; }
    let (_, end) = structure::header(&d[c.p..], id)?;
    c.take(end)?;
    let owner = local_reference(design, &mut c)??;
    (c.p == d.len() && design.group(owner) == "3A6D1E62")
        .then_some(ChamferInput { item, second, mode, flipped,chain,edges, faces })
}

fn chamfer_inputs(design: &Design<'_>, feature: u64) -> Option<Vec<ChamferInput>> {
    if design.class_version(feature) != 2 { return None; }
    let d = design.bytes(feature);
    let mut blocks = Vec::new();
    for (id, at) in structure::references_at(d, &design.ids, design.version) {
        if design.group(id) != CHAMFER_SET || at < 4 { continue; }
        let block = || -> Option<Vec<ChamferInput>> {
            let mut c = Cursor { d, p: at - 4 };
            let count = c.count(11)?;
            if count == 0 { return None; }
            let mut inputs = Vec::new();
            let mut ids = BTreeSet::new();
            for _ in 0..count {
                let id = local_reference(design, &mut c)??;
                if !ids.insert(id) { return None; }
                inputs.push(chamfer_input(design, id, feature)?);
            }
            if c.count(11)? != count { return None; }
            for input in &inputs {
                let profile = local_reference(design, &mut c)??;
                if !matches!((input.edges, input.faces), (Some(id), None) | (None, Some(id)) if id == profile) {
                    return None;
                }
            }
            Some(inputs)
        };
        if let Some(block) = block() { blocks.push(block); }
    }
    if blocks.len() == 1 { blocks.pop() } else { None }
}

struct FilletInput {profile:u64,radius:u64,weight:u64}

fn fillet_inputs(design:&Design<'_>,feature:u64)->Option<Vec<FilletInput>> {
    if design.group(feature)!=FILLET || design.class_version(feature)!=2{return None;}
    let d=design.bytes(feature);let (_,p)=structure::header(d,feature)?;let mut c=Cursor {d,p};
    if c.u8()?!=0{return None;}
    match c.u8()? {0=>{},1=>{if c.take(4)?!=[0;4]{return None;}},_=>return None}
    let count=c.count(11)?;if count==0{return None;}
    let mut inputs=Vec::new();let mut seen=BTreeSet::new();
    for index in 0..count {
        let id=local_reference(design,&mut c)??;
        if !seen.insert(id) || design.group(id)!=FILLET_SET || design.class_version(id)!=10{return None;}
        let d=design.bytes(id);let (_,p)=structure::header(d,id)?;let mut set=Cursor {d,p};
        if set.take(10)?!=[0,0,0,0,1,0,0,1,0,0]{return None;}
        let profile=local_reference(design,&mut set)??;
        if design.group(profile)!=PROFILE || design.refs_of(profile,FILLET)!=[feature]
            || design.component_of(profile)!=design.component_of(feature) || set.take(23)?!=[0;23]{return None;}
        let radius=local_reference(design,&mut set)??;
        if design.group(radius)!=ITEM || set.u32()?!=0 || set.u32()? as usize!=index{return None;}
        let weight=local_reference(design,&mut set)??;
        if design.group(weight)!=ITEM || set.u32()?!=0 || set.p!=d.len(){return None;}
        inputs.push(FilletInput {profile,radius,weight});
    }
    if c.take(15)?!=[0,0,0,0,1,1,0,0,0,0,0,0,0,0,0] || c.count(11)?!=count{return None;}
    for input in &inputs {if local_reference(design,&mut c)??!=input.profile{return None;}}
    Some(inputs)
}

/// The half parameter of an explicitly selected tracked line/circular arc, in mm.
/// Geometry is read from the F3D selection, never inferred from a body's measurements.
fn tracked_edge_pick(design: &Design<'_>, id: u64) -> Option<V3> {
    if design.class_version(id) != 0 { return None; }
    let d = design.bytes(id);
    let (_, p) = structure::header(d, id)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0, 0] { return None; }
    let point = match design.group(id) {
        TRACKED_LINE => {
            let v = f64s::<6>(&mut c)?;
            if !v.iter().all(|x| x.is_finite()) || v[3..].iter().map(|x| x*x).sum::<f64>() < 1e-20 { return None; }
            std::array::from_fn(|k| (v[k] + v[k+3] / 2.0) * MM)
        },
        TRACKED_CIRCLE => {
            let v = f64s::<12>(&mut c)?;
            let n = [v[3], v[4], v[5]];
            let u = [v[6], v[7], v[8]];
            let dot = |a: V3, b: V3| (0..3).map(|k| a[k]*b[k]).sum::<f64>();
            let sweep = v[11] - v[10];
            if !v.iter().all(|x| x.is_finite()) || v[9] <= 0.0 || sweep <= 0.0 || sweep > TAU + 1e-8
                || (dot(n,n)-1.0).abs() > 1e-8 || (dot(u,u)-1.0).abs() > 1e-8 || dot(n,u).abs() > 1e-8 { return None; }
            let w = cross(n, u);
            let angle = (v[10] + v[11]) / 2.0;
            std::array::from_fn(|k| (v[k] + v[9] * (angle.cos()*u[k] + angle.sin()*w[k])) * MM)
        },
        _ => return None,
    };
    if c.u8()? != 0 { return None; }
    design.reference(&mut c)?;
    if c.take(2)? != [0, 1] { return None; }
    design.reference(&mut c)?;
    (c.p == d.len()).then_some(point.map(num))
}

fn tracked_edge_geometry(design:&Design<'_>,id:u64)->Option<EdgeGeometry> {
    tracked_edge_pick(design,id)?; // validates the entire record and its tail
    let d=design.bytes(id);let (_,p)=structure::header(d,id)?;let mut c=Cursor {d,p:p+2};
    match design.group(id) {
        TRACKED_LINE=>{let v=f64s::<6>(&mut c)?;Some(EdgeGeometry::Line {
            a:std::array::from_fn(|i|v[i]*MM),b:std::array::from_fn(|i|(v[i]+v[i+3])*MM)})},
        TRACKED_CIRCLE=>{let v=f64s::<12>(&mut c)?;Some(EdgeGeometry::Circle {
            center:[v[0]*MM,v[1]*MM,v[2]*MM],normal:[v[3],v[4],v[5]],x:[v[6],v[7],v[8]],radius:v[9]*MM,from:v[10],sweep:v[11]-v[10]})},
        _=>None,
    }
}

fn chamfer_edges(design: &Design<'_>, profile: u64, feature: u64, faces: bool,
    inputs: Option<&RefCell<Inputs<'_>>>) -> Option<(Vec<V3>,Vec<EdgeSelection>)> {
    let kind=design.group(feature);
    if ![CHAMFER,FILLET].contains(&kind){return None;}
    let component = design.component_of(feature)?;
    if design.refs_of(profile, kind) != [feature] { return None; }
    let d = design.bytes(profile);
    let (_, p) = structure::header(d, profile)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0, 0] { return None; }
    let count = c.count(11)?;
    if count == 0 { return None; }
    let mut out = Vec::new();
    let mut selections=Vec::new();
    for _ in 0..count {
        let selection = local_reference(design, &mut c)??;
        if design.group(selection) != FACES_PROFILE || design.class_version(selection) != 3
            || design.component_of(selection) != Some(component)
            || design.refs_of(selection, kind) != [feature] { return None; }
        let d = design.bytes(selection);
        let (_, p) = structure::header(d, selection)?;
        let mut selected = Cursor { d, p };
        if selected.take(4)? != [0, 0, 0, 0] { return None; }
        let recipe = local_reference(design, &mut selected)??;
        if design.group(recipe) != "7ACC2A03" || selected.u32()? != 1 { return None; }
        selected.s16()?; selected.s16()?;
        if selected.u32()? != 2 || selected.u32()? != 1 || selected.u32()? != 1 { return None; }
        let geometry = local_reference(design, &mut selected)??;
        if selected.u32()? != 1 { return None; }
        let body = local_reference(design, &mut selected)??;
        if design.group(body) != "D26351F0" || design.component_of(body) != Some(component)
            || selected.u32()? != if faces { 16 } else { 8 } { return None; }
        let (body,_)=body_source(design,body)?;
        if !faces {
            if let Some(edge_geometry) = tracked_edge_geometry(design,geometry) {
                out.push(tracked_edge_pick(design,geometry)?);
                selections.push(EdgeSelection {body,geometry:edge_geometry});continue;
            }
        }
        let source = inputs?.borrow_mut().selection(component, selection).ok()?;
        match source {
            autodesk_core::brep::TrackedSelection::Edge {start,end,middle,curve} if !faces => {
                selections.push(EdgeSelection {body,geometry:EdgeGeometry::of_curve(&curve,start,end,middle)?});out.push(middle);
            },
            autodesk_core::brep::TrackedSelection::Face(solid) if faces => {
                if solid.faces.len() != 1 { return None; }
                let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
                for loop_ in &solid.faces[0].loops {
                    match loop_ {
                        autodesk_core::brep::Loop::Edges(edges) => {
                            for &(edge, _) in edges { *uses.entry(edge).or_default() += 1; }
                        },
                        _ => return None,
                    }
                }
                let boundary: Vec<_> = uses.iter().filter_map(|(&edge, &count)| (count == 1).then_some(edge)).collect();
                if boundary.is_empty() { return None; }
                for edge in boundary {
                    let e=solid.edges.get(edge)?;let middle=solid.inner.get(edge)?[1];
                    selections.push(EdgeSelection {body,geometry:EdgeGeometry::of_curve(solid.curves.get(e.curve)?,
                        *solid.points.get(e.start)?,*solid.points.get(e.end)?,middle)?});out.push(middle);
                }
            },
            _ => return None,
        }
    }
    Some((out,selections))
}

struct RectangularInput {
    quantities: [u64;2],
    distances: [u64;2],
    directions: [V3;2],
    total_extent: bool,
    features: Vec<u64>,
    bodies: Vec<u64>,
    elements: usize,
}

fn body_source(design:&Design<'_>, record:u64) -> Option<(u64,u64)> {
    if design.group(record) != "D26351F0" || design.class_version(record) != 2 {return None;}
    let d = design.bytes(record); let (_,p) = structure::header(d,record)?;
    let mut c = Cursor {d,p}; if c.take(2)? != [0,0] {return None;}
    if c.s16()?.len() != 36 || c.take(2)? != [0,1] {return None;}
    let body = local_reference(design,&mut c)??;
    let creator = local_reference(design,&mut c)??;
    let (_,n) = structure::header(&d[c.p..],record)?; c.take(n)?;
    let owner = local_reference(design,&mut c)??;
    (c.p == d.len() && design.group(owner) == "C3423E04" && design.group(body) == "D3937028")
        .then_some((body,creator))
}

fn face_recipe(design:&Design<'_>,recipe:u64)->Option<Vec<autodesk_core::brep::FusionFaceName>> {
    if design.group(recipe)!="7ACC2A03" || design.class_version(recipe)!=3{return None;}
    let d=design.bytes(recipe);let (_,p)=structure::header(d,recipe)?;let mut c=Cursor {d,p};
    if c.take(2)?!=[0,0] || c.u32()?!=1 || c.u32()?!=3{return None;}
    let mut groups=Vec::new();
    for _ in 0..c.count(4)? {
        let mut aliases=Vec::new();
        for _ in 0..c.count(16)? {
            let key=c.s8()?;if key.is_empty() || c.u32()?!=0{return None;}
            let count=c.count(4)?;if count==0{return None;}
            let mut makers=Vec::new();for _ in 0..count {makers.push(c.u32()?);}
            aliases.push(autodesk_core::brep::FusionFaceName {key,makers,instance:c.u32()?});
        }
        if aliases.is_empty(){return None;}
        groups.push(aliases);
    }
    if c.u32()?!=0 || !["bounded_face_recipe_data","face_recipe_data"].contains(&c.s8()?.as_str()) {return None;}
    let root=c.u32()? as usize;if c.u32()?!=u32::MAX{return None;}
    groups.get(root).cloned()
}

fn face_selection_input(design:&Design<'_>,selection:u64,feature:u64,flags:u32)->Option<(u64,u64)> {
    let owner=design.group(feature);
    if ![EXTRUDE,SKETCH_FEATURE].contains(&owner) || design.class_version(selection)!=3 || design.refs_of(selection,owner)!=[feature]
        || design.component_of(selection)!=design.component_of(feature) {return None;}
    let d=design.bytes(selection);let (_,p)=structure::header(d,selection)?;let mut c=Cursor {d,p};
    if c.take(4)?!=[0;4] {return None;}
    let recipe=local_reference(design,&mut c)??;
    if c.u32()?!=1 || c.s16()?.len()!=36 || c.s16()?.len()!=36
        || c.u32()?!=2 || c.u32()?!=1 || c.u32()?!=1 {return None;}
    local_reference(design,&mut c)??; // explicit geometry/naming-query object
    if c.u32()?!=1{return None;}
    let record=local_reference(design,&mut c)??;
    if c.u32()?!=flags || design.component_of(record)!=design.component_of(feature){return None;}
    let (body,_)=body_source(design,record)?;Some((recipe,body))
}

fn selected_face(design:&Design<'_>,feature:u64,selection:u64,flags:u32,inputs:Option<&RefCell<Inputs<'_>>>)->Result<FaceSelection,String> {
    let (recipe,body)=face_selection_input(design,selection,feature,flags).ok_or("face selection geometry and body ownership are not read")?;
    let component=design.component_of(feature).ok_or("face profile component missing")?;
    let mut input=inputs.ok_or("face profile requires source history blobs")?.borrow_mut();
    let face=match input.selection(component,selection) {
        Ok(autodesk_core::brep::TrackedSelection::Face(face))=>face,
        Err(why) if why=="Fusion input selection marker missing"=>
            input.named_face(component,body,&face_recipe(design,recipe).ok_or("bounded face naming recipe is not read")?)?,
        Err(why)=>return Err(why),
        Ok(_)=>return Err("face profile marker does not select a face".into()),
    };
    FaceSelection::of_face(body,&face).ok_or("selected face is not an exact planar face with analytic boundaries".into())
}

fn face_profile(design:&Design<'_>,feature:u64,skip:Option<u64>,inputs:Option<&RefCell<Inputs<'_>>>)->Result<Option<FaceSelection>,String> {
    let mut selections=Vec::new();
    for profile in design.refs_of(feature,PROFILE) {
        if Some(profile)==skip{continue;}
        let faces=design.refs_of(profile,FACES_PROFILE);
        if faces.is_empty(){continue;}
        if design.class_version(profile)!=1 || design.refs_of(profile,EXTRUDE)!=[feature] {return Err("face profile ownership or version is not read".into());}
        let d=design.bytes(profile);let (_,p)=structure::header(d,profile).ok_or("face profile header is malformed")?;
        let mut c=Cursor {d,p};if c.take(2)!=Some(&[0,0][..]) {return Err("face profile layout is not read".into());}
        let count=c.count(11).ok_or("face profile selection list is malformed")?;
        if count!=1 {return Err("only one whole planar face per extrude profile is decoded".into());}
        let selection=local_reference(design,&mut c).flatten().ok_or("face selection is not local")?;
        if faces!=[selection]{return Err("mixed or ambiguous face profile selections".into());}
        selections.push(selection);
    }
    let selection=match selections.as_slice() {[]=>return Ok(None),[id]=>*id,_=>return Err("several face profile inputs are not read".into())};
    if design.refs_of(feature,PROFILE).iter().any(|&p|!design.refs_of(p,SELECTION).is_empty()) {
        return Err("mixed sketch and face profile inputs are not read".into());
    }
    Ok(Some(selected_face(design,feature,selection,65,inputs)?))
}

fn to_face_profile(design:&Design<'_>,feature:u64,inputs:Option<&RefCell<Inputs<'_>>>)->Result<(u64,FaceSelection),String> {
    let mut found=Vec::new();
    for profile in design.refs_of(feature,PROFILE) {
        let faces=design.refs_of(profile,FACES_PROFILE);
        let [selection]=faces.as_slice()else{continue};
        if face_selection_input(design,*selection,feature,17).is_none(){continue;}
        if design.class_version(profile)!=1 || design.refs_of(profile,EXTRUDE)!=[feature] {
            return Err("To Object profile ownership or version is not read".into());
        }
        let d=design.bytes(profile);let (_,p)=structure::header(d,profile).ok_or("To Object profile header is malformed")?;
        let mut c=Cursor {d,p};
        if c.take(2)!=Some(&[0,0][..]) || c.count(11)!=Some(1) || local_reference(design,&mut c).flatten()!=Some(*selection) {
            return Err("To Object selects more than one face or an unread profile layout".into());
        }
        found.push((profile,selected_face(design,feature,*selection,17,inputs)?));
    }
    match found.len(){1=>Ok(found.remove(0)),_=>Err("To Object has no unique decoded planar target face in this component".into())}
}

fn pattern_body(design:&Design<'_>, selection:u64, feature:u64) -> Option<u64> {
    if design.group(selection) != "9716F783" || design.class_version(selection) != 1
        || design.refs_of(selection,RECTANGULAR) != [feature]
        || design.component_of(selection) != design.component_of(feature) {return None;}
    let d = design.bytes(selection); let (_,p) = structure::header(d,selection)?;
    let mut c = Cursor {d,p}; if c.take(2)? != [0,0] {return None;}
    let count = c.count(12)?; c.take(count.checked_mul(12)?)?;
    let recipe = local_reference(design,&mut c)??;
    if design.group(recipe) != "7ACC2A03" || c.u32()? != 1 {return None;}
    if c.s16()?.len() != 36 || c.s16()?.len() != 36 {return None;}
    if c.u32()? != 2 || c.u32()? != 1 || c.u32()? != 0 || c.u32()? != 1 {return None;}
    let record = local_reference(design,&mut c)??;
    if c.u32()? != 8 || design.component_of(record) != design.component_of(feature) {return None;}
    Some(record)
}

fn pattern_direction(design: &Design<'_>, id: u64, feature: u64) -> Option<V3> {
    if design.group(id) != PATTERN_DIRECTION || design.class_version(id) != 2
        || design.refs_of(id, RECTANGULAR) != [feature] { return None; }
    let d = design.bytes(id);
    let (_, p) = structure::header(d, id)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0,0] || !matches!(c.u32()?,8 | 16) { return None; }
    let v = f64s::<6>(&mut c)?;
    if !v.iter().all(|x| x.is_finite()) { return None; }
    let length = v[3..].iter().map(|x| x*x).sum::<f64>().sqrt();
    (length > 1e-10).then(|| [v[3]/length,v[4]/length,v[5]/length].map(num))
}

fn rectangular_input(design: &Design<'_>, feature: u64) -> Option<RectangularInput> {
    if design.class_version(feature) != 0 { return None; }
    let data = match design.refs_of(feature, PATTERN_DATA).as_slice() { [id] => *id, _ => return None };
    if design.class_version(data) != 3 { return None; }
    let profile = match design.refs_of(feature, PROFILE).as_slice() { [id] => *id, _ => return None };
    let d = design.bytes(data);
    let (_, p) = structure::header(d, data)?;
    let mut c = Cursor { d, p };
    if c.u8()? != 1 || c.u32()? != 2 { return None; }
    let q0 = local_reference(design,&mut c)??;
    if c.u32()? != 0 { return None; }
    let q1 = local_reference(design,&mut c)??;
    if c.take(9)? != [0;9] || c.u32()? != u32::MAX || c.take(24)? != [0;24] { return None; }
    let d0 = local_reference(design,&mut c)??;
    let d1 = local_reference(design,&mut c)??;
    if c.take(2)? != [0,0] || local_reference(design,&mut c)?? != q1 { return None; }
    if [q0,q1].iter().any(|&id| design.group(id) != "A085449A")
        || [d0,d1].iter().any(|&id| design.group(id) != ITEM) { return None; }
    let dir0 = pattern_direction(design,local_reference(design,&mut c)??,feature)?;
    let dir1 = match local_reference(design,&mut c)? {
        Some(id) => pattern_direction(design,id,feature)?,
        None if dir0[0].hypot(dir0[1]) > 1e-9 => {
            let length = dir0[0].hypot(dir0[1]);
            [-dir0[1]/length,dir0[0]/length,0.].map(num)
        },
        None => return None,
    };
    for _ in 0..c.count(11)? {
        let body = local_reference(design,&mut c)??;
        if design.group(body) != "D26351F0" || design.component_of(body) != design.component_of(feature) { return None; }
    }
    if c.u32()? != 0 || c.u32()? != 0 || c.u32()? != 2 {return None;}
    let entity_kind = c.u32()?;
    if !matches!(entity_kind,1|2) || c.u32()? != u32::MAX { return None; }
    let total_extent = match c.u8()? { 0 => false, 1 => true, _ => return None };
    let map = c.count(16)?; c.take(map.checked_mul(16)?)?;
    let elements = c.count(11)?;
    for _ in 0..elements {
        let element = local_reference(design,&mut c)??;
        if design.group(element) != "AD719C1A" || design.class_version(element) != 0 { return None; }
        let d = design.bytes(element);
        let (_, p) = structure::header(d,element)?;
        let mut e = Cursor { d, p };
        if e.take(2)? != [0,0] { return None; }
        e.u32()?;
        if local_reference(design,&mut e)?? != data || e.p != d.len() { return None; }
    }
    if local_reference(design,&mut c)?? != q0 || local_reference(design,&mut c)?? != feature
        || local_reference(design,&mut c)?? != profile || c.take(4)? != [0;4] || c.p != d.len() { return None; }
    let d = design.bytes(profile);
    let (_, p) = structure::header(d,profile)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0,0] { return None; }
    let mut features = Vec::new();
    let mut bodies = Vec::new();
    for _ in 0..c.count(11)? {
        let selection = local_reference(design,&mut c)??;
        if entity_kind == 2 {bodies.push(pattern_body(design,selection,feature)?);continue;}
        if design.group(selection) != "5A1BF548" || design.class_version(selection) != 1 { return None; }
        let recipe = match design.refs_of(selection,"90055C05").as_slice() { [id] => *id, _ => return None };
        if design.class_version(recipe) != 0 { return None; }
        let d = design.bytes(recipe);
        let (_,p) = structure::header(d,recipe)?;
        let mut r = Cursor { d, p };
        if r.take(2)? != [0,0] { return None; }
        let source = r.u64()?;
        if r.p != d.len() || design.component_of(source) != design.component_of(feature) { return None; }
        features.push(source);
    }
    if features.is_empty() && bodies.is_empty() { return None; }
    Some(RectangularInput { quantities:[q0,q1], distances:[d0,d1], directions:[dir0,dir1], total_extent, features, bodies, elements })
}

/// A sketch as read: its feature, its sketch object, its plane and its curves.
struct Sketch {
    place: usize,
    normal: [f64; 3],
    curves: Vec<Curve>,
}

/// A record of a profile's loop.
struct Record {
    primary: u64,
    secondary: u64,
    along: bool,
    piece: usize,
    pieces: usize,
}

/// The loops of an outline or a region: (outer, records).
fn loops_at(c: &mut Cursor) -> Option<Vec<(bool, Vec<Record>)>> {
    let n = c.count(5)?;
    let mut loops = Vec::with_capacity(n);
    for _ in 0..n {
        let k = c.count(40)?;
        let mut records = Vec::with_capacity(k);
        for _ in 0..k {
            let kind = c.u32()?;
            let (primary, secondary) = (c.u64()?, c.u64()?);
            let (sense, piece, pieces, zero) = (c.u32()?, c.u32()?, c.u32()?, c.u64()?);
            if kind >= 16 || zero != 0 || sense > 1 || piece < 1 || piece > pieces {
                return None;
            }
            records.push(Record {
                primary,
                secondary,
                along: sense == 1,
                piece: piece as usize,
                pieces: pieces as usize,
            });
        }
        let outer = c.u8()?;
        if outer > 1 {
            return None;
        }
        loops.push((outer == 1, records));
    }
    Some(loops)
}

/// The outlines of a pieces object, one for each entry.
type ProfileLoops=Vec<(bool,Vec<Record>)>;
fn outlines_and_regions(design: &Design, id: u64) -> Option<Vec<(ProfileLoops,Vec<ProfileLoops>)>> {
    let d = design.bytes(id);
    let (_, p) = structure::header(d, id)?;
    let mut c = Cursor { d, p };
    if c.take(2)? != [0, 0] {
        return None;
    }
    design.reference(&mut c)?;
    let n = c.count(8)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let outline=loops_at(&mut c)?;let mut regions=Vec::new();
        for _ in 0..c.count(4)? {
            regions.push(loops_at(&mut c)?);
        }
        out.push((outline,regions));
    }
    (d.len() - c.p == 19).then_some(out)
}
fn outlines(design:&Design,id:u64)->Option<Vec<ProfileLoops>> {
    Some(outlines_and_regions(design,id)?.into_iter().map(|(o,_)|o).collect())
}

/// The object id of the sketch a selection names: the number that ends its text of digits
/// and `_` (`1_198`).
fn selection_sketch(d: &[u8]) -> Option<u64> {
    for p in 19..d.len().saturating_sub(6) {
        let n = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
        if !(1..=40).contains(&n) {
            continue;
        }
        let Some(text) = (Cursor { d, p }).s16() else { continue };
        if text.chars().all(|c| c.is_ascii_digit() || c == '_') {
            if let Some(Ok(id)) = text.rsplit('_').next().map(str::parse) {
                return Some(id);
            }
        }
    }
    None
}

fn near(a: V2, b: V2, tol: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= tol
}

/// The loop of the records, its pieces end to end.
fn chained(records: &[Record], sketch: &Sketch, tol: f64) -> Result<Vec<Piece>, Refusal> {
    let mut curves: Vec<usize> = Vec::with_capacity(records.len());
    for r in records {
        let mut found: Vec<usize> = (0..sketch.curves.len()).filter(|&k| sketch.curves[k].primary == Some(r.primary)).collect();
        if found.len() > 1 {
            found.retain(|&k| sketch.curves[k].secondary.unwrap_or(0) == r.secondary);
        }
        match found[..] {
            [one] => curves.push(one),
            [] => return Err(refusal("profile-curve", "", format!("the profile names the curve {}, which is none of its sketch's lines, circles and arcs", r.primary))),
            _ => return Err(refusal("profile-curve", "", format!("the profile names the curve {}, which several curves of its sketch are", r.primary))),
        }
    }
    let named: BTreeSet<usize> = curves.iter().copied().collect();
    let mut pieces: Vec<Piece> = Vec::with_capacity(records.len());
    for (r, &k) in records.iter().zip(&curves) {
        let others: Vec<Piece> = named.iter().filter(|&&o| o != k).map(|&o| sketch.curves[o].piece.clone()).collect();
        let parts = sketch.curves[k].piece.parts(&others, tol);
        if parts.len() != r.pieces {
            return Err(refusal("profile-pieces", "", format!(
                "the curve {} is cut into {} pieces by the curves of its loop, the profile says {}",
                r.primary, parts.len(), r.pieces
            )));
        }
        let part = &parts[r.piece - 1];
        let part = if r.along { part.clone() } else { part.reversed() };
        // curves lying on each other give a record each: one of them
        let same = |q: &Piece| {
            let ends = (near(q.at(0.0), part.at(0.0), tol) && near(q.at(1.0), part.at(1.0), tol))
                || (near(q.at(0.0), part.at(1.0), tol) && near(q.at(1.0), part.at(0.0), tol));
            ends && near(q.at(0.5), part.at(0.5), tol)
        };
        if !pieces.iter().any(same) {
            pieces.push(part);
        }
    }
    let open = || refusal("profile-open", "", "a loop of the profile does not chain to a closed loop".into());
    let mut left = pieces;
    let mut out = vec![left.remove(0)];
    while !left.is_empty() {
        let end = out[out.len() - 1].at(1.0);
        let next = left.iter().position(|q| near(q.at(0.0), end, tol)).ok_or_else(open)?;
        out.push(left.remove(next));
    }
    match near(out[out.len() - 1].at(1.0), out[0].at(0.0), tol) {
        true => Ok(out),
        false => Err(open()),
    }
}

/// One point inside each region of the profile the pieces object `pieces` holds.
fn profile(design: &Design, pieces: u64, sketch: &Sketch) -> Result<Vec<V2>, Refusal> {
    let entries = outlines(design, pieces)
        .ok_or_else(|| refusal("profile-pieces", "", format!("the profile's pieces (object {pieces}) are not read")))?;
    let size = sketch.curves.iter().flat_map(|c| [c.piece.at(0.0), c.piece.at(0.5)]).flatten().fold(1.0, |m: f64, v| m.max(v.abs()));
    let tol = 1e-6 * size;
    let mut loops: Vec<Loop> = Vec::new();
    for (outer, records) in entries.iter().flatten() {
        if records.is_empty() {
            return Err(refusal("profile-open", "", "a loop of the profile holds no curve".into()));
        }
        let pieces = chained(records, sketch, tol)?;
        // an outline can hold the same loop twice: once
        let same = |l: &Loop| {
            l.pieces.len() == pieces.len()
                && pieces.iter().all(|p| l.pieces.iter().any(|q| near(p.at(0.5), q.at(0.5), tol) && near(p.at(0.0), q.at(0.0), tol)))
        };
        if !loops.iter().any(same) {
            loops.push(Loop { pieces, outer: *outer });
        }
    }
    if loops.is_empty() {
        return Err(refusal("profile-open", "", "the profile holds no loop".into()));
    }
    let shapes: Vec<Shape> = sketch.curves.iter().map(|c| shape(&c.piece)).collect();
    match regions::picks_and_slivers(&shapes, &loops) {
        Ok((points, 0)) if !points.is_empty() => Ok(points.into_iter().map(|p| [num(p[0]), num(p[1])]).collect()),
        Ok(_) => Err(refusal("profile-regions", "", "a region of the profile is too thin to be told from its neighbours".into())),
        Err(why) => Err(refusal("profile-regions", "", format!("the profile's regions are not found: {why}"))),
    }
}

/// Source boundary identities follow the solved geometry rather than a saved point.
fn curve_profiles(design:&Design<'_>,pieces:u64,sketch:&Sketch,table:&Value)->Option<Vec<Vec<String>>> {
    let entries=outlines(design,pieces)?;let mut loops=Vec::new();
    for (outer,records) in entries.iter().flatten() {
        if !outer {continue;}
        let mut names=Vec::new();
        for r in records {
            let mut found:Vec<_>=sketch.curves.iter().enumerate().filter(|(_,c)|c.primary==Some(r.primary)).collect();
            if found.len()>1 {found.retain(|(_,c)|c.secondary.unwrap_or(0)==r.secondary);}
            let [(index,_)]=found.as_slice()else{return None;};
            let name=table["curves"][*index]["id"].as_str()?.to_string();
            if table["curves"][*index]["construction"]==true {return None;}
            if !names.contains(&name){names.push(name);}
        }
        names.sort();if names.is_empty(){return None;}if !loops.contains(&names){loops.push(names);}
    }
    (!loops.is_empty()).then_some(loops)
}

fn whole_single_boundary(design:&Design<'_>,pieces:u64,sketch:&Sketch,table:&Value,names:&[String])->bool {
    outlines(design,pieces).is_some_and(|entries| {
        let loops:Vec<_>=entries.iter().flatten().collect();
        if loops.len()!=1 || !loops[0].0 || loops[0].1.is_empty(){return false;}
        let Ok(pieces)=chained(&loops[0].1,sketch,1e-6)else{return false;};
        let selected:Vec<_>=sketch.curves.iter().enumerate().filter(|(i,_)|table["curves"][*i]["id"].as_str().is_some_and(|s|names.iter().any(|n|n==s)))
            .map(|(_,c)|shape(&c.piece)).collect();
        selected.len()==names.len() && regions::covers_all_regions(&selected,&[Loop {pieces,outer:true}])
    })
}

fn sided_regions(design:&Design<'_>,pieces:u64,sketch:&Sketch,table:&Value)->Option<Vec<Vec<Value>>> {
    let mut selections=Vec::new();
    for (outline,regions) in outlines_and_regions(design,pieces)? {
        let regions=if regions.is_empty(){vec![outline]}else{regions};
        for loops in regions {for (outer,records) in loops {
            if !outer {continue;}
            let pieces=chained(&records,sketch,1e-6).ok()?;
            let area:f64=pieces.iter().map(|p|match *p {
                Piece::Line(a,b)=>(a[0]*b[1]-a[1]*b[0])/2.,
                Piece::Arc {c,r,from,sweep}=>{let to=from+sweep;(r*r*sweep+r*c[0]*(to.sin()-from.sin())+r*c[1]*(from.cos()-to.cos()))/2.},
                Piece::Free {..}=>f64::NAN,
            }).sum();
            if !area.is_finite() || area.abs()<1e-10{return None;}
            let mut sides=BTreeMap::<String,&str>::new();
            for r in records {
                let mut found:Vec<_>=sketch.curves.iter().enumerate().filter(|(_,c)|c.primary==Some(r.primary)).collect();
                if found.len()>1 {found.retain(|(_,c)|c.secondary.unwrap_or(0)==r.secondary);}
                let [(index,curve)]=found.as_slice()else{return None;};
                let name=table["curves"][*index]["id"].as_str()?.to_string();
                if table["curves"][*index]["construction"]==true{return None;}
                let left=(area>0.)==r.along;
                let side=match curve.piece {Piece::Line(..)=>if left {"left"}else{"right"},
                    Piece::Arc {sweep,..}=>if left==(sweep>0.) {"inside"}else{"outside"},_=>return None};
                sides.entry(name).and_modify(|s|if *s!=side{*s="both"}).or_insert(side);
            }
            let boundary:Vec<_>=sides.into_iter().map(|(curve,side)|json!({"curve":curve,"side":side})).collect();
            if !selections.contains(&boundary){selections.push(boundary);}
        }}
    }
    (!selections.is_empty()).then_some(selections)
}

/// An extrude's header: (operation, sides, extent kind, direction).
fn extrude_prefix_end(design: &Design, id: u64) -> Option<usize> {
    let d = design.bytes(id);
    (19..d.len().saturating_sub(11).min(240)).find(|&p| {
        d[p] == 1 && design.reference(&mut Cursor { d, p }).and_then(Ref::id).is_some_and(|to| [ITEM,"0897AF07"].contains(&design.group(to)))
    })
}

/// Documented extent references and measure flag, not an inferred bounding-box size.
fn symmetric_factor(d: &[u8], first: usize) -> Option<u32> {
    let reference = d.get(first + 34..first + 45)?;
    if reference.first() != Some(&1) || reference != d.get(first + 69..first + 80)? {
        return None;
    }
    let mode = Cursor { d, p: first + 81 }.u32()?;
    (mode == 1 || mode == 2).then_some(mode)
}

fn extrude_header(design: &Design, id: u64) -> Option<(u32, u32, u32, [f64; 3])> {
    let d = design.bytes(id);
    let first = extrude_prefix_end(design, id)?;
    let mut lead = match design.class_version(id) {
        5 => 3,
        6 | 7 => 4,
        8 => 5,
        _ => return None,
    };
    match d.get(20)? {
        0 => {}
        1 => lead += 4,
        _ => return None,
    }
    let mut c = Cursor { d, p: 19 + lead };
    let (a, b, kind) = (c.u32()?, c.u32()?, c.u32()?);
    if !(1..=4).contains(&a) || !(1..=3).contains(&b) || kind > 2 {
        return None;
    }
    let ends:&[usize]=if kind==1 {&[3]}else{&[2,1]};
    let direction = ends.iter().find_map(|end| {
        let v: [f64; 3] = f64s(&mut Cursor { d, p: first.checked_sub(end + 24)? })?;
        ((v.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9).then_some(v)
    })?;
    Some((a, b, kind, direction))
}

/// The expression `text` as SolidCraft reads it, when it is made of numbers with the units
/// it knows, the parameters `names`, `+ - * /` and brackets only; with the names it uses.
fn expression(text: &str, names: &BTreeSet<&str>) -> Option<(String, Vec<String>)> {
    let chars: Vec<char> = text.chars().collect();
    let (mut k, mut used, mut after_value, mut any, mut after_number) = (0, Vec::new(), false, false, false);
    while k < chars.len() {
        let c = chars[k];
        if c == ' ' {
            k += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = k;
            while k < chars.len() && (chars[k].is_ascii_digit() || chars[k] == '.') {
                k += 1;
            }
            let number: String = chars[start..k].iter().collect();
            if after_value || number.parse::<f64>().is_err() || number.starts_with('.') || number.ends_with('.') {
                return None;
            }
            (after_value, any, after_number) = (true, true, true);
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = k;
            while k < chars.len() && (chars[k].is_ascii_alphanumeric() || chars[k] == '_') {
                k += 1;
            }
            let word: String = chars[start..k].iter().collect();
            if std::mem::take(&mut after_number) && UNITS.contains(&word.as_str()) {
                continue;
            }
            if after_value || !names.contains(word.as_str()) {
                return None;
            }
            used.push(word);
            (after_value, any) = (true, true);
        } else if "+-*/(".contains(c) {
            (after_value, after_number) = (false, false);
            k += 1;
        } else if c == ')' {
            after_number = false;
            k += 1;
        } else {
            return None;
        }
    }
    any.then(|| (text.trim().to_string(), used))
}

/// A parameter's value as an expression in SolidCraft's units, and its unit there.
fn value_of(p: &Parameter) -> (String, &'static str, f64) {
    match p.unit.as_str() {
        "deg" | "rad" => (format!("{} deg", num(p.value.to_degrees())), "deg", p.value),
        "" => (format!("{}", num(p.value)), "", p.value),
        _ => (format!("{} mm", num(p.value * MM)), "mm", p.value * MM),
    }
}

/// A unit whose values are carried over: a length, an angle or none.
fn known_unit(unit: &str) -> bool {
    unit.is_empty() || unit == "deg" || unit == "rad" || LENGTHS.contains(&unit)
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !RESERVED.contains(&name)
}

/// The SolidCraft parameters for `wanted` (user parameters, then those of the features),
/// each before those that name it; what is not kept as typed is a loss.
fn parameters(wanted: &[&Parameter], losses: &mut Vec<Loss>) -> (Vec<Value>, Vec<(String, f64)>) {
    let mut lose = |code: &'static str, message: String| match losses.iter_mut().find(|l| l.code == code) {
        Some(l) => l.count += 1,
        None => losses.push(Loss { code, count: 1, message }),
    };
    let mut kept: Vec<&Parameter> = Vec::new();
    for p in wanted {
        if p.unit == "Text" {
            lose("parameter-text", format!("text parameters are not imported (the first: {})", p.name));
        } else if !known_unit(&p.unit) {
            lose("parameter-unit", format!("parameters of a unit that is neither a length nor an angle are not imported (the first: {} in {})", p.name, p.unit));
        } else if !valid_name(&p.name) || kept.iter().any(|k| k.name == p.name) {
            lose("parameter-name", format!("parameters whose name SolidCraft does not take, or that another parameter has, are not imported (the first: {})", p.name));
        } else {
            kept.push(p);
        }
    }
    let names: BTreeSet<&str> = kept.iter().map(|p| p.name.as_str()).collect();
    let mut rows: Vec<(&Parameter, Option<(String, Vec<String>)>)> =
        kept.iter().map(|p| (*p, expression(&p.expression, &names).filter(|(_, used)| !used.contains(&p.name)))).collect();
    let mut out = Vec::new();
    let mut done: BTreeSet<String> = BTreeSet::new();
    let mut values = Vec::new();
    while !rows.is_empty() {
        // the first whose names are all written; none: one of a circle, by its value
        let ready = rows.iter().position(|(_, e)| e.as_ref().is_none_or(|(_, used)| used.iter().all(|u| done.contains(u))));
        let (p, typed) = rows.remove(ready.unwrap_or(0));
        let (value, unit, measure) = value_of(p);
        values.push((p.name.clone(), measure));
        let expr = match typed.filter(|_| ready.is_some()) {
            Some((text, _)) => text,
            None => {
                lose("parameter-value", format!("parameters whose expression SolidCraft does not read get their value (the first: {} = {}, now {value})", p.name, p.expression));
                value
            }
        };
        out.push(json!({ "name": p.name, "expr": expr, "unit": unit }));
        done.insert(p.name.clone());
    }
    (out, values)
}

/// Include decoded dependencies of live feature inputs before sorting parameters.
/// Unsupported expression syntax remains the existing explicit numeric fallback.
fn include_dependencies<'a>(all: &'a [Parameter], wanted: &mut Vec<&'a Parameter>) {
    let names: BTreeSet<&str> = all.iter().map(|p| p.name.as_str()).collect();
    let mut index = 0;
    while index < wanted.len() {
        if let Some((_, used)) = expression(&wanted[index].expression, &names) {
            for name in used {
                let found: Vec<&Parameter> = all.iter().filter(|p| p.name == name).collect();
                if let [p] = found[..] {
                    if !wanted.iter().any(|other| std::ptr::eq(*other, p)) {
                        wanted.push(p);
                    }
                }
            }
        }
        index += 1;
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The history of the design whose streams are `meta_stream` and `bulk`, or why it is not
/// written.
pub fn read(meta_stream: &[u8], bulk: &[u8]) -> Result<History, Refusal> {
    read_with_inputs(meta_stream, bulk, None)
}

fn read_with_inputs(meta_stream: &[u8], bulk: &[u8], inputs: Option<&RefCell<Inputs<'_>>>) -> Result<History, Refusal> {
    let unread = |why: String| refusal("streams", "", why);
    let meta = structure::meta(meta_stream).map_err(unread)?;
    let design = Design::new(&meta, bulk).map_err(unread)?;
    let list = feature_list(&design)?;
    read_features(&design, list, inputs)
}

fn read_features(design: &Design<'_>, list: Vec<u64>, inputs: Option<&RefCell<Inputs<'_>>>) -> Result<History, Refusal> {
    // Every feature must have a decoder; no unsupported operation is removed.
    let mut others: Vec<String> = Vec::new();
    for &f in &list {
        let group = design.group(f);
        if ![SKETCH_FEATURE, EXTRUDE, CHAMFER, FILLET, RECTANGULAR, COMPONENT_FEATURE, WORK_PLANE].contains(&group) {
            let kind = KINDS.iter().find(|k| k.0 == group).map_or(group, |k| k.1);
            let kind = if kind.is_empty() { "an object of no class" } else { kind };
            if !others.iter().any(|o| o == kind) {
                others.push(kind.to_string());
            }
        }
    }
    if !others.is_empty() {
        others.sort();
        let what = others.join(", ");
        return Err(refusal("feature-kind", &what, format!("the timeline holds features that are not read yet: {what}")));
    }
    // the parameters, by their item
    let mut all: Vec<Parameter> = Vec::new();
    let mut unread_parameters = 0;
    for id in design.of(PARAMETER) {
        match parameter(&design, id) {
            Some(p) => all.push(p),
            None => unread_parameters += 1,
        }
    }
    let by_item: HashMap<u64, &Parameter> = all.iter().filter_map(|p| Some((p.item?, p))).collect();
    // the curves of each sketch object
    let mut curves: HashMap<u64, Vec<Curve>> = HashMap::new();
    let mut unread_curves: HashMap<u64, String> = HashMap::new();
    let mut degenerate = 0;
    let mut sketch_of: HashMap<u64, u64> = HashMap::new();
    for &f in list.iter().filter(|f| design.group(**f) == SKETCH_FEATURE) {
        match design.refs_of(f, SKETCH)[..] {
            [sketch] => sketch_of.insert(f, sketch),
            _ => return Err(refusal("sketch-not-found", "", format!("the sketch of the sketch feature {f} is not found"))),
        };
    }
    let used: BTreeSet<u64> = sketch_of.values().copied().collect();
    if used.len() != sketch_of.len() {
        return Err(refusal("sketch-not-found", "", "two sketch features name one sketch".into()));
    }
    for group in [LINE, CIRCLE] {
        for id in design.of(group) {
            let Some(sketch) = design.owner(id).filter(|s| design.group(*s) == SKETCH) else {
                return Err(refusal("sketch-curve", "curve without its sketch", format!("the sketch of the curve {id} is not found")));
            };
            if !used.contains(&sketch) {
                continue;
            }
            match curve(&design, id) {
                Ok(Some(c)) => curves.entry(sketch).or_default().push(c),
                Ok(None) => degenerate += 1,
                Err(why) => {
                    unread_curves.entry(sketch).or_insert(why);
                }
            }
        }
    }
    for (group, what) in CURVES_NOT_READ {
        for id in design.of(group) {
            match design.owner(id) {
                Some(sketch) if design.group(sketch) == SKETCH && !used.contains(&sketch) => {}
                _ => return Err(refusal("sketch-curve", what.split(" of ").next().unwrap_or(what), format!("a sketch holds a {what} (object {id}), which is not read"))),
            }
        }
    }
    if let Some((_, why)) = unread_curves.iter().min_by_key(|(sketch, _)| **sketch) {
        let what = if why.contains("plane") { "curve off the sketch's plane" } else { "curve not read" };
        return Err(refusal(if why.contains("plane") { "sketch-3d" } else { "sketch-curve" }, what, why.clone()));
    }
    // feature by feature
    let mut out = History::default();
    let mut fixed_sketches=0;
    let mut live_sketches=BTreeSet::new();
    let mut sketches: HashMap<u64, Sketch> = HashMap::new();
    let mut wanted: Vec<&Parameter> = all.iter().filter(|p| p.item.is_none()).collect();
    let mut distances: Vec<(usize, &Parameter, u32)> = Vec::new();
    let mut end_offsets:Vec<(usize,&Parameter)>=Vec::new();
    let mut chamfer_distances: Vec<(usize, &Parameter,Option<&Parameter>)> = Vec::new();
    let mut corner_offsets:Vec<(usize,[&Parameter;2])>=Vec::new();
    let mut corner_tools:Vec<(usize,[&Parameter;3])>=Vec::new();
    let mut fillet_radii:Vec<(usize,usize,&Parameter)>=Vec::new();
    let mut plane_distances: Vec<(usize, &Parameter)> = Vec::new();
    let mut planes: HashMap<u64,(usize,[V3;3])> = HashMap::new();
    let mut pattern_parameters: Vec<(usize, usize, &Parameter, &Parameter)> = Vec::new();
    let mut built: HashMap<u64,Vec<usize>> = HashMap::new();
    let mut assembly_features = 0;
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut unique = |name: String| -> String {
        let mut own = name.clone();
        let mut k = 2;
        while !names.insert(own.clone()) {
            own = format!("{name} ({k})");
            k += 1;
        }
        own
    };
    for (place, &f) in list.iter().enumerate() {
        let d = design.bytes(f);
        if design.group(f) == COMPONENT_FEATURE { assembly_features += 1; continue; }
        if design.group(f) == WORK_PLANE {
            let name = named(d,"Plane",place);
            let unread = |why:&str| refusal("plane-input","",format!("the construction plane {name} (object {f}): {why}"));
            let input = offset_plane(design,f).ok_or_else(|| unread("its offset definition and origin-plane selection are not read"))?;
            let ps: Vec<_> = all.iter().filter(|p| p.item == Some(input.item) && p.role == "AlongDistance").collect();
            let [parameter] = ps.as_slice() else {return Err(unread("its offset parameter is missing or ambiguous"));};
            let parameter = *parameter;
            if !LENGTHS.contains(&parameter.unit.as_str()) {return Err(unread("the offset parameter is not a length"));}
            let normal = cross(input.base[1],input.base[2]);
            if (0..3).any(|i| (input.current[0][i] - input.base[0][i] - normal[i]*parameter.value*MM).abs()>1e-6) {
                return Err(unread("the selected plane plus its offset does not reproduce the saved placement"));
            }
            if !wanted.iter().any(|p| std::ptr::eq(*p,parameter)) {wanted.push(parameter);}
            planes.insert(input.geometry,(out.features.len(),input.current));
            plane_distances.push((out.features.len(),parameter));
            out.features.push(Feature::WorkPlane {name:unique(name),base:input.base,distance:String::new()});
            continue;
        }
        if design.group(f) == SKETCH_FEATURE {
            let object = sketch_of[&f];
            let mut own = curves.remove(&object).unwrap_or_default();
            own.sort_by_key(|c| c.object);
            let m = current_frame(&design, object)
                .map_err(|why| refusal("sketch-frame", "current sketch frame unread", why))?
                .or_else(|| placement(&design, f));
            let mut plane = m.map(|m| [[m[3] * MM, m[7] * MM, m[11] * MM], [m[0], m[4], m[8]], [m[1], m[5], m[9]]]);
            let selected: Vec<_> = design.refs_of(f,"5A1BF548").into_iter()
                .filter_map(|selection| selected_entity(design,selection)).filter_map(|entity| planes.get(&entity)).collect();
            match selected.as_slice() {
                [] => {},
                [(parent,frame)] => {
                    let from = plane.unwrap_or([[0.;3],[1.,0.,0.],[0.,1.,0.]]);
                    rebase_curves(&mut own,from,*frame).ok_or_else(|| refusal("sketch-plane","",format!("the sketch {f} is not coplanar with its selected construction plane")))?;
                    plane = Some(*frame);
                    out.sketch_planes.insert(out.features.len(),*parent);
                },
                _ => return Err(refusal("sketch-plane","",format!("the sketch {f} selects several construction planes"))),
            }
            let normal = plane.map_or([0.0, 0.0, 1.0], |p| cross(p[1], p[2]));
            let table=match sketch_rules::read(design,object,f,&own,&all) {
                Ok((table,parameters,pinned))=>{
                    if pinned>0 {out.losses.push(Loss {code:"sketch-pinned-dependencies",count:pinned,
                        message:format!("sketch {object}: non-origin pinned points retain saved coordinates; user Fix and external dependencies behind their source state are not distinguished")});}
                    for p in parameters {if !wanted.iter().any(|q|std::ptr::eq(*q,p)){wanted.push(p);}}
                    live_sketches.insert(out.features.len());
                    table
                },
                Err(why)=>{
                    fixed_sketches+=1;
                    out.losses.push(Loss {code:"sketch-rules-unread",count:1,message:format!("sketch {object}: {why}; its source geometry stays fixed")});
                    tables(&own)
                },
            };
            let supports:Vec<_>=design.refs_of(f,FACES_PROFILE).into_iter().filter(|&id|face_selection_input(design,id,f,33).is_some()).collect();
            if !supports.is_empty() {
                let support=match supports.as_slice(){[id]=>selected_face(design,f,*id,33,inputs),_=>Err("several planar support faces are not decoded".into())};
                match support {
                    Ok(selection) if out.body_sources.contains_key(&selection.body) && plane.is_some_and(|frame| {
                        let n=cross(selection.plane[1],selection.plane[2]);
                        let delta=std::array::from_fn::<_,3,_>(|i|frame[0][i]-selection.plane[0][i]);
                        (0..3).map(|i|delta[i]*n[i]).sum::<f64>().abs()<1e-5 && ((0..3).map(|i|normal[i]*n[i]).sum::<f64>().abs()-1.).abs()<1e-8
                    })=>{out.sketch_faces.insert(out.features.len(),FaceAttachment {at:selection.plane[0],selection,face_name:String::new(),names_first:0});},
                    Ok(_)=>out.losses.push(Loss {code:"sketch-plane-fixed",count:1,message:format!("sketch {object}: its support face is not a coplanar earlier body in this component; its saved plane is retained")}),
                    Err(why)=>out.losses.push(Loss {code:"sketch-plane-fixed",count:1,message:format!("sketch {object}: {why}; its saved plane is retained")}),
                }
            }
            out.features.push(Feature::Sketch {
                name: unique(named(d, "Sketch", place)),
                plane: plane.map(|p| p.map(|v| v.map(num))),
                sketch: table,
            });
            sketches.insert(object, Sketch { place: out.features.len() - 1, normal, curves: own });
            continue;
        }
        if design.group(f)==FILLET {
            let name=named(d,"Fillet",place);
            let unread=|why:&str|refusal("fillet-input","",format!("the fillet {name} (object {f}): {why}"));
            let inputs_=fillet_inputs(design,f).ok_or_else(||unread("the active constant-radius sets or their flags are not read"))?;
            let mut groups=Vec::new();
            for (index,input) in inputs_.into_iter().enumerate() {
                let find=|item,role:&str|all.iter().filter(|p|p.item==Some(item) && p.role==role).collect::<Vec<_>>();
                let radii=find(input.radius,"Radius");let weights=find(input.weight,"TangencyWeight");
                let ([radius],[weight])=(radii.as_slice(),weights.as_slice())else{return Err(unread("the radius or tangency weight is not unique"));};
                let radius=*radius;
                if radius.value<=0. || !LENGTHS.contains(&radius.unit.as_str()) || weight.value!=1. || !weight.unit.is_empty()
                    || design.refs_of(input.radius,FILLET)!=[f] || design.refs_of(input.weight,FILLET)!=[f] {
                    return Err(unread("radius units, weight or feature ownership are not supported"));
                }
                let (_,selections)=chamfer_edges(design,input.profile,f,false,inputs)
                    .ok_or_else(||unread("the exact selected edge geometry is not read"))?;
                if selections.is_empty(){return Err(unread("the set selects no exact edges"));}
                if !wanted.iter().any(|p|std::ptr::eq(*p,radius)){wanted.push(radius);}
                fillet_radii.push((out.features.len(),index,radius));groups.push((String::new(),selections));
            }
            built.insert(f,vec![out.features.len()]);
            out.features.push(Feature::Fillet {name:unique(name),groups,edges:vec![],edge_names:vec![],edge_radii:vec![],names_first:0});
            continue;
        }
        if design.group(f) == CHAMFER {
            let name=named(d,"Chamfer",place);
            let unread=|why:&str|refusal("chamfer-input","",format!("the chamfer {name} (object {f}): {why}"));
            let edge_sets=chamfer_inputs(design,f).ok_or_else(||unread("its active edge sets are not read"))?;
            let mut sets=Vec::new();
            for input in edge_sets {
                if input.edges.is_some()==input.faces.is_some() {
                    return Err(unread("the edge/face selection is ambiguous"));
                }
                let parameter_for=|item,role|by_item.get(&item).copied().filter(|p|p.role==role && p.value>0.)
                    .filter(|_|all.iter().filter(|p|p.item==Some(item)).count()==1)
                    .filter(|_|design.refs_of(item,CHAMFER)==[f]);
                let (parameter,second)=match (input.mode,input.second) {
                    (1,None)=>(parameter_for(input.item,"Distance"),None),
                    (2,Some(item)) if input.faces.is_none()=>(parameter_for(input.item,"Distance 1"),Some(parameter_for(item,"Distance 2")
                        .ok_or_else(||unread("the second distance parameter does not resolve uniquely"))?)),
                    _=>return Err(unread("this chamfer distance mode or face-selection orientation is not read")),
                };
                let parameter=parameter.ok_or_else(||unread("the first distance parameter does not resolve uniquely"))?;
                let profile=input.edges.or(input.faces).unwrap();
                let (edges,selections)=chamfer_edges(design,profile,f,input.faces.is_some(),inputs)
                    .ok_or_else(||unread("its exact tracked edge geometry or body ownership is not read"))?;
                let two=if second.is_some() {
                    let component=design.component_of(f).ok_or_else(||unread("component missing"))?;
                    let data=design.bytes(profile);let (_,p)=structure::header(data,profile).ok_or_else(||unread("selection profile header"))?;
                    let mut c=Cursor {d:data,p:p+2};let count=c.count(11).ok_or_else(||unread("selection profile count"))?;
                    let mut sides=Vec::new();
                    for _ in 0..count {
                        let selection=local_reference(design,&mut c).flatten().ok_or_else(||unread("selection profile reference"))?;
                        let mut pair=inputs.ok_or_else(||unread("input topology unavailable"))?.borrow_mut().edge_sides(component,selection)
                            .map_err(|why|unread(&format!("two-distance edge {selection}: {why}")))?;
                        pair.sort_by_key(|s|s.coedge_reversed!=input.flipped);
                        sides.push(pair);
                    }
                    if sides.len()!=selections.len() {return Err(unread("oriented edge selections do not match the selected geometry"));}
                    Some(crate::chamfer_sides::TwoDistances {distance:String::new(),tangent_chain:input.chain,sides,flip:false})
                }else{None};
                for p in std::iter::once(parameter).chain(second) {
                    if !wanted.iter().any(|q|std::ptr::eq(*q,p)){wanted.push(p);}
                }
                sets.push((parameter,edges,selections,second,two));
            }
            let groups:Vec<_>=sets.iter().map(|(p,_,es,_,_)|(p.value*MM,es.clone())).collect();
            let component=design.component_of(f).ok_or_else(||unread("component missing"))?;
            let plans=if groups.len()>1 && sets.iter().all(|s|s.3.is_none()) {
                crate::compound::plans(&groups).into_iter().filter(|plan| {
                    inputs.and_then(|input|input.borrow_mut().final_body(component,plan.body).ok()).is_some_and(|solid|plan.proved(&solid))
                }).collect::<Vec<_>>()
            }else{vec![]};
            let mut corners=Vec::new();
            for (n,plan) in plans.into_iter().enumerate() {
                let [u,v,w]=plan.far;let [su,sv,sw]=plan.sets;let [du,dv,dw]=plan.sizes;
                let mut anchors=Vec::new();
                for (a,b,x,y,vx,vy) in [(v,w,sw,sv,dw,dv),(u,w,sw,su,dw,du),(u,v,sv,su,dv,du)] {
                    let index=out.features.len();anchors.push(index);
                    corner_offsets.push((index,[sets[x].0,sets[y].0]));
                    out.features.push(Feature::CornerAnchor {name:unique(format!("{name} corner {} anchor {}",n+1,anchors.len())),
                        anchor:crate::compound::Anchor {body:plan.body,vertices:[plan.at,a,b],offsets:Default::default(),values:[vx,vy],edge_names:Default::default(),names_first:0}});
                }
                corners.push((plan,[anchors[0],anchors[1],anchors[2]]));
            }
            let first=out.features.len();let mut mapped=Vec::new();
            if !corners.is_empty(){out.compound_corners.insert(first,corners.iter().map(|(p,_)|(p.body,p.at)).collect());}
            for (set,(parameter,edges,selections,second,two)) in sets.iter().enumerate() {
                let index=out.features.len();mapped.push(index);chamfer_distances.push((index,*parameter,*second));
                if !corners.is_empty(){out.chamfer_batches.insert(index,first);out.chamfer_sizes.insert(index,parameter.value*MM);}
                out.features.push(Feature::Chamfer {name:unique(if set==0 {name.clone()}else{format!("{name} set {}",set+1)}),edges:edges.clone(),distance:String::new(),two_distances:two.clone(),selections:selections.clone(),edge_names:vec![],names_first:0});
            }
            for (n,(plan,anchors)) in corners.into_iter().enumerate() {
                let sketch=out.features.len();corner_tools.push((sketch,plan.sets.map(|set|sets[set].0)));
                out.features.push(Feature::CornerTool {name:unique(format!("{name} corner {} profile",n+1)),anchors,radius:String::new(),value:2.*plan.sizes.iter().sum::<f64>()});
                mapped.push(out.features.len());out.features.push(Feature::CornerTrim {name:unique(format!("{name} corner {} trim",n+1)),sketch,body:plan.body,
                    positive:plan.axes[0][0]*plan.axes[1][1]*plan.axes[2][2]<0.});
            }
            built.insert(f,mapped);continue;
        }
        if design.group(f) == RECTANGULAR {
            let name = named(d,"R-Pattern",place);
            let unread = |why: &str| refusal("pattern-input","",format!("the pattern {name} (object {f}): {why}"));
            let input = rectangular_input(design,f).ok_or_else(|| unread("its exact feature selections, directions, distance mode or default flags are not read"))?;
            let mut features = Vec::new();
            for source in input.features {
                let mapped = built.get(&source).ok_or_else(|| unread("a selected feature does not resolve to an earlier decoded modelling operation"))?;
                features.extend(mapped);
            }
            let mut bodies = Vec::new();
            for record in input.bodies {
                let (body,_) = body_source(design,record).ok_or_else(|| unread("a selected body record is not read"))?;
                if !out.body_sources.contains_key(&body) {return Err(unread("a selected body has no decoded single-body creator"));}
                if bodies.contains(&body) {return Err(unread("a selected body is repeated without a decoded placement"));}
                bodies.push(body);
            }
            let mut quantities = Vec::new();
            let mut axes = Vec::new();
            for axis in 0..2 {
                let find = |item, role: &str| all.iter().filter(|p| p.item == Some(item) && p.role.eq_ignore_ascii_case(role)).collect::<Vec<_>>();
                let qs = find(input.quantities[axis],if axis == 0 { "countU" } else { "CountV" });
                let ds = find(input.distances[axis],if axis == 0 { "uSpaceDistance" } else { "vSpaceDistance" });
                let ([quantity],[distance]) = (qs.as_slice(),ds.as_slice()) else { return Err(unread("a source parameter is missing or ambiguous")); };
                let (quantity,distance) = (*quantity,*distance);
                if !quantity.unit.is_empty() || quantity.value < 1.0 || quantity.value.fract().abs() > 1e-9
                    || !LENGTHS.contains(&distance.unit.as_str())
                    || design.refs_of(input.quantities[axis],RECTANGULAR) != [f]
                    || design.refs_of(input.distances[axis],RECTANGULAR) != [f] { return Err(unread("parameter units, count or feature ownership are invalid")); }
                quantities.push(quantity.value as usize);
                for p in [quantity,distance] {
                    if !wanted.iter().any(|v| std::ptr::eq(*v,p)) { wanted.push(p); }
                }
                pattern_parameters.push((out.features.len(),axis,quantity,distance));
                axes.push(PatternAxis { direction:input.directions[axis], count:String::new(),distance:String::new(),total_extent:input.total_extent });
            }
            if quantities[0].checked_mul(quantities[1]) != Some(input.elements) { return Err(unread("the saved element table is not the unsuppressed U by V grid")); }
            built.insert(f,vec![out.features.len()]);
            let axes = axes.try_into().map_err(|_| unread("two directions were not reconstructed"))?;
            out.features.push(Feature::RectangularPattern { name:unique(name), features, bodies, axes });
            continue;
        }
        let me = |what: &str| format!("the extrude {} (object {f}) {what}", named(d, "Extrude", place));
        let Some((a, b, kind, direction)) = extrude_header(&design, f) else {
            return Err(refusal("extrude-header", "", me("has a header that is not read (an extent to an object, a start from an object, or another layout)")));
        };
        let operation = match a {
            4 => "new_body",
            1 => "join",
            2 => "cut",
            _ => return Err(refusal("extrude-operation", "", me("has the operation 3, whose meaning is not proved"))),
        };
        let refs = design.refs(f);
        let own: Vec<&Parameter> = refs.iter().filter_map(|r| by_item.get(r).copied()).collect();
        let roles: BTreeSet<&str> = own.iter().map(|p| p.role.as_str()).collect();
        let factor = match b {
            1 => 1,
            3 => extrude_prefix_end(design, f).and_then(|first| symmetric_factor(d, first))
                .ok_or_else(|| refusal("extrude-symmetric-measure", "", me("has an unread whole/half symmetric measure")))?,
            _ => return Err(refusal("extrude-sides", "two sides", me("has two different sides, not read yet"))),
        };
        if roles.contains("ProfileOffset") {
            return Err(refusal("extrude-start", "", me("starts at an offset from its profile's plane")));
        }
        let one = |role: &str| match own.iter().filter(|p| p.role == role).collect::<Vec<_>>()[..] {
            [p] => Some(*p),
            _ => None,
        };
        let role=if kind==1 {"Side1Offset"}else{"AlongDistance"};
        let (Some(distance), Some(taper), 2) = (one(role), one("TaperAngle"), own.len()) else {
            let what = if kind == 2 { "parameters" } else if kind == 1 { "to an object" } else { "all" };
            let roles: Vec<&str> = roles.into_iter().collect();
            return Err(refusal("extrude-extent", what, me(&format!("is not by a distance alone (extent kind {kind}, parameters {})", roles.join(", ")))));
        };
        if !matches!(kind,1|2) || (kind==1 && b!=1) {return Err(refusal("extrude-extent","",me("has an undecoded extent or two-sided To Object")));}
        if taper.value.abs() > 1e-12 {
            return Err(refusal("extrude-taper", "", me("has a taper angle")));
        }
        if kind==2 && distance.value.abs() * MM < 1e-7 {
            return Err(refusal("extrude-extent", "no length", me("has no length")));
        }
        let target=if kind==1 {
            let (profile,selection)=to_face_profile(design,f,inputs).map_err(|why|refusal("extrude-to-object","",me(&why)))?;
            if !out.body_sources.contains_key(&selection.body){return Err(refusal("extrude-to-object","",me("selects a target body without an earlier native creator")));}
            Some((profile,selection))
        }else{None};
        if let Some(selection)=face_profile(design,f,target.as_ref().map(|t|t.0),inputs).map_err(|why|refusal("profile-faces","",me(&format!("has a face profile that is not read: {why}"))))? {
            if b!=1 {return Err(refusal("profile-faces","",me("has a face profile with non-one-sided extent")));}
            if !out.body_sources.contains_key(&selection.body) {
                return Err(refusal("profile-faces","",me("selects a face of a body without a decoded native creator")));
            }
            let normal=cross(selection.plane[1],selection.plane[2]);
            let along:f64=(0..3).map(|k|direction[k]*normal[k]).sum();
            if (along.abs()-1.).abs()>1e-9 {return Err(refusal("extrude-direction","",me("does not run along its source face normal")));}
            let sketch=out.features.len();
            out.features.push(Feature::FaceProfile {name:unique(format!("{} profile",named(d,"Extrude",place))),
                at:selection.plane[0],selection,face_name:String::new(),names_first:0});
            if !wanted.iter().any(|p|std::ptr::eq(*p,distance)){wanted.push(distance);}
            if let Some((_,selection))=target {
                out.extrude_ends.insert(out.features.len(),FaceEnd {at:selection.plane[0],selection,offset:String::new(),face_name:String::new(),names_first:0});
                end_offsets.push((out.features.len(),distance));
            }else{distances.push((out.features.len(),distance,factor));}
            if operation=="new_body" {
                let records:Vec<_>=design.refs_of(f,"D26351F0").into_iter().filter_map(|record| {
                    let (body,creator)=body_source(design,record)?;
                    (creator==f && design.component_of(record)==design.component_of(f)).then_some(body)
                }).collect();
                if let [body]=records.as_slice(){out.body_sources.insert(*body,out.features.len());}
            }
            out.features.push(Feature::Extrude {name:unique(named(d,"Extrude",place)),sketch,points:vec![],distance:String::new(),
                positive:if kind==1 {along>0.}else{along*distance.value>0.},symmetric:false,operation});
            built.insert(f,vec![out.features.len()-1]);continue;
        }
        // its profile: profile -> selection -> pieces, of one sketch earlier in the list
        let mut found: Vec<(u64, u64)> = Vec::new();
        for p in design.refs_of(f, PROFILE) {
            for s in design.refs_of(p, SELECTION) {
                let sketch = selection_sketch(design.bytes(s));
                for q in design.refs_of(s, PIECES) {
                    match sketch {
                        Some(sketch) => found.push((sketch, q)),
                        None => return Err(refusal("profile-sketch", "", me("has a profile whose sketch is not named"))),
                    }
                }
            }
        }
        let Some(&(object, _)) = found.first() else {
            return Err(refusal("profile-sketch", "", me("has no profile of sketch curves")));
        };
        if found.iter().any(|x| x.0 != object) {
            return Err(refusal("profile-sketch", "", me("has a profile of several sketches")));
        }
        let Some(sketch) = sketches.get(&object) else {
            return Err(refusal("profile-sketch", "", me(&format!("has a profile of the sketch {object}, which is no sketch before it in the timeline"))));
        };
        let along: f64 = (0..3).map(|k| direction[k] * sketch.normal[k]).sum();
        if (along.abs() - 1.0).abs() > 1e-9 {
            return Err(refusal("extrude-direction", "", me("does not run along its sketch's normal")));
        }
        let mut points: Vec<V2> = Vec::new();
        let mut boundary_loops=Some(Vec::new());
        let mut region_loops=Some(Vec::new());
        for (_, q) in &found {
            let named = |mut r: Refusal| {
                r.message = me(&format!("has a profile that is not read: {}", r.message));
                r
            };
            for p in profile(&design, *q, sketch).map_err(named)? {
                if !points.iter().any(|o| near(*o, p, 1e-6)) {
                    points.push(p);
                }
            }
            if let Feature::Sketch {sketch:table,..}=&out.features[sketch.place] {
                if let Some(loops)=curve_profiles(design,*q,sketch,table) {
                    if let Some(boundaries)=&mut boundary_loops {for l in loops {if !boundaries.contains(&l){boundaries.push(l);}}}
                }else{boundary_loops=None;}
                if let Some(loops)=sided_regions(design,*q,sketch,table) {
                    if let Some(boundaries)=&mut region_loops {for l in loops {if !boundaries.contains(&l){boundaries.push(l);}}}
                }else{region_loops=None;}
            }
        }
        let mut extrusion_sketch=sketch.place;
        if let Some(loops)=boundary_loops.filter(|ls|!ls.is_empty() && live_sketches.contains(&sketch.place)) {
            let table=match &out.features[sketch.place]{Feature::Sketch {sketch,..}=>sketch,_=>unreachable!()};
            if loops.len()==1 && found.len()==1 && whole_single_boundary(design,found[0].1,sketch,table,&loops[0]) {
                extrusion_sketch=out.features.len();out.features.push(Feature::SketchBoundary {
                    name:unique(format!("{} boundary",named(d,"Extrude",place))),source:sketch.place,curves:loops[0].clone()});
            }else if let Some(regions)=region_loops {
                out.extrude_profiles.insert(out.features.len(),json!({"type":"sided_curves","loops":regions}));
            }else {out.losses.push(Loss {code:"profile-fixed-picks",count:1,message:format!("extrude {f}: source region sides are not decoded; its verified original point picks are retained")});}
        }
        if !wanted.iter().any(|p| std::ptr::eq(*p, distance)) {
            wanted.push(distance);
        }
        if let Some((_,selection))=target {
            out.extrude_ends.insert(out.features.len(),FaceEnd {at:selection.plane[0],selection,offset:String::new(),face_name:String::new(),names_first:0});
            end_offsets.push((out.features.len(),distance));
        }else{distances.push((out.features.len(),distance,factor));}
        if operation == "new_body" {
            let records: Vec<_> = design.refs_of(f,"D26351F0").into_iter().filter_map(|record| {
                let (body,creator) = body_source(design,record)?;
                (creator == f && design.component_of(record) == design.component_of(f)).then_some(body)
            }).collect();
            if let [body] = records.as_slice() {out.body_sources.insert(*body,out.features.len());}
        }
        out.features.push(Feature::Extrude {
            name: unique(named(d, "Extrude", place)),
            sketch: extrusion_sketch,
            points,
            distance: String::new(),
            positive: if kind==1 {along>0.}else{along * distance.value > 0.0},
            symmetric: b == 3,
            operation,
        });
        built.insert(f,vec![out.features.len()-1]);
    }
    if !out.features.iter().any(|f| matches!(f, Feature::Extrude { .. })) {
        return Err(refusal("no-extrude", "", "the timeline holds no extrude".into()));
    }
    include_dependencies(&all, &mut wanted);
    let (params, values) = parameters(&wanted, &mut out.losses);
    let written: BTreeSet<&str> = values.iter().map(|v| v.0.as_str()).collect();
    out.params = params;
    for p in &wanted {
        if written.contains(p.name.as_str()) {
            out.parameter_ids.entry(p.name.clone()).or_insert(p.object);
        }
    }
    for (k, p, factor) in distances {
        if let Feature::Extrude { distance, .. } = &mut out.features[k] {
            // the side says the sign: the length is the distance without it
            *distance = match (written.contains(p.name.as_str()), p.value < 0.0) {
                (true, false) => p.name.clone(),
                (true, true) => format!("-{}", p.name),
                (false, _) => format!("{} mm", num(p.value.abs() * MM)),
            };
            if factor == 2 {
                *distance = format!("2 * ({distance})");
            }
        }
    }
    for (k,p) in end_offsets {
        out.extrude_ends.get_mut(&k).unwrap().offset=if written.contains(p.name.as_str()){p.name.clone()}else{format!("{} mm",num(p.value*MM))};
        if let Feature::Extrude {distance,..}=&mut out.features[k]{*distance="1 mm".into();}
    }
    for (k,index,p) in fillet_radii {
        if let Feature::Fillet {groups,..}=&mut out.features[k] {
            groups[index].0=if written.contains(p.name.as_str()){p.name.clone()}else{format!("{} mm",num(p.value*MM))};
        }
    }
    let size_expression=|p:&Parameter|if written.contains(p.name.as_str()){p.name.clone()}else{format!("{} mm",num(p.value*MM))};
    for (k,ps) in corner_offsets {if let Feature::CornerAnchor {anchor,..}=&mut out.features[k]{anchor.offsets=ps.map(size_expression);}}
    for (k,ps) in corner_tools {if let Feature::CornerTool {radius,..}=&mut out.features[k]{
        let [a,b,c]=ps.map(size_expression);*radius=format!("2 * (({a}) + ({b}) + ({c}))");
    }}
    for (k,p,second) in chamfer_distances {
        if let Feature::Chamfer {distance,two_distances,..}=&mut out.features[k] {
            if let (Some(two),Some(p))=(two_distances,second) {two.distance=size_expression(p);}
            *distance = if written.contains(p.name.as_str()) { p.name.clone() }
                else { format!("{} mm", num(p.value * MM)) };
        }
    }
    for (k,p) in plane_distances {
        if let Feature::WorkPlane {distance,..} = &mut out.features[k] {
            *distance = if written.contains(p.name.as_str()) {p.name.clone()}
                else {format!("{} mm",num(p.value*MM))};
        }
    }
    for (k, axis, count, length) in pattern_parameters {
        if let Feature::RectangularPattern { axes,.. } = &mut out.features[k] {
            axes[axis].count = if written.contains(count.name.as_str()) { count.name.clone() }
                else { num(count.value).to_string() };
            axes[axis].distance = if written.contains(length.name.as_str()) { length.name.clone() }
                else { format!("{} mm",num(length.value*MM)) };
        }
    }
    out.values = values;
    let own_items:BTreeSet<_>=list.iter().flat_map(|&f|design.refs(f)).filter(|&id|design.group(id)==ITEM).collect();
    let wanted_ids:BTreeSet<_>=wanted.iter().map(|p|p.object).collect();
    let rest=all.iter().filter(|p|p.item.is_some_and(|id|own_items.contains(&id)) && !wanted_ids.contains(&p.object)).count();
    let mut lose = |code: &'static str, count: usize, message: &str| {
        if count > 0 {
            out.losses.push(Loss { code, count, message: message.to_string() });
        }
    };
    lose("sketch-fixed", fixed_sketches, "sketch graphs with unsupported rules keep their source geometry fixed; sketch-rules-unread names each reason");
    lose("parameters-of-sketches", rest, "the parameters of sketch dimensions and of taper angles are not imported: nothing in the design would follow them");
    lose("parameters-unread", unread_parameters, "parameter objects of a layout that is not read");
    lose("sketch-curves-without-length", degenerate, "sketch curves without a length are left out");
    lose("timeline-assembly-features", assembly_features, "component creation and placement are represented by the imported assembly tree; their chronological edit operations remain in the source archive");
    Ok(out)
}

/// The history of the design in the archive `data` (a `.f3d`).
pub fn of_design(data: &[u8]) -> Result<History, Refusal> {
    let (_, meta, bulk) = structure::streams(data).map_err(|e| refusal("streams", "", e.to_string()))?;
    let inputs = Inputs::new(data).ok().map(RefCell::new);
    read_with_inputs(&meta, &bulk, inputs.as_ref())
}

/// Reads separate component histories from one decoded design. No unsupported
/// modelling feature is removed from a selected component's sequence.
pub fn of_components(data: &[u8], components: &[u64]) -> BTreeMap<u64, Result<History, Refusal>> {
    let parse = || {
        let (_, meta, bulk) = structure::streams(data)
            .map_err(|e| refusal("streams", "", e.to_string()))?;
        let meta = structure::meta(&meta).map_err(|e| refusal("streams", "", e))?;
        let design = Design::new(&meta, &bulk).map_err(|e| refusal("streams", "", e))?;
        let inputs = Inputs::new(data).ok().map(RefCell::new);
        let features = feature_list(&design)?;
        let mut grouped: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for feature in features {
            let owner = design.component_of(feature).ok_or_else(|| refusal(
                "feature-owner-unread", "", format!("the component owning feature {feature} is not read")))?;
            grouped.entry(owner).or_default().push(feature);
        }
        Ok::<_, Refusal>(components.iter().map(|&component| {
            let sequence = grouped.remove(&component).unwrap_or_default();
            let history = if sequence.is_empty() {
                Err(refusal("no-features", "", "the component has no feature in the timeline".into()))
            } else {
                read_features(&design, sequence, inputs.as_ref())
            };
            (component, history)
        }).collect())
    };
    parse().unwrap_or_else(|why| components.iter().map(|&c| (c, Err(why.clone()))).collect())
}

/// Reads user parameters independently of unsupported modelling operations. The raw
/// records are retained in the import report, including units not understood by SolidCraft.
pub fn user_parameters(data: &[u8]) -> Result<(History, Vec<Value>), Refusal> {
    let (_, meta, bulk) =
        structure::streams(data).map_err(|e| refusal("streams", "", e.to_string()))?;
    let meta = structure::meta(&meta).map_err(|e| refusal("streams", "", e))?;
    let design = Design::new(&meta, &bulk).map_err(|e| refusal("streams", "", e))?;
    let all: Vec<Parameter> = design
        .of(PARAMETER)
        .into_iter()
        .filter_map(|id| parameter(&design, id))
        .filter(|p| p.item.is_none())
        .collect();
    let raw = all
        .iter()
        .map(|p| {
            json!({
                "name": p.name, "expression": p.expression, "unit": p.unit,
                "internal_value": p.value,
            })
        })
        .collect();
    let mut out = History::default();
    let wanted: Vec<&Parameter> = all.iter().collect();
    (out.params, out.values) = parameters(&wanted, &mut out.losses);
    Ok((out, raw))
}

/// Lossless records of decoded source intent. These are explicitly not live
/// SolidCraft features or driving parameters, and are kept outside the loss report.
pub fn source_archive(data: &[u8]) -> Result<Value, Refusal> {
    let (_, meta, bulk) = structure::streams(data).map_err(|e| refusal("streams", "", e.to_string()))?;
    let meta = structure::meta(&meta).map_err(|e| refusal("streams", "", e))?;
    let design = Design::new(&meta, &bulk).map_err(|e| refusal("streams", "", e))?;
    let parameters: Vec<Value> = design.of(PARAMETER).into_iter().map(|id| {
        match parameter(&design, id) {
            Some(p) => json!({"id": id, "name": p.name, "expression": p.expression,
                "unit": p.unit, "internal_value": p.value, "role": p.role,
                "item": p.item, "user": p.item.is_none(), "status": "source_record"}),
            None => json!({"id": id, "status": "unread", "reason": "parameter layout not supported"}),
        }
    }).collect();
    let timeline: Vec<Value> = feature_list(&design)?.into_iter().enumerate().map(|(index, id)| {
        let class = design.group(id);
        let kind = if class == SKETCH_FEATURE { "Sketch" } else if class == EXTRUDE { "Extrude" }
            else { KINDS.iter().find(|(guid, _)| *guid == class).map_or(class, |(_, name)| *name) };
        json!({"index": index, "id": id, "kind": kind, "class": class,
            "name": named(design.bytes(id), kind, index), "component": design.component_of(id),
            "status": "source_record"})
    }).collect();
    Ok(json!({"format": "fusion-source-history/1", "status": "reference_only",
        "internal_length_unit": "cm", "internal_angle_unit": "rad",
        "parameters": parameters, "timeline": timeline}))
}

#[cfg(test)]
mod tests {
    fn object(id: u64, fields: &[u8]) -> Vec<u8> {
        let mut out = 3u32.to_le_bytes().to_vec();
        out.extend(b"256"); out.extend(id.to_le_bytes()); out.extend(0u32.to_le_bytes());
        out.extend(fields); out
    }

    fn reference(id: u64) -> Vec<u8> {
        [vec![1], id.to_le_bytes().to_vec(), vec![0, 0]].concat()
    }

    #[test]
    fn constant_radius_fillets_use_the_active_sets_in_order_and_require_matching_profiles() {
        let set=|id,profile,radius,weight,index:u32| {
            let mut fields=vec![0,0,0,0,1,0,0,1,0,0];fields.extend(reference(profile));fields.extend([0;23]);
            fields.extend(reference(radius));fields.extend(0u32.to_le_bytes());fields.extend(index.to_le_bytes());
            fields.extend(reference(weight));fields.extend(0u32.to_le_bytes());object(id,&fields)
        };
        let feature=|second_profile| {
            let mut fields=vec![0,1,0,0,0,0];fields.extend(2u32.to_le_bytes());fields.extend(reference(20));fields.extend(reference(21));
            fields.extend([0,0,0,0,1,1,0,0,0,0,0,0,0,0,0]);fields.extend(2u32.to_le_bytes());
            fields.extend(reference(30));fields.extend(reference(second_profile));fields.extend(reference(100));object(10,&fields)
        };
        let bytes:HashMap<_,_>=[(10,feature(31)),(20,set(20,30,40,50,0)),(21,set(21,31,41,51,1)),
            (30,object(30,&[reference(10),reference(100)].concat())),(31,object(31,&[reference(10),reference(100)].concat())),
            (40,object(40,&[])),(41,object(41,&[])),(50,object(50,&[])),(51,object(51,&[])),(100,object(100,&[]))].into();
        let mut design=Design {version:8,objects:bytes.iter().map(|(&id,b)|(id,b.as_slice())).collect(),
            class:[(10,(FILLET,2)),(20,(FILLET_SET,10)),(21,(FILLET_SET,10)),(30,(PROFILE,1)),(31,(PROFILE,1)),
                (40,(ITEM,0)),(41,(ITEM,0)),(50,(ITEM,0)),(51,(ITEM,0)),(100,("E03784ED",0))].into(),ids:bytes.keys().copied().collect()};
        let read=fillet_inputs(&design,10).unwrap();assert_eq!(read.len(),2);assert_eq!((read[1].profile,read[1].radius,read[1].weight),(31,41,51));
        let bad=feature(30);design.objects.insert(10,&bad);assert!(fillet_inputs(&design,10).is_none());
        design.objects.insert(10,&bytes[&10]);let bad=set(21,31,41,51,0);design.objects.insert(21,&bad);
        assert!(fillet_inputs(&design,10).is_none());
        design.objects.insert(21,&bytes[&21]);design.class.insert(20,(FILLET_SET,11));assert!(fillet_inputs(&design,10).is_none());
    }

    #[test]
    fn ordinary_and_bounded_face_recipes_preserve_the_same_explicit_aliases() {
        let make=|label:&str| {
            let mut b=vec![0,0];for n in [1u32,3,1,1,1]{b.extend(n.to_le_bytes());}b.push(b'5');
            for n in [0u32,1,4177,0,0]{b.extend(n.to_le_bytes());}b.extend((label.len() as u32).to_le_bytes());b.extend(label.as_bytes());b.extend(0u32.to_le_bytes());b.extend(u32::MAX.to_le_bytes());object(10,&b)
        };
        for label in ["face_recipe_data","bounded_face_recipe_data","unknown_recipe"] {
            let b=make(label);let d=Design {version:8,objects:[(10,b.as_slice())].into(),class:[(10,("7ACC2A03",3))].into(),ids:[10].into()};
            let names=face_recipe(&d,10);
            if label=="unknown_recipe" {assert!(names.is_none());}else{let names=names.unwrap();assert_eq!(names.len(),1);assert_eq!(names[0].key,"5");assert_eq!(names[0].makers,[4177]);assert_eq!(names[0].instance,0);}
        }
    }

    #[test]
    fn whole_face_extrude_selection_keeps_its_body_and_requires_its_profile_flags() {
        let guid=||{
            let mut out=36u32.to_le_bytes().to_vec();
            for ch in "00000000-0000-0000-0000-000000000001".encode_utf16(){out.extend(ch.to_le_bytes());}out
        };
        let selection=|flag:u32|{
            let mut out=vec![0;4];out.extend(reference(20));out.extend(1u32.to_le_bytes());
            out.extend(guid());out.extend(guid());for n in [2u32,1,1]{out.extend(n.to_le_bytes());}
            out.extend(reference(30));out.extend(1u32.to_le_bytes());out.extend(reference(40));out.extend(flag.to_le_bytes());
            out.extend(reference(70));out.extend(reference(100));object(10,&out)
        };
        let mut body=vec![0,0];body.extend(guid());body.extend([0,1]);body.extend(reference(50));
        body.extend(reference(60));body.extend(object(40,&reference(90)));
        let bytes:HashMap<_,_>=[(10,selection(65)),(20,object(20,&[])),(30,object(30,&[])),
            (40,object(40,&body)),(50,object(50,&[])),(60,object(60,&reference(100))),
            (70,object(70,&reference(100))),(90,object(90,&reference(100))),(100,object(100,&[]))].into();
        let mut design=Design {version:8,objects:bytes.iter().map(|(&id,b)|(id,b.as_slice())).collect(),
            class:[(10,(FACES_PROFILE,3)),(20,("7ACC2A03",3)),(30,("C46D3EEB",0)),(40,("D26351F0",2)),
                (50,("D3937028",19)),(60,(EXTRUDE,8)),(70,(EXTRUDE,8)),(90,("C3423E04",0)),(100,("E03784ED",0))].into(),
            ids:bytes.keys().copied().collect()};
        assert_eq!(face_selection_input(&design,10,70,65),Some((20,50)));
        assert!(face_selection_input(&design,10,60,65).is_none());
        let bad=selection(16);design.objects.insert(10,&bad);
        assert!(face_selection_input(&design,10,70,65).is_none());
        design.class.insert(10,(FACES_PROFILE,3));design.class.insert(70,(SKETCH_FEATURE,0));let supported=selection(33);design.objects.insert(10,&supported);
        assert_eq!(face_selection_input(&design,10,70,33),Some((20,50)));
        assert!(face_selection_input(&design,10,70,65).is_none());
        let target=selection(17);design.objects.insert(10,&target);
        assert!(face_selection_input(&design,10,70,65).is_none());
        assert_eq!(face_selection_input(&design,10,70,17),Some((20,50)));
        design.objects.insert(10,&bytes[&10]);design.class.insert(10,(FACES_PROFILE,4));
        assert!(face_selection_input(&design,10,70,65).is_none());
    }

    #[test]
    fn to_object_header_starts_with_the_extent_before_its_taper_item() {
        let mut fields=vec![0,1,0,0,0,0,0,0,1];
        for n in [2u32,1,1]{fields.extend(n.to_le_bytes());}
        fields.extend([1,1,0,0,0,0,0,0]);
        for v in [0f64,0.,1.]{fields.extend(v.to_le_bytes());}
        fields.extend([0;3]);fields.extend(reference(20));fields.push(0);fields.extend(reference(30));
        let bytes=object(10,&fields);
        let mut design=Design {version:8,objects:[(10,bytes.as_slice())].into(),
            class:[(10,(EXTRUDE,8)),(20,("0897AF07",1)),(30,(ITEM,0))].into(),ids:[10,20,30].into()};
        assert_eq!(extrude_header(&design,10),Some((2,1,1,[0.,0.,1.])));
        let mut bad=bytes.clone();bad[64..72].copy_from_slice(&2f64.to_le_bytes());design.objects.insert(10,&bad);
        assert!(extrude_header(&design,10).is_none());
    }

    #[test]
    fn bounded_face_recipes_read_groups_of_aliases_and_the_explicit_root_group() {
        let mut fields=vec![0,0];for n in [1u32,3,2,2] {fields.extend(n.to_le_bytes());}
        let name=|key:&str,makers:&[u32]|{
            let mut out=(key.len() as u32).to_le_bytes().to_vec();out.extend(key.as_bytes());
            out.extend(0u32.to_le_bytes());out.extend((makers.len() as u32).to_le_bytes());
            for n in makers {out.extend(n.to_le_bytes());}out.extend(0u32.to_le_bytes());out
        };
        fields.extend(name("5",&[4738]));fields.extend(name("9",&[4738,4751,4752]));
        fields.extend(1u32.to_le_bytes());fields.extend(name("3",&[4754]));fields.extend(0u32.to_le_bytes());
        fields.extend(24u32.to_le_bytes());fields.extend(b"bounded_face_recipe_data");
        let root=fields.len();fields.extend(0u32.to_le_bytes());fields.extend(u32::MAX.to_le_bytes());
        let record=object(10,&fields);
        let mut design=Design {version:8,objects:[(10,record.as_slice())].into(),class:[(10,("7ACC2A03",3))].into(),ids:[10].into()};
        let read=face_recipe(&design,10).unwrap();assert_eq!(read.len(),2);assert_eq!(read[1].makers,[4738,4751,4752]);
        let mut other=fields.clone();other[root..root+4].copy_from_slice(&1u32.to_le_bytes());let other=object(10,&other);
        design.objects.insert(10,&other);assert_eq!(face_recipe(&design,10).unwrap()[0].key,"3");
        let mut bad=fields;bad[root..root+4].copy_from_slice(&2u32.to_le_bytes());let bad=object(10,&bad);
        design.objects.insert(10,&bad);assert!(face_recipe(&design,10).is_none());
    }

    #[test]
    fn source_body_identity_comes_from_the_record_not_a_display_name() {
        let mut fields = vec![0,0];fields.extend(36u32.to_le_bytes());
        for ch in "00000000-0000-0000-0000-000000000001".encode_utf16() {fields.extend(ch.to_le_bytes());}
        fields.extend([0,1]);fields.extend(reference(20));fields.extend(reference(30));
        fields.extend(object(10,&reference(40)));
        let record = object(10,&fields);
        let mut design = Design {version:8, objects:[(10,record.as_slice())].into(),
            class:[(10,("D26351F0",2)),(20,("D3937028",19)),(30,(EXTRUDE,8)),(40,("C3423E04",0))].into(),
            ids:[10,20,30,40].into()};
        assert_eq!(body_source(&design,10),Some((20,30)));
        design.class.insert(40,("unknown",0));assert!(body_source(&design,10).is_none());
        design.class.insert(40,("C3423E04",0));design.class.insert(10,("D26351F0",3));
        assert!(body_source(&design,10).is_none());
    }

    #[test]
    fn offset_plane_follows_explicit_geometry_links_not_the_container_owner() {
        let mut feature = vec![0,0,1]; feature.extend(0u32.to_le_bytes()); feature.push(1);
        feature.extend(reference(20)); feature.extend(reference(30));
        for id in [40,50,100] {feature.extend(reference(id));}
        let mut placed = vec![0;36];
        for v in [0f64,1.,0.,0., 0.,0.,1.,1., 1.,0.,0.,0., 0.,0.,0.,1.] {placed.extend(v.to_le_bytes());}
        placed.extend(reference(10)); placed.extend(reference(100));
        let mut frame = vec![0;3];
        for v in [0f64,0.,0.,0.,0.,1.,1.,0.,0.] {frame.extend(v.to_le_bytes());}
        let bytes: HashMap<u64,Vec<u8>> = [
            (10,object(10,&feature)),(20,object(20,&[reference(10),reference(200)].concat())),
            (30,object(30,&placed)),(40,object(40,&[reference(10),reference(100)].concat())),
            (50,object(50,&[reference(51),reference(52),reference(10),reference(100)].concat())),
            (51,object(51,&[vec![0,0],60u64.to_le_bytes().to_vec()].concat())),
            (52,object(52,&frame)),(60,object(60,&reference(300))),
            (100,object(100,&[])),(200,object(200,&reference(100))),(300,object(300,&[]))].into();
        let mut design = Design {version:8, objects:bytes.iter().map(|(&id,b)|(id,b.as_slice())).collect(),
            class:[(10,(WORK_PLANE,2)),(20,("8D424E29",1)),(30,(PLACEMENT,12)),(40,(ITEM,0)),
                (50,("5A1BF548",1)),(51,("90055C05",0)),(52,("CC54ECAD",0)),
                (60,("8D424E29",1)),(100,("E03784ED",0)),(200,("A8635B5F",0)),(300,("2972A3B8",0))].into(),
            ids:bytes.keys().copied().collect()};
        let plane = offset_plane(&design,10).unwrap();
        assert_eq!(plane.geometry,20); assert_eq!(plane.item,40);
        assert_eq!(plane.base,[[0.;3],[0.,0.,1.],[1.,0.,0.]]);
        assert_eq!(plane.current,[[0.,10.,0.],[0.,0.,1.],[1.,0.,0.]]);
        assert_eq!(design.owner(20),Some(200)); assert_eq!(design.owner(30),Some(100));
        design.class.insert(300,("unknown",0));
        assert!(offset_plane(&design,10).is_none());
        design.class.insert(300,("2972A3B8",0)); design.class.insert(52,("CC54ECAD",1));
        assert!(offset_plane(&design,10).is_none());
    }

    #[test]
    fn construction_plane_rebasing_preserves_curve_identity_and_arc_orientation() {
        let target = [[0.,10.,0.],[0.,0.,1.],[1.,0.,0.]];
        let source = [[0.,10.,0.],[1.,0.,0.],[0.,0.,1.]];
        let mut curves = vec![Curve {object:7,primary:Some(81),secondary:Some(91),
            piece:Piece::Line([2.,3.],[4.,5.])},
            Curve {object:8,primary:Some(82),secondary:None,
                piece:Piece::Arc {c:[1.,2.],r:3.,from:0.,sweep:std::f64::consts::FRAC_PI_2}}];
        let before = curves.clone();
        rebase_curves(&mut curves,source,target).unwrap();
        assert_eq!(curves[0].piece,Piece::Line([3.,2.],[5.,4.]));
        assert_eq!((curves[0].object,curves[0].primary,curves[0].secondary),(7,Some(81),Some(91)));
        assert!(matches!(curves[1].piece,Piece::Arc {sweep,..} if sweep<0.));
        for (original,rebased) in before.iter().zip(&curves) {
            for t in [0.,0.25,0.5,1.] {
                let (a,b) = (original.piece.at(t),rebased.piece.at(t));
                for i in 0..3 {
                    let x = source[0][i]+source[1][i]*a[0]+source[2][i]*a[1];
                    let y = target[0][i]+target[1][i]*b[0]+target[2][i]*b[1];
                    assert!((x-y).abs()<1e-9);
                }
            }
        }
        let mut off = source; off[0][1]+=1.;
        assert!(rebase_curves(&mut curves,off,target).is_none());
    }

    #[test]
    fn rectangular_pattern_uses_live_elements_not_stale_cached_body_keys() {
        let mut fields = vec![1]; fields.extend(2u32.to_le_bytes());
        fields.extend(reference(60)); fields.extend(0u32.to_le_bytes()); fields.extend(reference(61));
        fields.extend([0;9]); fields.extend(u32::MAX.to_le_bytes()); fields.extend([0;24]);
        fields.extend(reference(62)); fields.extend(reference(63)); fields.extend([0,0]);
        fields.extend(reference(61)); fields.extend(reference(51)); fields.push(0);
        fields.extend(0u32.to_le_bytes()); // no participants
        for v in [0u32,0,2,1,u32::MAX] {fields.extend(v.to_le_bytes());}
        let mode_at = fields.len(); fields.push(1);
        fields.extend(2u32.to_le_bytes());
        for (key,body) in [(3u64,900u64),(6,901)] {fields.extend(key.to_le_bytes()); fields.extend(body.to_le_bytes());}
        fields.extend(1u32.to_le_bytes()); fields.extend(reference(70));
        for id in [60,10,30] {fields.extend(reference(id));} fields.extend([0;4]);
        let mut axis = vec![0,0]; axis.extend(16u32.to_le_bytes());
        for v in [0f64,0.,0.,0.,-1.,0.] {axis.extend(v.to_le_bytes());} axis.extend(reference(10));
        let bytes: HashMap<u64,Vec<u8>> = [
            (10,object(10,&[reference(50),reference(30),reference(100)].concat())),
            (20,object(20,&reference(100))),
            (30,object(30,&[vec![0,0],1u32.to_le_bytes().to_vec(),reference(40)].concat())),
            (40,object(40,&reference(41))),
            (41,object(41,&[vec![0,0],20u64.to_le_bytes().to_vec()].concat())),
            (50,object(50,&fields)),(51,object(51,&axis)),
            (60,object(60,&reference(10))),(61,object(61,&reference(10))),
            (62,object(62,&reference(10))),(63,object(63,&reference(10))),
            (70,object(70,&[vec![0,0],1u32.to_le_bytes().to_vec(),reference(50)].concat())),
            (100,object(100,&[]))].into();
        let mut design = Design {version:8, objects:bytes.iter().map(|(&id,b)|(id,b.as_slice())).collect(),
            class:[(10,(RECTANGULAR,0)),(20,(EXTRUDE,8)),(30,(PROFILE,1)),(40,("5A1BF548",1)),
                (41,("90055C05",0)),(50,(PATTERN_DATA,3)),(51,(PATTERN_DIRECTION,2)),
                (60,("A085449A",0)),(61,("A085449A",0)),(62,(ITEM,0)),(63,(ITEM,0)),
                (70,("AD719C1A",0)),(100,("E03784ED",0))].into(), ids:bytes.keys().copied().collect()};
        let input = rectangular_input(&design,10).unwrap();
        assert_eq!(input.features,vec![20]); assert_eq!(input.elements,1);
        assert_eq!(input.quantities,[60,61]); assert_eq!(input.distances,[62,63]);
        assert_eq!(input.directions,[[0.,-1.,0.],[1.,0.,0.]]); assert!(input.total_extent);
        let mut spacing = fields.clone(); spacing[mode_at] = 0;
        let spacing = object(50,&spacing); design.objects.insert(50,&spacing);
        assert!(!rectangular_input(&design,10).unwrap().total_extent);
        let mut unknown = fields; unknown[mode_at] = 3;
        let unknown = object(50,&unknown); design.objects.insert(50,&unknown);
        assert!(rectangular_input(&design,10).is_none());
        design.objects.insert(50,&bytes[&50]); design.class.insert(51,(PATTERN_DIRECTION,3));
        assert!(rectangular_input(&design,10).is_none());
    }

    #[test]
    fn tracked_line_and_arc_picks_keep_units_and_refuse_unknown_or_malformed_geometry() {
        let payload = |values: &[f64]| {
            let mut out = vec![0, 0];
            for value in values { out.extend(value.to_le_bytes()); }
            out.extend([0, 0, 0, 1, 0]); out
        };
        let line = object(1, &payload(&[1., 2., 3., 4., 0., 2.]));
        let arc = object(2, &payload(&[0., 0., 0., 0., 0., 1., 1., 0., 0., 2., 0., std::f64::consts::PI]));
        let mut malformed = object(3, &payload(&[0., 0., 0., 0., 0., 1., 1., 0., 0., 2., 0., std::f64::consts::PI])); malformed.pop();
        let unknown = object(4, &payload(&[1., 2., 3., 4., 0., 2.]));
        let design = Design { version: 8, objects: [(1, line.as_slice()), (2, arc.as_slice()), (3, malformed.as_slice()), (4, unknown.as_slice())].into(),
            class: [(1, (TRACKED_LINE, 0)), (2, (TRACKED_CIRCLE, 0)), (3, (TRACKED_CIRCLE, 0)), (4, (TRACKED_LINE, 1))].into(),
            ids: [1,2,3,4].into() };
        assert_eq!(tracked_edge_pick(&design, 1), Some([30.,20.,40.]));
        let p = tracked_edge_pick(&design, 2).unwrap();
        assert!(p[0].abs() < 1e-12 && (p[1]-20.).abs()<1e-12 && p[2].abs()<1e-12);
        assert!(tracked_edge_pick(&design, 3).is_none());
        assert!(tracked_edge_pick(&design, 4).is_none());
    }

    #[test]
    fn chamfer_active_sets_are_not_confused_with_parts_and_require_unique_ownership() {
        let set = |id, item, profile, owner| {
            let mut fields = vec![0,0,1,0,0]; fields.extend(reference(item)); fields.push(0);
            fields.extend(1u32.to_le_bytes()); fields.extend(reference(profile)); fields.extend([0,0]);
            fields.extend(1u32.to_le_bytes()); fields.extend([1,0,0]); fields.extend(reference(90)); fields.push(0);
            fields.extend(reference(owner)); fields.extend(object(id, &reference(91)));
            object(id, &fields)
        };
        let block = [1u32.to_le_bytes().to_vec(), reference(20), 1u32.to_le_bytes().to_vec(), reference(30)].concat();
        let feature = object(10, &[block.clone(), vec![2,0,0,0], reference(20), reference(40)].concat());
        let edge_set = set(20, 40, 30, 10);
        let bytes: HashMap<u64, Vec<u8>> = [(10,feature),(20,edge_set),(30,vec![]),(40,vec![]),(90,vec![]),(91,vec![])].into();
        let mut design = Design { version:8, objects: bytes.iter().map(|(&id,b)| (id,b.as_slice())).collect(),
            class: [(10,(CHAMFER,2)),(20,(CHAMFER_SET,2)),(30,(PROFILE,1)),(40,(ITEM,0)),(90,("6CCF41D5",1)),(91,("3A6D1E62",0))].into(),
            ids: bytes.keys().copied().collect() };
        let inputs = chamfer_inputs(&design, 10).unwrap();
        assert_eq!((inputs.len(), inputs[0].item, inputs[0].edges), (1,40,Some(30)));
        assert!(inputs[0].chain && !inputs[0].flipped);
        let mut two=set(20,40,30,10);
        let (_,p)=structure::header(&two,20).unwrap();
        two[p+2]=0;two[p+3]=1;
        let second=p+5+reference(40).len();
        two.splice(second..second+1,reference(40));
        let mode=second+reference(40).len();two[mode..mode+4].copy_from_slice(&2u32.to_le_bytes());
        design.objects.insert(20,&two);
        let input=chamfer_inputs(&design,10).unwrap().remove(0);
        assert!(!input.chain && input.flipped && input.mode==2 && input.second==Some(40));
        let wrong = set(20,40,30,11); design.objects.insert(20,&wrong);
        assert!(chamfer_inputs(&design,10).is_none());
        design.objects.insert(20, &bytes[&20]);
        let duplicate = object(10,&[block.clone(),block].concat()); design.objects.insert(10,&duplicate);
        assert!(chamfer_inputs(&design,10).is_none());
    }

    #[test]
    fn current_sketch_frame_reads_identity_and_matrix_and_refuses_bad_records() {
        let mut head = 3u32.to_le_bytes().to_vec();
        head.extend(b"333"); head.extend(10u64.to_le_bytes()); head.extend(0u32.to_le_bytes());
        head.extend([0,0]);
        let owner = [vec![0,1], 20u64.to_le_bytes().to_vec(), vec![0,0]].concat();
        let identity = [head.clone(), vec![1], owner.clone()].concat();
        assert_eq!(super::read_current_frame(&identity,10,8).unwrap()[3],0.);
        let m: [f64;16] = [0.,0.,-1.,14.94, -1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,0.,1.];
        let mut matrix = head; matrix.push(0);
        for value in m { matrix.extend(value.to_le_bytes()); }
        matrix.extend(owner);
        assert_eq!(super::read_current_frame(&matrix,10,8),Some(m));
        assert!(super::read_current_frame(&matrix[..matrix.len()-1],10,8).is_none());
        matrix[22..30].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(super::read_current_frame(&matrix,10,8).is_none());
    }
    use super::*;

    #[test]
    fn symmetric_measure_requires_matching_extent_references_and_known_flag() {
        let mut bytes = vec![0; 100];
        let mut reference = vec![1];
        reference.extend_from_slice(&17u64.to_le_bytes());
        reference.extend_from_slice(&[0, 0]);
        bytes[34..45].copy_from_slice(&reference);
        bytes[69..80].copy_from_slice(&reference);
        for flag in [1u32, 2] {
            bytes[81..85].copy_from_slice(&flag.to_le_bytes());
            assert_eq!(symmetric_factor(&bytes, 0), Some(flag));
        }
        bytes[81..85].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(symmetric_factor(&bytes, 0), None);
        bytes[81..85].copy_from_slice(&1u32.to_le_bytes());
        bytes[70] = 99;
        assert_eq!(symmetric_factor(&bytes, 0), None);
        assert_eq!(symmetric_factor(&[], 0), None);
    }

    #[test]
    fn symmetric_extrude_keeps_its_expression_and_total_distance_convention() {
        let h = History { features: vec![Feature::Extrude {
            name: "symmetric".into(), sketch: 0, points: vec![[1.0, 1.0]],
            distance: "2 * (depth)".into(), positive: true, symmetric: true,
            operation: "new_body",
        }], ..History::default() };
        assert_eq!(h.written(1, 1)[0]["extent"], json!({
            "distance": "2 * (depth)", "convention": "total_distance", "direction": "symmetric",
        }));
    }

    #[test]
    fn ownership_follows_containers_and_refuses_cycles_or_missing_links() {
        let link = |id: u64| {
            let mut bytes = vec![0; 20];
            bytes.push(1);
            bytes.extend_from_slice(&id.to_le_bytes());
            bytes.extend_from_slice(&[0, 0]);
            bytes
        };
        let feature = link(20);
        let container = link(30);
        let cycle = link(40);
        let broken = link(999);
        let component = vec![0; 20];
        let objects = [(10, feature.as_slice()), (20, container.as_slice()),
            (30, component.as_slice()), (40, cycle.as_slice()), (50, broken.as_slice())].into();
        let design = Design { version: 8, objects,
            class: [(10, (EXTRUDE, 8)), (20, ("3A6D1E62", 1)),
                (30, ("E03784ED", 1)), (40, (EXTRUDE, 8)), (50, (EXTRUDE, 8))].into(),
            ids: [10, 20, 30, 40, 50].into() };
        assert_eq!(design.component_of(10), Some(30));
        assert_eq!(design.component_of(40), None);
        assert_eq!(design.component_of(50), None);
    }

    fn parameter(name: &str, expression: &str, value: f64, unit: &str) -> Parameter {
        Parameter { object: 0, name: name.into(), expression: expression.into(), value, unit: unit.into(), role: String::new(), item: None }
    }

    #[test]
    fn an_expression_is_kept_when_it_is_numbers_units_names_and_arithmetic() {
        let names: BTreeSet<&str> = ["width", "d1"].into();
        let kept = |text: &str| expression(text, &names).map(|e| e.1);
        assert_eq!(kept("20 mm"), Some(vec![]));
        assert_eq!(kept("2.5 in + 1 cm"), Some(vec![]));
        assert_eq!(kept("( width - 2 * d1 ) / 2"), Some(vec!["width".to_string(), "d1".to_string()]));
        assert_eq!(kept("-d1"), Some(vec!["d1".to_string()]));
        // a name that is not a parameter written, a function, a unit SolidCraft may read
        // another way, two values in a row, no value
        for text in ["height / 2", "sqrt(d1)", "5 mil", "2 3", "d1 mm", "1e3 mm", "3.", "", "d1 ^ 2", "mm"] {
            assert_eq!(kept(text), None, "{text}");
        }
    }

    #[test]
    fn a_parameter_name_another_component_has_gets_a_name_of_its_own() {
        let mut h = History {
            params: vec![
                json!({ "name": "d1", "expr": "2.5 mm", "unit": "mm" }),
                json!({ "name": "d11", "expr": "( d1 + d1_2 ) / 2 - 1 mm", "unit": "mm" }),
                json!({ "name": "d1_2", "expr": "d1 * 2", "unit": "mm" }),
            ],
            values: vec![("d1".into(), 2.5), ("d11".into(), 2.75), ("d1_2".into(), 5.0)],
            features: vec![Feature::Extrude { name: "Extrude1".into(), sketch: 0, points: vec![], distance: "-d1".into(), positive: true, symmetric: false, operation: "new_body" }],
            losses: Vec::new(),
            parameter_ids: BTreeMap::new(),
            sketch_planes: BTreeMap::new(),sketch_faces:BTreeMap::new(),
            body_sources: BTreeMap::new(),
            extrude_ends:BTreeMap::new(),extrude_profiles:BTreeMap::new(),
            chamfer_batches:BTreeMap::new(),chamfer_sizes:BTreeMap::new(),compound_corners:BTreeMap::new(),
        };
        let mut taken: BTreeSet<String> = ["d1".to_string(), "width".to_string()].into();
        h.distinct(&mut taken);
        // d1 is taken, and so is d1_2 by this history itself
        assert_eq!(h.params, vec![
            json!({ "name": "d1_3", "expr": "2.5 mm", "unit": "mm" }),
            json!({ "name": "d11", "expr": "( d1_3 + d1_2 ) / 2 - 1 mm", "unit": "mm" }),
            json!({ "name": "d1_2", "expr": "d1_3 * 2", "unit": "mm" }),
        ]);
        assert_eq!(h.values[0].0, "d1_3");
        assert!(matches!(&h.features[0], Feature::Extrude { distance, .. } if distance == "-d1_3"));
        assert_eq!((h.losses[0].code, h.losses[0].count), ("parameter-renamed", 1));
        let all: Vec<&str> = taken.iter().map(String::as_str).collect();
        assert_eq!(all, ["d1", "d11", "d1_2", "d1_3", "width"]);
        // nothing taken: nothing changes
        let before = h.clone();
        h.distinct(&mut BTreeSet::new());
        assert_eq!(h, before);
    }

    #[test]
    fn source_parameter_identity_is_shared_across_component_histories_only() {
        let original = History {
            params: vec![
                json!({"name": "width", "expr": "20 mm", "unit": "mm"}),
                json!({"name": "depth", "expr": "width / 2", "unit": "mm"}),
            ],
            parameter_ids: [("width".into(), 70), ("depth".into(), 71)].into(),
            values: vec![("width".into(), 20.0), ("depth".into(), 10.0)],
            features: vec![Feature::Extrude { name: "Extrude1".into(), sketch: 0,
                points: vec![], distance: "depth".into(), positive: true,
                symmetric: false, operation: "new_body" }],
            ..History::default()
        };
        let mut names = ParameterNames::default();
        let mut first = original.clone();
        first.in_design(0, &mut names);
        let mut shared = original.clone();
        shared.in_design(0, &mut names);
        assert_eq!(shared, first);

        // Same ids, names, expressions and values in a different F3Z member are
        // independent. Both the dependent expression and feature must be rebound.
        let mut other_design = original.clone();
        other_design.in_design(1, &mut names);
        assert_eq!(other_design.params[0]["name"], "width_2");
        assert_eq!(other_design.params[1]["expr"], "width_2 / 2");
        assert_eq!(other_design.parameter_ids["width_2"], 70);
        assert!(matches!(&other_design.features[0], Feature::Extrude { distance, .. } if distance == "depth_2"));
        let mut other_shared = original.clone();
        other_shared.in_design(1, &mut names);
        assert_eq!(other_shared.params, other_design.params);

        // Equal values/names alone, without the same object id, are insufficient.
        let mut other_object = original.clone();
        other_object.parameter_ids.insert("width".into(), 80);
        other_object.parameter_ids.insert("depth".into(), 81);
        other_object.in_design(0, &mut names);
        assert_eq!(other_object.params[0]["name"], "width_3");
        assert_eq!(other_object.params[1]["expr"], "width_3 / 2");

        // A conflicting decode of the same id cannot silently merge definitions.
        let mut conflict = original.clone();
        conflict.params[0]["expr"] = json!("30 mm");
        conflict.in_design(0, &mut names);
        assert_eq!(conflict.params[0]["name"], "width_4");
    }

    #[test]
    fn parameters_come_in_mm_and_degrees_each_before_those_that_name_it() {
        let all = [
            parameter("half", "width / 2", 1.0, "mm"),
            parameter("width", "20 mm", 2.0, "mm"),
            parameter("angle", "pi / 4", std::f64::consts::FRAC_PI_4, "deg"),
            parameter("count", "3", 3.0, ""),
            parameter("note", "'text'", 0.0, "Text"),
            parameter("mm", "1 mm", 0.1, "mm"),
            parameter("width", "1 mm", 0.1, "mm"),
            parameter("face", "2 mm * 2 mm", 0.04, "mm^2"),
        ];
        let wanted: Vec<&Parameter> = all.iter().collect();
        let mut losses = Vec::new();
        let (params, values) = parameters(&wanted, &mut losses);
        assert_eq!(params, vec![
            json!({ "name": "width", "expr": "20 mm", "unit": "mm" }),
            json!({ "name": "half", "expr": "width / 2", "unit": "mm" }),
            json!({ "name": "angle", "expr": "45 deg", "unit": "deg" }),
            json!({ "name": "count", "expr": "3", "unit": "" }),
        ]);
        let quarter = std::f64::consts::FRAC_PI_4;
        assert_eq!(values, vec![("width".to_string(), 20.0), ("half".to_string(), 10.0), ("angle".to_string(), quarter), ("count".to_string(), 3.0)]);
        let lost: Vec<(&str, usize)> = losses.iter().map(|l| (l.code, l.count)).collect();
        assert_eq!(lost, vec![("parameter-text", 1), ("parameter-name", 2), ("parameter-unit", 1), ("parameter-value", 1)]);
    }

    #[test]
    fn live_feature_parameters_keep_transitive_model_parameter_expressions() {
        let all = [parameter("depth", "pitch * count", 2.4, "mm"),
            parameter("pitch", "base * 2", 0.2, "mm"),
            parameter("base", "1 mm", 0.1, "mm"),
            parameter("count", "12", 12.0, "")];
        let mut wanted = vec![&all[0]];
        include_dependencies(&all, &mut wanted);
        let mut losses = Vec::new();
        let (params, _) = parameters(&wanted, &mut losses);
        let position = |name: &str| params.iter().position(|p| p["name"] == name).unwrap();
        assert_eq!(params[position("depth")]["expr"], "pitch * count");
        assert_eq!(params[position("pitch")]["expr"], "base * 2");
        assert!(position("base") < position("pitch"));
        assert!(position("pitch") < position("depth"));
        assert!(position("count") < position("depth"));
        assert!(losses.is_empty());
    }

    #[test]
    fn the_features_are_written_with_their_ids_in_the_component() {
        let h = History {
            features: vec![
                Feature::Sketch { name: "Sketch1".into(), plane: Some([[0.0, 0.0, 5.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]]), sketch: json!({ "points": [] }) },
                Feature::Extrude { name: "Extrude1".into(), sketch: 0, points: vec![[1.0, 2.0]], distance: "5 mm".into(), positive: false, symmetric: false, operation: "cut" },
            ],
            ..History::default()
        };
        let written = h.written(10, 3);
        assert_eq!(written[0], json!({ "type": "sketch", "id": 10, "name": "Sketch1", "component": 3, "sketch": { "points": [] },
            "plane": { "type": "custom", "plane": { "origin": [0.0, 0.0, 5.0], "x_dir": [1.0, 0.0, 0.0], "y_dir": [0.0, 0.0, -1.0] } } }));
        assert_eq!(written[1], json!({ "type": "extrude", "id": 11, "name": "Extrude1", "sketch": 10, "component": 3, "operation": "cut",
            "profiles": { "type": "points", "points": [[1.0, 2.0]] },
            "extent": { "distance": "5 mm", "convention": "total_distance", "direction": "negative" } }));
        assert_eq!(h.sketches(), 1);
    }

    #[test]
    fn streams_that_are_not_a_design_are_refused_by_name() {
        assert_eq!(read(b"", b"").unwrap_err().code, "streams");
        assert_eq!(of_design(b"not a zip").unwrap_err().code, "streams");
        assert_eq!(user_parameters(b"not a zip").unwrap_err().code, "streams");
    }
}
