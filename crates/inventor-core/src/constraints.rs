//! The constraints of an assembly and what they refer to (docs/inventor/FORMAT.md section 8,
//! "Constraints and joints"; docs/inventor/MAPPING.md "Assemblies: constraints"). A reader: for each
//! constraint its kind, value, flags and sides; for each side the occurrence path, the copy
//! of the geometry the assembly keeps (in the coordinates of the document that owns it) and
//! the name of the entity it copies; the entity found by that name in a part's stored solid
//! ([`brep::named`]); and how far the placed sides are from what the constraint asks.
//! Nothing is written into a design here.

use std::collections::HashMap;

use crate::brep::{Curve, Named, Surface};
use crate::container::{Cursor, RawNode};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};
use crate::layouts::{self, ConstraintLayout};
use crate::occurrences::Placement;

/// The node types of a constraint and the one kind each may hold (none: any).
pub const TYPES: [(&str, Option<u8>); 11] = [
    ("4e86f047", None),
    ("4e86f048", Some(1)),
    ("4e86f04a", Some(2)),
    ("4e86f04b", Some(3)),
    ("b2d4290f", Some(5)),
    ("5b10bf5b", Some(4)),
    ("668bf010", Some(6)),
    ("668bf011", Some(7)),
    ("49164ea0", Some(9)),
    ("1e9612ba", Some(11)),
    ("fa0306f9", Some(12)),
];
pub const GROUP: &str = "572dbc7c";
pub const SIDE: &str = "b91fce52";
pub const SIDE_IMATE: &str = "1caefc09";
/// A side with one more reference: of tangent and transitional constraints.
pub const SIDE_MORE: &str = "f2c761b8";
pub const HOLDER: &str = "258ec6e1";
pub const PARAMETER: &str = "90874d26";
pub const CONTEXT: &str = "375eaee5";
pub const NAME_TABLE: &str = "cce92042";
pub const LABEL: &str = "2b48a42b";

/// Flag bits of a constraint node's header.
pub const SUPPRESSED: u32 = 0x100;
pub const TURNED: [u32; 2] = [0x40_0000, 0x80_0000];
/// Insert: opposed; angle: undirected.
pub const OPPOSED: u32 = 0x100_0000;
/// Angle: the third side is the reference vector.
pub const EXPLICIT: u32 = 0x200_0000;
pub const FROM_IMATES: u32 = 0x10_0000;

/// How far two lengths (mm) and two angles (radians) may differ and count as equal.
pub const LENGTH: f64 = 1e-4;
pub const ANGLE: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mate,
    Flush,
    Angle,
    Tangent,
    Insert,
    MotionRotation,
    MotionRotationTranslation,
    Transitional,
    Symmetry,
    JointRotational,
    JointSlider,
    JointRigid,
    JointBall,
    JointCylindrical,
    JointPlanar,
    /// Kind 11: geometry of one part projected into a sketch of another (an adaptive part).
    ProjectedReference,
    /// Kind 12: what an add-in keeps between two pieces of geometry.
    AddInAssociation,
    Unknown(u8),
}

impl Kind {
    pub fn of(byte: u8) -> Kind {
        match byte {
            1 => Kind::Mate,
            2 => Kind::Flush,
            3 => Kind::Angle,
            4 => Kind::Tangent,
            5 => Kind::Insert,
            6 => Kind::MotionRotation,
            7 => Kind::MotionRotationTranslation,
            9 => Kind::Transitional,
            11 => Kind::ProjectedReference,
            12 => Kind::AddInAssociation,
            14 => Kind::JointRotational,
            15 => Kind::JointSlider,
            16 => Kind::JointRigid,
            17 => Kind::JointBall,
            18 => Kind::JointCylindrical,
            19 => Kind::JointPlanar,
            20 => Kind::Symmetry,
            other => Kind::Unknown(other),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Kind::Mate => "mate".into(),
            Kind::Flush => "flush".into(),
            Kind::Angle => "angle".into(),
            Kind::Tangent => "tangent".into(),
            Kind::Insert => "insert".into(),
            Kind::MotionRotation => "motion rotation".into(),
            Kind::MotionRotationTranslation => "motion rotation-translation".into(),
            Kind::Transitional => "transitional".into(),
            Kind::Symmetry => "symmetry".into(),
            Kind::JointRotational => "joint rotational".into(),
            Kind::JointSlider => "joint slider".into(),
            Kind::JointRigid => "joint rigid".into(),
            Kind::JointBall => "joint ball".into(),
            Kind::JointCylindrical => "joint cylindrical".into(),
            Kind::JointPlanar => "joint planar".into(),
            Kind::ProjectedReference => "projected reference".into(),
            Kind::AddInAssociation => "add-in association".into(),
            Kind::Unknown(n) => format!("unknown {n}"),
        }
    }

    pub fn is_joint(&self) -> bool {
        matches!(
            self,
            Kind::JointRotational
                | Kind::JointSlider
                | Kind::JointRigid
                | Kind::JointBall
                | Kind::JointCylindrical
                | Kind::JointPlanar
        )
    }

    /// The word of the default browser name (`Mate:1`), for the kinds it was seen on.
    fn word(&self) -> Option<&'static str> {
        Some(match self {
            Kind::Mate => "Mate",
            Kind::Flush => "Flush",
            Kind::Angle => "Angle",
            Kind::Tangent => "Tangent",
            Kind::Insert => "Insert",
            Kind::JointRotational => "Rotational",
            Kind::JointSlider => "Slider",
            Kind::JointRigid => "Rigid",
            Kind::JointBall => "Ball",
            Kind::JointCylindrical => "Cylindrical",
            Kind::JointPlanar => "Planar",
            _ => return None,
        })
    }
}

/// What a parameter of a constraint measures (the low byte of its role).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Stored in cm, given in mm.
    Length,
    /// Stored in radians, given in degrees.
    Angle,
    Ratio,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    /// Low byte: 3 length, 4 angle, 5 ratio. High byte: 0 the value, 1 the lower and 2 the
    /// upper limit, more for joints.
    pub role: u16,
    pub name: String,
    pub unit: Unit,
    /// mm, degrees or a ratio.
    pub value: f64,
    /// As stored: cm, radians or the ratio.
    pub stored: f64,
}

/// A copy of a piece of geometry, mm, in the coordinates of the document that owns it (or,
/// placed, of the assembly). Normals and directions are unit vectors.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Plane {
        origin: V3,
        normal: V3,
    },
    Line {
        point: V3,
        direction: V3,
    },
    Direction(V3),
    Point(V3),
    Circle {
        centre: V3,
        normal: V3,
        radius: f64,
    },
    Cylinder {
        point: V3,
        axis: V3,
        radius: f64,
    },
    /// The frame of a joint's side: where its origin stands and where its x, y and z look
    /// (the columns of the rotation).
    Frame(Placement),
    /// A side of a projected reference: its id and its curves. Side 1's are in the source
    /// part's coordinates, side 2's in those of the sketch that holds them.
    Curves {
        id: [u8; 16],
        curves: Vec<RefCurve>,
    },
    /// A copy that is not decoded: what it is (`cone`, `sphere`, `torus`) or its node type.
    Other(String),
}

/// A curve of a projected reference (FORMAT.md "Kind 11"), mm.
#[derive(Debug, Clone, PartialEq)]
pub enum RefCurve {
    Point(V3),
    /// From `start` along `vector` to its end.
    Segment {
        start: V3,
        vector: V3,
    },
    /// A circle, or its arc between the angles `from` and `to` (radians) about `normal`.
    Circle {
        centre: V3,
        normal: V3,
        radius: f64,
        from: f64,
        to: f64,
    },
    /// An ellipse or a spline: not decoded.
    Other(&'static str),
}

impl RefCurve {
    pub fn placed(&self, p: &Placement) -> RefCurve {
        match self {
            RefCurve::Point(q) => RefCurve::Point(p.apply(*q)),
            RefCurve::Segment { start, vector } => RefCurve::Segment {
                start: p.apply(*start),
                vector: turn(p, *vector),
            },
            RefCurve::Circle {
                centre,
                normal,
                radius,
                from,
                to,
            } => RefCurve::Circle {
                centre: p.apply(*centre),
                normal: turn(p, *normal),
                radius: *radius,
                from: *from,
                to: *to,
            },
            RefCurve::Other(what) => RefCurve::Other(what),
        }
    }
}

fn turn(p: &Placement, v: V3) -> V3 {
    sub(p.apply(v), p.translation)
}

impl Geometry {
    pub fn kind(&self) -> &str {
        match self {
            Geometry::Plane { .. } => "plane",
            Geometry::Line { .. } => "line",
            Geometry::Direction(_) => "direction",
            Geometry::Point(_) => "point",
            Geometry::Circle { .. } => "circle",
            Geometry::Cylinder { .. } => "cylinder",
            Geometry::Frame(_) => "frame",
            Geometry::Curves { .. } => "curves",
            Geometry::Other(what) => what,
        }
    }

    /// The geometry where `p` puts it.
    pub fn placed(&self, p: &Placement) -> Geometry {
        match self {
            Geometry::Plane { origin, normal } => Geometry::Plane {
                origin: p.apply(*origin),
                normal: turn(p, *normal),
            },
            Geometry::Line { point, direction } => Geometry::Line {
                point: p.apply(*point),
                direction: turn(p, *direction),
            },
            Geometry::Direction(d) => Geometry::Direction(turn(p, *d)),
            Geometry::Point(q) => Geometry::Point(p.apply(*q)),
            Geometry::Circle {
                centre,
                normal,
                radius,
            } => Geometry::Circle {
                centre: p.apply(*centre),
                normal: turn(p, *normal),
                radius: *radius,
            },
            Geometry::Cylinder {
                point,
                axis,
                radius,
            } => Geometry::Cylinder {
                point: p.apply(*point),
                axis: turn(p, *axis),
                radius: *radius,
            },
            Geometry::Frame(f) => Geometry::Frame(p.then(f)),
            Geometry::Curves { id, curves } => Geometry::Curves {
                id: *id,
                curves: curves.iter().map(|c| c.placed(p)).collect(),
            },
            Geometry::Other(what) => Geometry::Other(what.clone()),
        }
    }

    /// With its normal or direction reversed.
    fn turned(&self) -> Geometry {
        let back = |v: V3| mul(v, -1.0);
        match self {
            Geometry::Plane { origin, normal } => Geometry::Plane {
                origin: *origin,
                normal: back(*normal),
            },
            Geometry::Line { point, direction } => Geometry::Line {
                point: *point,
                direction: back(*direction),
            },
            Geometry::Direction(d) => Geometry::Direction(back(*d)),
            Geometry::Circle {
                centre,
                normal,
                radius,
            } => Geometry::Circle {
                centre: *centre,
                normal: back(*normal),
                radius: *radius,
            },
            other => other.clone(),
        }
    }

    /// The normal or direction, for the kinds that have one.
    fn direction(&self) -> Option<V3> {
        match self {
            Geometry::Plane { normal: d, .. }
            | Geometry::Line { direction: d, .. }
            | Geometry::Direction(d) => Some(*d),
            Geometry::Circle { normal, .. } => Some(*normal),
            Geometry::Cylinder { axis, .. } => Some(*axis),
            _ => None,
        }
    }
}

/// The name of a face as the part's name entries and its stored solid give it.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceName {
    /// Made from a sketch entity: `NMx_Generated_Brep_tag` or (`sweep`)
    /// `NMx_Sweep_Generated_Brep_tag`.
    /// `NMx_Sweep_Generated_Brep_tag`: the sketch entity, a second number and the kind.
    Generated {
        sweep: bool,
        makers: Vec<(i32, i32)>,
        entity: u32,
        second: u32,
        kind: u32,
    },
    /// The wall of a hole: `NMx_Hole_Brep_tag`.
    Hole {
        makers: Vec<(i32, i32)>,
        a: u32,
        b: u32,
    },
    /// `NMx_edge_blend_tag`.
    EdgeBlend { makers: Vec<(i32, i32)>, key: u32 },
    /// `NMx_blend_tag`.
    Blend {
        makers: Vec<(i32, i32)>,
        a: u32,
        keys: Vec<u32>,
    },
    /// A face a shell feature made: `NMx_shell_face_tag` (key, two numbers).
    Shell {
        makers: Vec<(i32, i32)>,
        key: u32,
        a: u32,
        b: u32,
    },
    /// A face of a sheet-metal flange: `NMx_flange_tag` (three numbers and its flags).
    Flange {
        makers: Vec<(i32, i32)>,
        numbers: [u32; 4],
    },
    /// A face of an imported solid: `NMx_Import_Brep_tag` (its numbers as they stand).
    Imported {
        makers: Vec<(i32, i32)>,
        numbers: Vec<i32>,
    },
    /// An entry type that is not decoded.
    Other(String),
}

/// The name of an edge: the faces it lies between.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeName {
    pub faces: Vec<FaceName>,
    /// Of an edge named by a sketch entity: its makers, the entity and the kind (10 the end,
    /// 2 the start of what the entity swept, 18 swept by a sketch point).
    pub swept: Option<(Vec<(i32, i32)>, u32, u32)>,
}

/// What of the entity a copy holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Of {
    /// The surface of a face (plane, cylinder, cone, sphere, torus).
    Face,
    /// The axis of a round face.
    AxisOfFace,
    DirectionOfFace,
    /// The circle or line of an edge.
    Edge,
    DirectionOfEdge,
    /// A point on an edge at this share of its length (0 also: the centre of a circle).
    PointOnEdge(f64),
}

/// Which entity a geometry copy stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum Entity {
    Face {
        of: Of,
        name: FaceName,
    },
    Edge {
        of: Of,
        name: EdgeName,
    },
    /// Work or origin geometry: of the assembly itself (`own`) or of the document at the end
    /// of the path; the `index` of the feature.
    Work {
        own: bool,
        index: Option<u32>,
        what: &'static str,
    },
    /// What an iMate of the document at the end of the path defines; the iMate's name.
    IMate {
        name: String,
    },
    /// No proxy, or one that is not decoded: why.
    Unknown(String),
}

impl Entity {
    pub fn text(&self) -> &'static str {
        match self {
            Entity::Face { .. } => "face",
            Entity::Edge { .. } => "edge",
            Entity::Work { .. } => "work geometry",
            Entity::IMate { .. } => "imate",
            Entity::Unknown(_) => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    /// The side node's type: [`SIDE`], [`SIDE_IMATE`] or [`SIDE_MORE`].
    pub side_type: String,
    /// The occurrence ids from the opened assembly down to the document that owns the
    /// geometry; empty for geometry of the assembly itself.
    pub path: Vec<u32>,
    pub geometry: Geometry,
    pub entity: Entity,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub node: u32,
    pub node_type: String,
    pub index: u32,
    pub kind: Kind,
    /// The name the browser shows; none for a kind whose default name was not seen.
    pub name: Option<String>,
    /// Whether the name is the user's (the label holds it).
    pub renamed: bool,
    pub number: u32,
    /// The header's flags.
    pub flags: u32,
    /// The byte and the bits after the lists (limits in use, ...).
    pub state: (u8, u32),
    pub parameters: Vec<Parameter>,
    pub sides: Vec<Side>,
    /// An add-in association: the text its node ends with (the add-in's id).
    pub owner: Option<String>,
}

impl Constraint {
    pub fn suppressed(&self) -> bool {
        self.flags & SUPPRESSED != 0
    }
    pub fn turned(&self, side: usize) -> bool {
        side < 2 && self.flags & TURNED[side] != 0
    }
    /// The parameter with the given high byte of the role (0 the value, 1 lower, 2 upper limit).
    pub fn parameter(&self, part: u8) -> Option<&Parameter> {
        self.parameters
            .iter()
            .find(|p| (p.role >> 8) as u8 == part && self.kind_has_value())
    }
    fn kind_has_value(&self) -> bool {
        !self.kind.is_joint()
    }
    /// The parameter with exactly this role.
    pub fn role(&self, role: u16) -> Option<&Parameter> {
        self.parameters.iter().find(|p| p.role == role)
    }
    /// A joint: its two frames are flipped against each other (z against z); else aligned.
    pub fn joint_flipped(&self) -> bool {
        self.state.1 & JOINT_FLIPPED != 0
    }
    /// A joint's gap along z (mm): of every kind but cylindrical and ball.
    pub fn joint_gap(&self) -> f64 {
        self.role(ROLE_GAP).map_or(0.0, |p| p.value)
    }
    /// A joint's limits of its angle (`angular`) or its slide: the two ends as stored (degrees
    /// or mm, in no order) and which of them is in use.
    pub fn joint_limits(&self, angular: bool) -> Option<JointLimits> {
        let (roles, bits) = if angular {
            (ROLE_ANGLE_LIMITS, JOINT_ANGLE_LIMITS)
        } else {
            (ROLE_SLIDE_LIMITS, JOINT_SLIDE_LIMITS)
        };
        let (start, end) = (self.role(roles[0])?.value, self.role(roles[1])?.value);
        let in_use = [self.state.1 & bits[0] != 0, self.state.1 & bits[1] != 0];
        (in_use[0] || in_use[1]).then_some(JointLimits { start, end, in_use })
    }
}

/// The bits of a joint's u32 after its lists: flipped; the start and the end of its angular
/// limits in use; of its linear limits.
pub const JOINT_FLIPPED: u32 = 0x200;
pub const JOINT_ANGLE_LIMITS: [u32; 2] = [0x10, 0x20];
pub const JOINT_SLIDE_LIMITS: [u32; 2] = [0x80, 0x100];
/// The roles of a joint's parameters: the gap along z, the angle about z, the slide; the
/// start and end of the angle's limits and of the slide's.
pub const ROLE_GAP: u16 = 0x0003;
pub const ROLE_ANGLE: u16 = 0x0304;
pub const ROLE_SLIDE: u16 = 0x0603;
pub const ROLE_ANGLE_LIMITS: [u16; 2] = [0x0404, 0x0504];
pub const ROLE_SLIDE_LIMITS: [u16; 2] = [0x0703, 0x0803];

/// The limits of one freedom of a joint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointLimits {
    pub start: f64,
    pub end: f64,
    /// Whether the start and the end are in use.
    pub in_use: [bool; 2],
}

/// The constraints of an assembly, and the nodes of a constraint type that do not read:
/// (node, type, why).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Read {
    pub constraints: Vec<Constraint>,
    pub unread: Vec<(u32, String, String)>,
}

// ---- bytes ------------------------------------------------------------------------------

struct R<'a>(Cursor<'a>);

impl<'a> R<'a> {
    fn at(data: &'a [u8], pos: usize) -> R<'a> {
        R(Cursor { data, pos })
    }
    fn u8(&mut self) -> Option<u8> {
        self.0.u8().ok()
    }
    fn u16(&mut self) -> Option<u16> {
        self.0.u16().ok()
    }
    fn u32(&mut self) -> Option<u32> {
        self.0.u32().ok()
    }
    fn f64(&mut self) -> Option<f64> {
        self.0.f64().ok()
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.0.skip(n).ok()
    }
    fn reference(&mut self) -> Option<u32> {
        self.u32().map(|v| v & 0x7FFF_FFFF)
    }
    fn text16(&mut self) -> Option<String> {
        self.0.text16().ok()
    }
    fn v3(&mut self) -> Option<V3> {
        Some([self.f64()?, self.f64()?, self.f64()?])
    }
    /// The head of a list: how many entries follow.
    fn list_head(&mut self) -> Option<usize> {
        let kind = self.u16()?;
        self.u16()?;
        let count = self.u32()? as usize;
        if count > 100_000 {
            return None;
        }
        if count > 0 {
            self.skip(match kind {
                2 | 6 => 8,
                8 => 4,
                _ => 0,
            })?;
        }
        Some(count)
    }
    fn list(&mut self) -> Option<Vec<u32>> {
        (0..self.list_head()?).map(|_| self.reference()).collect()
    }
    fn pairs(&mut self) -> Option<Vec<(i32, i32)>> {
        (0..self.list_head()?)
            .map(|_| Some((self.u32()? as i32, self.u32()? as i32)))
            .collect()
    }
    /// Header A: (first attribute, flags, index).
    fn head(&mut self, l: &ConstraintLayout) -> Option<(u32, u32, u32)> {
        self.skip(6)?;
        let first = self.reference()?;
        let flags = self.u32()?;
        self.skip(l.content_pad)?;
        self.reference()?;
        Some((first, flags, self.u32()?))
    }
}

struct Nodes<'a> {
    nodes: &'a [RawNode],
    layout: ConstraintLayout,
}

impl<'a> Nodes<'a> {
    fn get(&self, number: u32) -> Option<&'a RawNode> {
        let n = self.nodes.get((number as usize).checked_sub(1)?)?;
        (n.number == number).then_some(n)
    }
    fn of_type(&self, number: u32, type_id: &str) -> Option<&'a RawNode> {
        self.get(number).filter(|n| n.type_id == type_id)
    }
}

fn floats_back<const N: usize>(b: &[u8], back: usize) -> Option<[f64; N]> {
    let mut r = R::at(b, b.len().checked_sub(back)?);
    let mut out = [0.0; N];
    for v in out.iter_mut() {
        *v = r.f64()?;
        if !v.is_finite() {
            return None;
        }
    }
    Some(out)
}

const MM: f64 = layouts::ASSEMBLY_MM_PER_UNIT;

/// The copies of a projected reference's sides: the sketch's curves, an edge of the source,
/// several edges, other geometry of the source.
pub const CURVE_COPIES: [&str; 4] = ["f076940a", "76cf355f", "f076940b", "ead04921"];
pub const CURVE: &str = "8b253ef4";

/// The id and the curves of a projected reference's copy, its id at `at`.
fn curves(nodes: &Nodes<'_>, node: &RawNode, at: usize) -> Option<Geometry> {
    let l = &nodes.layout;
    let id: [u8; 16] = node.data.get(at..at + 16)?.try_into().ok()?;
    let mut r = R::at(&node.data, at + 16);
    let mm = |v: V3| mul(v, MM);
    let curves = r
        .list()?
        .into_iter()
        .map(|n| {
            let c = nodes.of_type(n, CURVE)?;
            let mut r = R::at(&c.data, 22 + l.content_pad + l.header_pad);
            Some(match r.u32()? {
                layouts::CURVE_POINT => RefCurve::Point(mm(r.v3()?)),
                layouts::CURVE_SEGMENT => RefCurve::Segment {
                    start: mm(r.v3()?),
                    vector: mm(r.v3()?),
                },
                layouts::CURVE_CIRCLE => {
                    let (centre, normal) = (mm(r.v3()?), unit(r.v3()?)?);
                    r.v3()?;
                    RefCurve::Circle {
                        centre,
                        normal,
                        radius: r.f64()? * MM,
                        from: r.f64()?,
                        to: r.f64()?,
                    }
                }
                layouts::CURVE_ELLIPSE => RefCurve::Other("ellipse"),
                layouts::CURVE_SPLINE => RefCurve::Other("spline"),
                _ => RefCurve::Other("curve"),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Geometry::Curves { id, curves })
}

/// The copy in `node` and the path of its context.
fn copy(nodes: &Nodes<'_>, node: &RawNode) -> (Geometry, Vec<u32>) {
    let b = &node.data;
    let l = &nodes.layout;
    let start = 22 + l.content_pad + l.header_pad;
    let mm = |v: [f64; 3]| mul(v, MM);
    let geometry = match node.type_id.as_str() {
        "ce52df42" => floats_back::<9>(b, layouts::COPY_PLANE_BACK).and_then(|v| {
            let normal = unit(cross([v[3], v[4], v[5]], [v[6], v[7], v[8]]))?;
            Some(Geometry::Plane {
                origin: mm([v[0], v[1], v[2]]),
                normal,
            })
        }),
        "8ef06c89" => floats_back::<6>(b, layouts::COPY_LINE_BACK).and_then(|v| {
            Some(Geometry::Line {
                point: mm([v[0], v[1], v[2]]),
                direction: unit([v[3], v[4], v[5]])?,
            })
        }),
        "ce52df40" => floats_back::<3>(b, layouts::COPY_DIRECTION_BACK)
            .and_then(|v| Some(Geometry::Direction(unit(v)?))),
        "ce52df3e" => R::at(b, start + 12 + l.extra)
            .v3()
            .filter(|v| v.iter().all(|x| x.is_finite()))
            .map(|v| Geometry::Point(mm(v))),
        "9e43716a" => floats_back::<10>(b, layouts::COPY_CIRCLE_BACK).and_then(|v| {
            Some(Geometry::Circle {
                centre: mm([v[0], v[1], v[2]]),
                normal: unit([v[3], v[4], v[5]])?,
                radius: v[9] * MM,
            })
        }),
        "4116da9e" => floats_back::<7>(b, layouts::COPY_CYLINDER_BACK).and_then(|v| {
            Some(Geometry::Cylinder {
                radius: v[0] * MM,
                point: mm([v[1], v[2], v[3]]),
                axis: unit([v[4], v[5], v[6]])?,
            })
        }),
        "e70647c2" => Some(Geometry::Other("cone".into())),
        "e70647c3" => Some(Geometry::Other("sphere".into())),
        "e70647c4" => Some(Geometry::Other("torus".into())),
        "55ce9b23" => {
            crate::occurrences::masked_matrix(b, start + layouts::COPY_FRAME_MATRIX_AT + l.extra)
                .filter(|(m, _)| m.iter().all(|v| v.is_finite()))
                .map(|(m, _)| {
                    Geometry::Frame(Placement {
                        rotation: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
                        translation: mm([m[3], m[7], m[11]]),
                    })
                })
        }
        t if CURVE_COPIES.contains(&t) => {
            curves(nodes, node, start + layouts::COPY_CURVES_ID_AT + l.extra)
        }
        _ => None,
    }
    .unwrap_or_else(|| Geometry::Other(node.type_id.clone()));
    let path = || -> Option<Vec<u32>> {
        let context = R::at(b, start + 4).reference()?;
        let c = nodes.of_type(context, CONTEXT)?;
        let mut r = R::at(&c.data, layouts::CONTEXT_TEXT_AT + l.content_pad);
        r.text16()?;
        r.text16()?.split(':').map(|id| id.parse().ok()).collect()
    };
    (geometry, path().unwrap_or_default())
}

/// A proxy: (the copy it belongs to, the name table and key, what of the entity), or work
/// geometry.
enum Proxy {
    Named {
        table: u32,
        key: u32,
        of: Of,
    },
    Work {
        own: bool,
        index: Option<u32>,
        what: &'static str,
    },
    IMate {
        name: String,
    },
    /// Of a joint's frame: the copy its origin is taken from.
    Frame {
        origin: u32,
    },
    /// A point that several entities of the owner name together: not decoded.
    Several(&'static str),
}

/// The proxies of a point named by several keys (a frame's origin): the node type.
const SEVERAL: [&str; 3] = ["b045e1cc", "ca674c90", "0f1b01f0"];

/// The proxy of geometry that an iMate defines.
const IMATE_PROXY: &str = "8f02799b";
/// The proxy of a joint's frame: it names the copies the frame is made from.
const FRAME_PROXY: &str = "c9a8bc23";

/// The frame proxy in `node`: (the frame, the copy of its origin).
fn frame_proxy(nodes: &Nodes<'_>, node: &RawNode) -> Option<(u32, u32)> {
    let b = &node.data;
    let mut r = R::at(b, 0);
    r.head(&nodes.layout)?;
    r.u32()?;
    r.u8()?;
    r.u32()?;
    let origin = r.reference()?;
    let frame = R::at(b, b.len().checked_sub(4)?).reference()?;
    nodes.of_type(frame, "55ce9b23")?;
    Some((frame, origin))
}

fn named_form(type_id: &str) -> Option<(bool, bool, bool, Of)> {
    // (a byte before the copy, a number after it, a reference after it, what)
    Some(match type_id {
        "90874d56" => (true, true, false, Of::Face),
        "723ba8b3" | "edaeac7b" | "38f3caaa" | "36286857" => (true, false, false, Of::Face),
        "1dee2cf3" => (false, false, false, Of::AxisOfFace),
        "b10d8b80" => (false, true, false, Of::DirectionOfFace),
        "6ca92d02" | "88fa65ca" | "b884a1e1" => (false, false, false, Of::Edge),
        "28b21fd5" => (false, false, true, Of::DirectionOfEdge),
        "e2ccc3b7" => (false, false, false, Of::PointOnEdge(0.0)),
        _ => return None,
    })
}

fn work_form(type_id: &str) -> Option<(&'static str, bool)> {
    // (what, the copy stands at the node's end)
    Some(match type_id {
        "0c48b861" => ("work plane", false),
        "a76b22a0" => ("work axis", false),
        "0c48b860" | "0830c1b0" => ("work point", false),
        "5d807360" => ("direction of a work plane", true),
        "618c9e00" => ("direction of a work axis", true),
        _ => return None,
    })
}

/// The proxy in `node`: the copy it belongs to and what it says.
fn proxy(nodes: &Nodes<'_>, node: &RawNode) -> Option<(u32, Proxy)> {
    let b = &node.data;
    let l = &nodes.layout;
    let mut r = R::at(b, 0);
    r.head(l)?;
    r.u32()?;
    if node.type_id == IMATE_PROXY {
        r.u32()?;
        let copy = r.reference()?;
        r.skip(16)?;
        r.reference()?;
        r.u32()?;
        return Some((
            copy,
            Proxy::IMate {
                name: r.text16().unwrap_or_default(),
            },
        ));
    }
    if let Some((what, at_end)) = work_form(&node.type_id) {
        let copy = if at_end {
            R::at(b, b.len().checked_sub(4)?).reference()?
        } else {
            r.reference()?
        };
        let index = match r.u16()? {
            0x0500 => {
                r.u32()?;
                r.text16()?;
                r.text16()?;
                r.u16()?;
                (false, r.u32())
            }
            0x0501 => {
                r.reference()?;
                (true, r.u32())
            }
            _ => return None,
        };
        return Some((
            copy,
            Proxy::Work {
                own: index.0,
                index: index.1,
                what,
            },
        ));
    }
    let several = SEVERAL.iter().find(|t| **t == node.type_id).copied();
    let (lead, zero, extra, of) = match several {
        Some(_) => (false, false, false, Of::Face),
        None => named_form(&node.type_id)?,
    };
    if r.u16()? != 0x0500 {
        return None;
    }
    r.u32()?;
    r.text16()?;
    r.text16()?;
    r.u16()?;
    r.u32()?;
    r.skip(l.extra)?;
    r.u32()?;
    for _ in 0..2 {
        let n = r.list_head()?;
        r.skip(4 * n)?;
    }
    r.u8()?;
    if lead {
        r.u8()?;
    }
    let copy = r.reference()?;
    if let Some(type_id) = several {
        return Some((copy, Proxy::Several(type_id)));
    }
    if zero {
        r.u32()?;
    }
    if extra {
        r.reference()?;
    }
    let table = r.reference()?;
    let key = r.u32()?;
    let of = match of {
        Of::PointOnEdge(_) => Of::PointOnEdge(r.f64()?),
        other => other,
    };
    nodes.of_type(table, NAME_TABLE)?;
    Some((copy, Proxy::Named { table, key, of }))
}

/// The entry of name table `table` with `key`.
fn entry<'a>(nodes: &Nodes<'a>, table: u32, key: u32) -> Option<&'a RawNode> {
    let t = nodes.of_type(table, NAME_TABLE)?;
    let mut r = R::at(&t.data, 6);
    r.reference()?;
    r.u32()?;
    let count = r.u32()?;
    for _ in 0..count.min(1_000_000) {
        let (k, e) = (r.u32()?, r.reference()?);
        if k == key {
            return nodes.get(e);
        }
    }
    None
}

/// After the common start of a name entry.
fn entry_body(node: &RawNode) -> Option<R<'_>> {
    let mut r = R::at(&node.data, 6);
    r.u32()?;
    r.list()?;
    r.skip(28)?;
    Some(r)
}

fn face_name(node: &RawNode) -> FaceName {
    let read = || -> Option<FaceName> {
        let mut r = entry_body(node)?;
        let makers = r.pairs()?;
        let history = |r: &mut R<'_>| -> Option<()> {
            let s = r.u32()? as usize;
            r.skip(s.checked_mul(8)?)
        };
        Some(match node.type_id.as_str() {
            "56a95f20" | "0645c2a5" => {
                history(&mut r)?;
                let (second, entity, kind) = (r.u32()?, r.u32()?, r.u32()?);
                FaceName::Generated {
                    sweep: node.type_id == "0645c2a5",
                    makers,
                    entity,
                    second,
                    kind,
                }
            }
            "31d7a200" => {
                r.u32()?;
                let key = r.u32()?;
                r.f64()?;
                FaceName::Shell {
                    makers,
                    key,
                    a: r.u8()? as u32,
                    b: r.u32()?,
                }
            }
            "6f891b34" => {
                r.skip(6)?;
                let (a, b) = (r.u8()? as u32, r.u32()?);
                r.u32()?;
                FaceName::Flange {
                    makers,
                    numbers: [a, b, r.u32()?, r.u32()?],
                }
            }
            "47bdd5fd" => {
                r.u32()?;
                let mut numbers = Vec::new();
                while let Some(n) = r.u32().filter(|_| numbers.len() < 64) {
                    numbers.push(n as i32);
                }
                FaceName::Imported { makers, numbers }
            }
            "ae0e267a" => {
                r.u32()?;
                FaceName::Hole {
                    makers,
                    a: r.u32()?,
                    b: r.u16()? as u32,
                }
            }
            "0bdc96e0" => {
                history(&mut r)?;
                FaceName::EdgeBlend {
                    makers,
                    key: r.u32()?,
                }
            }
            "8e5d4198" => {
                history(&mut r)?;
                let a = r.u8()? as u32;
                let m = r.u32()?;
                FaceName::Blend {
                    makers,
                    a,
                    keys: (0..m.min(64)).map(|_| r.u32()).collect::<Option<_>>()?,
                }
            }
            _ => return None,
        })
    };
    read().unwrap_or_else(|| FaceName::Other(node.type_id.clone()))
}

fn edge_name(nodes: &Nodes<'_>, node: &RawNode) -> Option<EdgeName> {
    let mut r = entry_body(node)?;
    for _ in 0..2 {
        r.reference()?;
        r.u32()?;
    }
    r.u8()?;
    let makers = r.pairs()?;
    let face = |table: u32, key: u32| match entry(nodes, table, key) {
        Some(e) => face_name(e),
        None => FaceName::Other("no entry".into()),
    };
    let mut faces = Vec::new();
    let near = r.u32()?;
    for _ in 0..near.min(64) {
        let (table, key) = (r.reference()?, r.u32()?);
        r.u8()?;
        faces.push(face(table, key));
    }
    match node.type_id.as_str() {
        "bf32e0a6" => {
            let n = r.u32()?;
            let listed: Vec<FaceName> = (0..n.min(64))
                .map(|_| Some(face(r.reference()?, r.u32()?)))
                .collect::<Option<_>>()?;
            Some(EdgeName {
                faces: listed,
                swept: None,
            })
        }
        "9bb4281c" | "f4360d18" | "af5ef9d0" | "ff46726c" => {
            let own = r.pairs()?;
            let (table, key) = (r.reference()?, r.u32()?);
            if faces.is_empty() {
                // no face listed: the one the entry is filed under
                faces.extend(Some(face(table, key)).filter(|f| !matches!(f, FaceName::Other(_))));
            }
            if node.type_id == "ff46726c" {
                // an edge of a hole: nothing says which of the wall's
                return Some(EdgeName { faces, swept: None });
            }
            r.u32()?;
            let (entity, kind) = (r.u32()?, r.u32()?);
            Some(EdgeName {
                faces,
                swept: Some((if makers.is_empty() { own } else { makers }, entity, kind)),
            })
        }
        _ => None,
    }
}

fn entity(nodes: &Nodes<'_>, proxies: &HashMap<u32, Proxy>, copy: u32) -> Entity {
    match proxies.get(&copy) {
        // a joint's frame: what its origin is taken from
        Some(Proxy::Frame { origin }) => match proxies.get(origin) {
            Some(Proxy::Frame { .. }) | None => Entity::Unknown("the origin of the frame has no proxy that is decoded".into()),
            Some(_) => entity(nodes, proxies, *origin),
        },
        None => Entity::Unknown("no proxy that is decoded".into()),
        Some(Proxy::Work { own, index, what }) => Entity::Work { own: *own, index: *index, what },
        Some(Proxy::IMate { name }) => Entity::IMate { name: name.clone() },
        Some(Proxy::Several(type_id)) => Entity::Unknown(format!("a point that several faces or edges of the part name together (proxy {type_id}): not decoded")),
        Some(Proxy::Named { table, key, of }) => {
            let Some(e) = entry(nodes, *table, *key) else {
                return Entity::Unknown("the key is not in the name table".into());
            };
            match of {
                Of::Face | Of::AxisOfFace | Of::DirectionOfFace => Entity::Face { of: *of, name: face_name(e) },
                _ => match edge_name(nodes, e) {
                    Some(name) => Entity::Edge { of: *of, name },
                    None => Entity::Unknown(format!("edge entry {}", e.type_id)),
                },
            }
        }
    }
}

fn parameter(nodes: &Nodes<'_>, holder: u32) -> Option<Parameter> {
    let h = nodes.of_type(holder, HOLDER)?;
    let mut r = R::at(&h.data, 6);
    let role = r.u16()?;
    let p = nodes.of_type(r.reference()?, PARAMETER)?;
    let l = &nodes.layout;
    let mut r = R::at(&p.data, 0);
    r.head(l)?;
    r.skip(l.header_pad)?;
    let name = r.text16()?;
    r.skip(12)?;
    r.f64()?;
    let stored = r.f64()?;
    let (unit, value) = match role & 0xFF {
        3 => (Unit::Length, stored * MM),
        4 => (Unit::Angle, stored.to_degrees()),
        5 => (Unit::Ratio, stored),
        _ => (Unit::Unknown, stored),
    };
    Some(Parameter {
        role,
        name,
        unit,
        value,
        stored,
    })
}

fn side(nodes: &Nodes<'_>, proxies: &HashMap<u32, Proxy>, number: u32) -> Option<Side> {
    let s = nodes.get(number)?;
    if ![SIDE, SIDE_IMATE, SIDE_MORE].contains(&s.type_id.as_str()) {
        return None;
    }
    let number = R::at(&s.data, 10).reference()?;
    let (geometry, path, entity) = match nodes.get(number) {
        Some(node) => {
            let (geometry, path) = copy(nodes, node);
            (geometry, path, entity(nodes, proxies, number))
        }
        None => (
            Geometry::Other("none".into()),
            Vec::new(),
            Entity::Unknown("the side names no geometry".into()),
        ),
    };
    Some(Side {
        side_type: s.type_id.clone(),
        path,
        geometry,
        entity,
    })
}

fn constraint(
    nodes: &Nodes<'_>,
    proxies: &HashMap<u32, Proxy>,
    node: &RawNode,
    only: Option<u8>,
) -> Result<Constraint, String> {
    let l = &nodes.layout;
    let mut r = R::at(&node.data, 0);
    let mut head = || -> Option<(u32, u32, u32, u8, Vec<u32>, Vec<u32>, u8, u32, u32)> {
        let (first, flags, index) = r.head(l)?;
        r.u32()?;
        nodes.of_type(r.reference()?, GROUP)?;
        Some((
            first,
            flags,
            index,
            r.u8()?,
            r.list()?,
            r.list()?,
            r.u8()?,
            r.u32()?,
            r.u32()?,
        ))
    };
    let (first, flags, index, byte, side_refs, holders, state, number, bits) =
        head().ok_or("its fields do not read")?;
    let owner = (Kind::of(byte) == Kind::AddInAssociation)
        .then(|| r.skip(l.end).and_then(|_| r.text16()))
        .flatten();
    if only.is_some_and(|k| k != byte) {
        return Err(format!("kind {byte} in a node of another kind"));
    }
    let kind = Kind::of(byte);
    let sides: Vec<Side> = side_refs
        .iter()
        .map(|&s| side(nodes, proxies, s))
        .collect::<Option<_>>()
        .ok_or("a side does not read")?;
    let label = nodes.of_type(first, LABEL).and_then(|n| {
        let mut r = R::at(&n.data, layouts::LABEL_POSITION_AT + l.content_pad);
        r.u32()?;
        r.list()?;
        r.text16().filter(|t| !t.is_empty())
    });
    let renamed = label.is_some();
    let name = label.or_else(|| kind.word().map(|w| format!("{w}:{number}")));
    Ok(Constraint {
        node: node.number,
        node_type: node.type_id.clone(),
        index,
        kind,
        name,
        renamed,
        number,
        flags,
        state: (state, bits),
        parameters: holders
            .iter()
            .filter_map(|&h| parameter(nodes, h))
            .collect(),
        sides,
        owner,
    })
}

/// The constraints in the nodes of an assembly's design segment (`AmDcSegment`) of release
/// `year`.
pub fn read(dc: &[RawNode], year: u32) -> Read {
    let nodes = Nodes {
        nodes: dc,
        layout: ConstraintLayout::for_year(year),
    };
    let mut proxies = HashMap::new();
    for n in dc {
        if n.type_id == FRAME_PROXY {
            if let Some((frame, origin)) = frame_proxy(&nodes, n) {
                proxies.entry(frame).or_insert(Proxy::Frame { origin });
            }
        }
        if named_form(&n.type_id).is_some()
            || work_form(&n.type_id).is_some()
            || n.type_id == IMATE_PROXY
            || SEVERAL.contains(&n.type_id.as_str())
        {
            if let Some((copy, p)) = proxy(&nodes, n) {
                proxies.entry(copy).or_insert(p);
            }
        }
    }
    let mut out = Read::default();
    for n in dc {
        let Some((_, only)) = TYPES.iter().find(|(t, _)| *t == n.type_id) else {
            continue;
        };
        match constraint(&nodes, &proxies, n, *only) {
            Ok(c) => out.constraints.push(c),
            Err(why) => out.unread.push((n.number, n.type_id.clone(), why)),
        }
    }
    out
}

// ---- the entity in a part's stored solid ------------------------------------------------

const GENERATED: [&str; 2] = ["NMx_Generated_Brep_tag", "INV_NMX_GEN_TAG"];
const SWEEP_GENERATED: [&str; 2] = ["NMx_Sweep_Generated_Brep_tag", "INV_NMX_SWEEPGENERATED_TAG"];
const HOLE: [&str; 2] = ["NMx_Hole_Brep_tag", "INV_NMX_HOLE_TAG"];
const EDGE_BLEND: [&str; 2] = ["NMx_edge_blend_tag", "INV_NMX_EDGE_BLEND_TAG"];
const BLEND: [&str; 2] = ["NMx_blend_tag", "INV_NMX_BLEND_TAG"];
const SHELL: [&str; 2] = ["NMx_shell_face_tag", "INV_NMX_SHELL_TAG"];
const FLANGE: [&str; 1] = ["NMx_flange_tag"];
const IMPORTED: [&str; 2] = ["NMx_Import_Brep_tag", "INV_NMX_IMPORT_TAG"];
/// The maker a part derived from another puts before the others in its name entries; the
/// names in the stored solid do not have it.
const DERIVED: (i32, i32) = (-256, -1);

/// The kind of a cap face that ends what a sketch entity swept, by the kind of the edge
/// between the two.
const CAP_OF: [(u32, u32); 3] = [(10, 12), (2, 4), (4106, 4108)];

fn flat(makers: &[(i32, i32)]) -> Vec<i32> {
    makers.iter().flat_map(|m| [m.0, m.1]).collect()
}

/// The faces of `named` that carry `name` (as indices into `Named::faces`), or why the name
/// cannot be looked for.
pub fn faces(named: &Named, name: &FaceName) -> Result<Vec<usize>, String> {
    let (kinds, makers, tail): (&[&str], Vec<i32>, Vec<i32>) = match name {
        FaceName::Generated {
            sweep,
            makers,
            entity,
            second,
            kind,
        } => (
            if *sweep { &SWEEP_GENERATED } else { &GENERATED },
            flat(makers),
            vec![*entity as i32, *second as i32, *kind as i32],
        ),
        FaceName::Shell { makers, key, a, b } => (
            &SHELL,
            flat(makers),
            vec![*key as i32, *a as i32, *b as i32],
        ),
        FaceName::Flange {
            makers,
            numbers: [a, b, c, flags],
        } => (
            &FLANGE,
            flat(makers),
            vec![0, 0, *a as i32, *b as i32, *c as i32, 0, *flags as i32],
        ),
        FaceName::Imported { makers, numbers } => (&IMPORTED, flat(makers), numbers.clone()),
        FaceName::Hole { makers, a, b } => (&HOLE, flat(makers), vec![*a as i32, *b as i32]),
        FaceName::EdgeBlend { makers, key } => (&EDGE_BLEND, flat(makers), vec![*key as i32]),
        FaceName::Blend { makers, a, keys } => {
            let mut tail = vec![*a as i32, keys.len() as i32];
            tail.extend(keys.iter().map(|k| *k as i32));
            (&BLEND, flat(makers), tail)
        }
        FaceName::Other(type_id) => return Err(format!("face entry {type_id}")),
    };
    let with = |makers: &[i32], (kind, numbers): &(String, Vec<i32>)| {
        kinds.contains(&kind.as_str())
            && numbers.len() >= 2
            && numbers[1] >= 0
            && numbers[1] as usize * 2 == makers.len()
            && numbers[2..].starts_with(makers)
            && numbers[2 + makers.len()..].starts_with(&tail)
    };
    let derived = makers.starts_with(&[DERIVED.0, DERIVED.1]);
    let carries =
        |name: &(String, Vec<i32>)| with(&makers, name) || (derived && with(&makers[2..], name));
    Ok(named
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.names.iter().any(carries))
        .map(|(i, _)| i)
        .collect())
}

/// The edges of `named` that `name` means (keys of `Named::edges`), or why none is found.
/// A name with one face, whose other face (the cap of the same feature) is not in the solid
/// or not told, means every edge of that face: the caller tells them apart by the copy.
pub fn edges(named: &Named, name: &EdgeName) -> Result<Vec<usize>, String> {
    // per face of the name: the names that may stand for it
    let mut wanted: Vec<Vec<FaceName>> = name.faces.iter().map(|f| vec![f.clone()]).collect();
    let told = wanted.len();
    if wanted.len() < 2 {
        let cap = name.swept.as_ref().and_then(|(makers, entity, kind)| {
            Some((
                makers,
                entity,
                CAP_OF.iter().find(|(edge, _)| edge == kind)?.1,
            ))
        });
        if let Some((makers, entity, cap)) = cap {
            let either = |entity: u32, kind: u32| {
                [false, true]
                    .map(|sweep| FaceName::Generated {
                        sweep,
                        makers: makers.clone(),
                        entity,
                        second: 0,
                        kind,
                    })
                    .to_vec()
            };
            if wanted.is_empty() {
                // the face the entity swept
                wanted.push(either(*entity, 20));
            }
            wanted.push(either(0, cap));
        } else if wanted.is_empty() {
            return Err(match &name.swept {
                Some((_, _, kind)) => format!("edge kind {kind} without a face"),
                None => "the edge names no face".into(),
            });
        }
    }
    let mut common: Option<Vec<usize>> = None;
    for (i, names) in wanted.iter().enumerate() {
        let mut around = Vec::new();
        for n in names {
            for f in faces(named, n)? {
                around.extend(named.faces[f].edges.iter().copied());
            }
        }
        if around.is_empty() && i >= told.max(1) {
            // the cap added by the rule is not in the solid: the edges of the face alone
            continue;
        }
        if around.is_empty() {
            return Err("no face of that name".into());
        }
        common = Some(match common {
            None => around,
            Some(c) => c.into_iter().filter(|e| around.contains(e)).collect(),
        });
    }
    let mut common = common.unwrap_or_default();
    common.sort_unstable();
    common.dedup();
    if common.is_empty() {
        return Err("the named faces share no edge".into());
    }
    Ok(common)
}

/// `v`, or its opposite when that is nearer to `like`.
fn sense(v: V3, like: V3) -> V3 {
    if dot(v, like) < 0.0 {
        mul(v, -1.0)
    } else {
        v
    }
}

fn length(v: V3) -> f64 {
    dot(v, v).sqrt()
}

/// The angle between two unit vectors, 0 to π.
fn angle(a: V3, b: V3) -> f64 {
    length(cross(a, b)).atan2(dot(a, b))
}

/// How far `p` lies from the line through `point` along the unit vector `direction`.
fn off_line(p: V3, point: V3, direction: V3) -> f64 {
    let w = sub(p, point);
    length(sub(w, mul(direction, dot(w, direction))))
}

/// What a copy of the kind of `copy` holds of the face: the face's geometry in the copy's
/// terms. An axis has no sense of its own in the solid: it takes the copy's.
fn of_face(copy: &Geometry, surface: &Surface, forward: bool) -> Option<Geometry> {
    let out = |n: V3| if forward { n } else { mul(n, -1.0) };
    Some(match (copy, surface) {
        (Geometry::Plane { .. }, Surface::Plane { origin, normal, .. }) => Geometry::Plane {
            origin: *origin,
            normal: out(*normal),
        },
        (Geometry::Direction(_), Surface::Plane { normal, .. }) => {
            Geometry::Direction(out(*normal))
        }
        (
            Geometry::Line { direction, .. },
            Surface::Cone { centre, axis, .. } | Surface::Torus { centre, axis, .. },
        ) => Geometry::Line {
            point: *centre,
            direction: sense(*axis, *direction),
        },
        (Geometry::Direction(d), Surface::Cone { axis, .. } | Surface::Torus { axis, .. }) => {
            Geometry::Direction(sense(*axis, *d))
        }
        (
            Geometry::Cylinder { axis: d, .. },
            Surface::Cone {
                centre,
                axis,
                radius,
                ratio,
                sine,
                ..
            },
        ) if sine.abs() < 1e-12 && (ratio - 1.0).abs() < 1e-12 => Geometry::Cylinder {
            point: *centre,
            axis: sense(*axis, *d),
            radius: radius.abs(),
        },
        (Geometry::Point(_), Surface::Sphere { centre, .. }) => Geometry::Point(*centre),
        _ => return None,
    })
}

/// As [`of_face`] for an edge; `share`: where on the edge a point stands.
fn of_edge(
    copy: &Geometry,
    curve: Option<&Curve>,
    ends: Option<(V3, V3)>,
    share: Option<f64>,
) -> Option<Geometry> {
    let circle = |c: &Curve| match c {
        Curve::Ellipse {
            centre,
            normal,
            radius,
            ratio,
            ..
        } if (ratio - 1.0).abs() < 1e-12 => Some((*centre, *normal, *radius)),
        _ => None,
    };
    Some(match (copy, curve) {
        (Geometry::Circle { normal: d, .. }, Some(c)) => {
            let (centre, normal, radius) = circle(c)?;
            Geometry::Circle {
                centre,
                normal: sense(normal, *d),
                radius,
            }
        }
        (Geometry::Line { direction: d, .. }, Some(Curve::Line { origin, direction })) => {
            Geometry::Line {
                point: *origin,
                direction: sense(*direction, *d),
            }
        }
        (Geometry::Line { direction: d, .. }, Some(c)) => {
            let (centre, normal, _) = circle(c)?;
            Geometry::Line {
                point: centre,
                direction: sense(normal, *d),
            }
        }
        (Geometry::Direction(d), Some(Curve::Line { direction, .. })) => {
            Geometry::Direction(sense(*direction, *d))
        }
        (Geometry::Direction(d), Some(c)) => Geometry::Direction(sense(circle(c)?.1, *d)),
        (Geometry::Point(p), curve) => {
            // the centre, an end or the middle: which end is not told, the nearer is taken
            let share = share?;
            let mut places = Vec::new();
            if share == 0.0 {
                places.extend(curve.and_then(circle).map(|c| c.0));
            }
            if let Some((a, b)) = ends {
                if share == 0.5 {
                    if matches!(curve, Some(Curve::Line { .. })) {
                        places.push(mul(add(a, b), 0.5));
                    }
                } else if share == 0.0 || share == 1.0 {
                    places.extend([a, b]);
                }
            }
            let nearest = places
                .into_iter()
                .min_by(|a, b| length(sub(*a, *p)).total_cmp(&length(sub(*b, *p))))?;
            Geometry::Point(nearest)
        }
        _ => return None,
    })
}

/// Whether two geometries are the same within [`LENGTH`] and [`ANGLE`].
pub fn same(a: &Geometry, b: &Geometry) -> bool {
    match (a, b) {
        (
            Geometry::Plane {
                origin: o1,
                normal: n1,
            },
            Geometry::Plane {
                origin: o2,
                normal: n2,
            },
        ) => angle(*n1, *n2) <= ANGLE && dot(sub(*o2, *o1), *n1).abs() <= LENGTH,
        (
            Geometry::Line {
                point: p1,
                direction: d1,
            },
            Geometry::Line {
                point: p2,
                direction: d2,
            },
        ) => angle(*d1, *d2) <= ANGLE && off_line(*p2, *p1, *d1) <= LENGTH,
        (Geometry::Direction(d1), Geometry::Direction(d2)) => angle(*d1, *d2) <= ANGLE,
        (Geometry::Point(p1), Geometry::Point(p2)) => length(sub(*p1, *p2)) <= LENGTH,
        (
            Geometry::Circle {
                centre: c1,
                normal: n1,
                radius: r1,
            },
            Geometry::Circle {
                centre: c2,
                normal: n2,
                radius: r2,
            },
        ) => {
            angle(*n1, *n2) <= ANGLE && length(sub(*c1, *c2)) <= LENGTH && (r1 - r2).abs() <= LENGTH
        }
        (
            Geometry::Cylinder {
                point: p1,
                axis: a1,
                radius: r1,
            },
            Geometry::Cylinder {
                point: p2,
                axis: a2,
                radius: r2,
            },
        ) => {
            angle(*a1, *a2) <= ANGLE
                && off_line(*p2, *p1, *a1) <= LENGTH
                && (r1 - r2).abs() <= LENGTH
        }
        _ => false,
    }
}

/// A side found in the part's stored solid.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// The entity's geometry in the terms of the side's copy, mm, in the part's coordinates.
    pub geometry: Geometry,
    /// How many entities carry the name.
    pub candidates: usize,
    /// Whether it equals the copy the assembly keeps.
    pub agrees: bool,
}

/// The entity `side` names, in the stored solid of the part at the end of its path, or why
/// it is not found. Of several entities with the name, one that equals the copy is taken.
pub fn resolve(named: &Named, side: &Side) -> Result<Resolved, String> {
    let copy = &side.geometry;
    let found: Vec<Geometry> = match &side.entity {
        Entity::Face { name, .. } => {
            let list = faces(named, name)?;
            if list.is_empty() {
                return Err("no face of that name".into());
            }
            list.iter()
                .filter_map(|&f| {
                    of_face(
                        copy,
                        named.faces[f].surface.as_ref()?,
                        named.faces[f].forward,
                    )
                })
                .collect()
        }
        Entity::Edge { of, name } => {
            let share = match of {
                Of::PointOnEdge(share) => Some(*share),
                _ => None,
            };
            edges(named, name)?
                .iter()
                .filter_map(|e| named.edges.get(e))
                .filter_map(|e| of_edge(copy, e.curve.as_ref(), e.ends, share))
                .collect()
        }
        Entity::Work { what, .. } => return Err(format!("{what}: not in the stored solid")),
        Entity::IMate { .. } => return Err("defined by an iMate: not followed".into()),
        Entity::Unknown(why) => return Err(why.clone()),
    };
    let candidates = found.len();
    let agreeing = found.iter().position(|g| same(g, copy));
    match found.into_iter().nth(agreeing.unwrap_or(0)) {
        Some(geometry) => Ok(Resolved {
            geometry,
            candidates,
            agrees: agreeing.is_some(),
        }),
        None => Err(format!("the named entity is no {}", copy.kind())),
    }
}

/// Whether a surface is a round cylinder: (a point of its axis, its axis, its radius).
fn round_cylinder(surface: Option<&Surface>) -> Option<(V3, V3, f64)> {
    match surface? {
        Surface::Cone {
            centre,
            axis,
            radius,
            ratio,
            sine,
            ..
        } if sine.abs() < 1e-12 && (ratio - 1.0).abs() < 1e-12 => {
            Some((*centre, *axis, radius.abs()))
        }
        _ => None,
    }
}

/// A circle of an edge: (centre, normal, major, radius).
fn circle_of(curve: Option<&Curve>) -> Option<(V3, V3, V3, f64)> {
    match curve? {
        Curve::Ellipse {
            centre,
            normal,
            major,
            radius,
            ratio,
        } if (ratio - 1.0).abs() < 1e-12 => Some((*centre, *normal, *major, *radius)),
        _ => None,
    }
}

/// A point on the edge `e` of a circle: an end where it has ends, else on its major axis.
fn on_circle(e: &crate::brep::NamedEdge) -> Option<V3> {
    let (centre, _, major, radius) = circle_of(e.curve.as_ref())?;
    Some(e.ends.map_or(add(centre, mul(major, radius)), |(a, _)| a))
}

/// The convex hull of points in a plane, counter-clockwise.
fn hull(mut p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        let list: Vec<[f64; 2]> = if pass == 0 {
            p.clone()
        } else {
            p.iter().rev().copied().collect()
        };
        for q in list {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], q) <= 0.0 {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
    }
    out
}

/// Whether `p` lies inside the convex polygon `h` (counter-clockwise).
fn in_hull(h: &[[f64; 2]], p: [f64; 2]) -> bool {
    h.len() >= 3
        && (0..h.len()).all(|i| {
            let (a, b) = (h[i], h[(i + 1) % h.len()]);
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= 0.0
        })
}

/// A point inside the planar face `f` (on the plane through `origin` with `normal`), away
/// from its edges: the plane's own origin when it lies inside, else a point beside the middle
/// of one of its straight edges. Inside is told by the crossings of a ray with the face's
/// edges, each partial arc or spline taken as its chord, which counts the same for a point
/// outside the arc's circle (or the convex hull of the spline's control points), so the point must lie outside those; a
/// whole circle (a hole) counts when the point is within it.
fn inside_plane_face(named: &Named, f: usize, origin: V3, normal: V3) -> Result<V3, String> {
    let n = unit(normal).ok_or("no normal")?;
    let seed = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit(cross(n, seed)).ok_or("no plane axes")?;
    let v = cross(n, u);
    let flat = |p: V3| [dot(sub(p, origin), u), dot(sub(p, origin), v)];
    let mut chords: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut holes: Vec<([f64; 2], f64)> = Vec::new();
    let mut keep_out: Vec<([f64; 2], f64)> = Vec::new();
    // the convex hulls of the splines' control points: each spline lies inside its own
    let mut hulls: Vec<Vec<[f64; 2]>> = Vec::new();
    for k in &named.faces[f].edges {
        let e = named
            .edges
            .get(k)
            .ok_or("an edge of the face is not read")?;
        let closed = e.ends.is_none_or(|(a, b)| length(sub(a, b)) <= LENGTH);
        match (&e.curve, closed) {
            (Some(Curve::Line { .. }), false) => {
                let (a, b) = e.ends.expect("not closed");
                chords.push((flat(a), flat(b)));
            }
            (
                Some(Curve::Ellipse {
                    centre,
                    radius,
                    ratio,
                    ..
                }),
                true,
            ) if (ratio - 1.0).abs() < 1e-12 => holes.push((flat(*centre), *radius)),
            (
                Some(Curve::Ellipse {
                    centre,
                    radius,
                    ratio,
                    ..
                }),
                false,
            ) => {
                let (a, b) = e.ends.expect("not closed");
                chords.push((flat(a), flat(b)));
                keep_out.push((flat(*centre), radius * ratio.max(1.0)));
            }
            (Some(c @ Curve::Spline { points, .. }), false) => {
                // the spline's own points between the edge's ends, as a line of chords; its
                // control points' hull where it cannot be followed
                let (a, b) = e.ends.expect("not closed");
                let samples = c.spline_samples(16);
                let nearest = |q: V3| {
                    (0..samples.len()).min_by(|&i, &j| {
                        length(sub(samples[i], q)).total_cmp(&length(sub(samples[j], q)))
                    })
                };
                match (nearest(a), nearest(b)) {
                    (Some(i), Some(j))
                        if i != j
                            && length(sub(samples[i], a)) <= 1e-3
                            && length(sub(samples[j], b)) <= 1e-3 =>
                    {
                        let (lo, hi) = (i.min(j), i.max(j));
                        let mut line: Vec<[f64; 2]> =
                            samples[lo..=hi].iter().map(|p| flat(*p)).collect();
                        if let Some(first) = line.first_mut() {
                            *first = flat(if i < j { a } else { b });
                        }
                        if let Some(end) = line.last_mut() {
                            *end = flat(if i < j { b } else { a });
                        }
                        chords.extend(line.windows(2).map(|w| (w[0], w[1])));
                    }
                    _ => {
                        chords.push((flat(a), flat(b)));
                        hulls.push(hull(points.iter().map(|p| flat(*p)).collect()));
                    }
                }
            }
            _ => {
                return Err(
                    "an edge of the face is of a kind not looked at for a point inside it".into(),
                )
            }
        }
    }
    let dist2 = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let off_segment = |p: [f64; 2], (a, b): ([f64; 2], [f64; 2])| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        let t = if l2 > 0.0 {
            (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        dist2(p, [a[0] + t * d[0], a[1] + t * d[1]])
    };
    let inside = |p: [f64; 2], clear: f64| {
        if keep_out.iter().any(|(c, r)| dist2(p, *c) <= r + clear)
            || hulls.iter().any(|h| {
                in_hull(h, p)
                    || (0..h.len()).any(|i| off_segment(p, (h[i], h[(i + 1) % h.len()])) <= clear)
            })
        {
            return false;
        }
        if chords.iter().any(|s| off_segment(p, *s) <= clear)
            || holes.iter().any(|(c, r)| (dist2(p, *c) - r).abs() <= clear)
        {
            return false;
        }
        // a ray along +u
        let mut odd = false;
        for (a, b) in &chords {
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if x > p[0] {
                    odd = !odd;
                }
            }
        }
        for (c, r) in &holes {
            if dist2(p, *c) < *r {
                odd = !odd;
            }
        }
        odd
    };
    let back = |p: [f64; 2]| add(origin, add(mul(u, p[0]), mul(v, p[1])));
    if inside([0.0, 0.0], 0.05) {
        return Ok(origin);
    }
    // the middle of its corners (a convex face's inside)
    if !chords.is_empty() {
        let k = 2.0 * chords.len() as f64;
        let m = chords.iter().fold([0.0, 0.0], |m, (a, b)| {
            [m[0] + (a[0] + b[0]) / k, m[1] + (a[1] + b[1]) / k]
        });
        let near = chords
            .iter()
            .map(|s| off_segment(m, *s))
            .fold(f64::INFINITY, f64::min);
        if near > 0.01 && inside(m, near / 4.0) {
            return Ok(back(m));
        }
    }
    for (a, b) in &chords {
        let len = dist2(*a, *b);
        if len <= 0.01 {
            continue;
        }
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let side = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
        for step in [0.5, 0.1, 0.02, 0.005] {
            let d = (step * len).min(2.0);
            for sense in [1.0, -1.0] {
                let p = [m[0] + sense * d * side[0], m[1] + sense * d * side[1]];
                if inside(p, d / 4.0) {
                    return Ok(back(p));
                }
            }
        }
    }
    // a face bounded by whole circles only (a disc, a ring): its centre, or a point beside
    // one of its circles, inside or outside it
    for (c, r) in &holes {
        if inside(*c, 0.05) {
            return Ok(back(*c));
        }
        for step in [0.25, 0.05, 0.01] {
            let d = (step * r).min(2.0);
            for at in [r + d, r - d] {
                for dir in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]] {
                    let p = [c[0] + at * dir[0], c[1] + at * dir[1]];
                    if inside(p, d / 4.0) {
                        return Ok(back(p));
                    }
                }
            }
        }
    }
    Err("no point found inside the planar face".into())
}

/// How SolidCraft is to find a side (`assembly.constraint.create`'s reference), a point in the
/// part's coordinates: `face` (a planar face: a point inside it), `circle` (the axis or rim of
/// a cylindrical face: a point on its wall or rim), `edge` (a straight edge: a point on it,
/// with the frame's z along it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Face(V3),
    Circle(V3),
    Edge(V3, V3),
}

impl Pick {
    pub fn at(&self) -> V3 {
        match self {
            Pick::Face(p) | Pick::Circle(p) | Pick::Edge(p, _) => *p,
        }
    }
}

/// A point on the wall of the round cylindrical face `face`: a quarter of the way from its
/// lower rim to the upper, not half way: SolidCraft saves the pick alone where the body's faces
/// have no names and takes the rim nearest to it when the design is opened; half way that is a
/// tie, which it broke otherwise than when it made the joint (WORKING-NOTES).
fn on_wall(named: &Named, face: usize, centre: V3, axis: V3) -> Result<V3, String> {
    let edges: Vec<&crate::brep::NamedEdge> = named.faces[face]
        .edges
        .iter()
        .filter_map(|k| named.edges.get(k))
        .collect();
    let rims: Vec<V3> = edges.iter().filter_map(|e| on_circle(e)).collect();
    let height = |p: V3| dot(sub(p, centre), axis);
    match rims.first() {
        Some(&p) => {
            let (low, high) = rims
                .iter()
                .map(|&q| height(q))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
                    (l.min(x), h.max(x))
                });
            Ok(add(p, mul(axis, low + (high - low) / 4.0 - height(p))))
        }
        // no circle around it: a point where its straight edges end, on its wall
        None => edges
            .iter()
            .find_map(|e| e.ends.map(|(a, b)| mul(add(a, b), 0.5)))
            .ok_or_else(|| "the cylindrical face has no edges to place a point by".into()),
    }
}

/// The round cylindrical face of `list` whose axis `fits`, and a point on its wall.
fn wall_pick(
    named: &Named,
    list: &[usize],
    fits: impl Fn(V3, V3, f64) -> bool,
) -> Result<V3, String> {
    let Some((face, (centre, axis, _))) = list.iter().find_map(|&f| {
        Some((
            f,
            round_cylinder(named.faces[f].surface.as_ref()).filter(|(c, a, r)| fits(*c, *a, *r))?,
        ))
    }) else {
        return Err(
            if list
                .iter()
                .any(|&f| matches!(named.faces[f].surface, Some(Surface::Cone { .. })))
            {
                "the axis of a cone: SolidCraft's constraints need a cylindrical face".into()
            } else {
                "the named face is no cylinder on the copy's axis".into()
            },
        );
    };
    on_wall(named, face, centre, axis)
}

/// A pick at which SolidCraft finds the side's entity as `assembly.constraint.create` takes
/// it, in the part's coordinates, for the sides whose copy is not itself such a point: a planar
/// face (a point inside it), the axis or the surface of a round face (a point on its
/// cylindrical wall, a quarter of the way between its rims where it has two), a circle or the
/// axis of a circle edge (a point on the circle; the edge must be a rim of a cylindrical face),
/// the direction of a planar or round face, of a circle edge or of a straight edge. Or why
/// there is none (docs/inventor/MAPPING.md "Assemblies: writing constraints").
pub fn pick_in_solid(named: &Named, side: &Side) -> Result<Pick, String> {
    let parallel = |a: V3, d: V3| angle(a, d).min(angle(mul(a, -1.0), d)) <= ANGLE;
    match (&side.entity, &side.geometry) {
        (
            Entity::Face {
                of: Of::AxisOfFace,
                name,
            },
            Geometry::Line { point, direction },
        ) => {
            let list = faces(named, name)?;
            if list.is_empty() {
                return Err("no face of that name in the stored solid".into());
            }
            wall_pick(named, &list, |c, a, _| {
                parallel(a, *direction) && off_line(c, *point, *direction) <= LENGTH
            })
            .map(Pick::Circle)
        }
        (
            Entity::Face { of: Of::Face, name },
            Geometry::Cylinder {
                point,
                axis,
                radius,
            },
        ) => {
            let list = faces(named, name)?;
            if list.is_empty() {
                return Err("no face of that name in the stored solid".into());
            }
            wall_pick(named, &list, |c, a, r| {
                parallel(a, *axis)
                    && off_line(c, *point, *axis) <= LENGTH
                    && (r - radius).abs() <= LENGTH
            })
            .map(Pick::Circle)
        }
        (Entity::Face { of: Of::Face, name }, Geometry::Plane { origin, normal }) => {
            let list = faces(named, name)?;
            let on_plane = |o: V3, n: V3| {
                parallel(n, *normal) && dot(sub(o, *origin), *normal).abs() <= LENGTH
            };
            let mut why = "no planar face of that name on the copy's plane".to_string();
            for f in list {
                let Some(Surface::Plane {
                    origin: o,
                    normal: n,
                    ..
                }) = &named.faces[f].surface
                else {
                    continue;
                };
                if !on_plane(*o, *n) {
                    continue;
                }
                match inside_plane_face(named, f, *origin, *normal) {
                    Ok(p) => return Ok(Pick::Face(p)),
                    Err(w) => why = w,
                }
            }
            Err(why)
        }
        (
            Entity::Face {
                of: Of::DirectionOfFace,
                name,
            },
            Geometry::Direction(d),
        ) => {
            // a planar face whose normal it is, or a round face whose axis it is
            let list = faces(named, name)?;
            let mut why =
                "no planar or cylindrical face of that name along the copy's direction".to_string();
            for &f in &list {
                let Some(Surface::Plane { origin, normal, .. }) = &named.faces[f].surface else {
                    continue;
                };
                if !parallel(*normal, *d) {
                    continue;
                }
                match inside_plane_face(named, f, *origin, *normal) {
                    Ok(p) => return Ok(Pick::Face(p)),
                    Err(w) => why = w,
                }
            }
            if list.iter().any(|&f| {
                round_cylinder(named.faces[f].surface.as_ref())
                    .is_some_and(|(_, a, _)| parallel(a, *d))
            }) {
                return wall_pick(named, &list, |_, a, _| parallel(a, *d)).map(Pick::Circle);
            }
            Err(why)
        }
        (Entity::Edge { name, .. }, Geometry::Direction(d)) => {
            let keys = edges(named, name)?;
            // a straight edge along it: a point in its middle, the frame's z along it
            for k in &keys {
                let Some(e) = named.edges.get(k) else {
                    continue;
                };
                if let (Some(Curve::Line { direction, .. }), Some((a, b))) = (&e.curve, e.ends) {
                    if parallel(*direction, *d) {
                        return Ok(Pick::Edge(mul(add(a, b), 0.5), *d));
                    }
                }
            }
            // a circle edge whose normal it is: a rim of a cylindrical face
            for k in &keys {
                let Some(e) = named.edges.get(k) else {
                    continue;
                };
                if circle_of(e.curve.as_ref()).is_some_and(|(_, n, _, _)| parallel(n, *d)) {
                    if !named.faces.iter().any(|f| {
                        f.edges.contains(k) && round_cylinder(f.surface.as_ref()).is_some()
                    }) {
                        return Err("the circle is no rim of a cylindrical face: SolidCraft takes a round edge only there".into());
                    }
                    return on_circle(e)
                        .map(Pick::Circle)
                        .ok_or_else(|| "the circle has no point".into());
                }
            }
            Err("the named edge is no straight edge or circle along the copy's direction".into())
        }
        (
            Entity::Edge { name, .. },
            Geometry::Circle { centre, .. } | Geometry::Line { point: centre, .. },
        ) => {
            // a line copy of a circle edge is its axis
            let fits = |c: V3, r: f64| match &side.geometry {
                Geometry::Circle { radius, .. } => {
                    length(sub(c, *centre)) <= LENGTH && (r - radius).abs() <= LENGTH
                }
                Geometry::Line { point, direction } => off_line(c, *point, *direction) <= LENGTH,
                _ => false,
            };
            let keys = edges(named, name)?;
            let found = keys
                .iter()
                .filter_map(|k| Some((*k, named.edges.get(k)?)))
                .find(|(_, e)| circle_of(e.curve.as_ref()).is_some_and(|(c, _, _, r)| fits(c, r)));
            let Some((key, edge)) = found else {
                return Err("the named edge is no circle like the copy".into());
            };
            let rim = named
                .faces
                .iter()
                .any(|f| f.edges.contains(&key) && round_cylinder(f.surface.as_ref()).is_some());
            if !rim {
                return Err("the circle is no rim of a cylindrical face: SolidCraft takes a round edge only there".into());
            }
            on_circle(edge)
                .map(Pick::Circle)
                .ok_or_else(|| "the circle has no point".into())
        }
        _ => Err(format!(
            "a {} of {} is not looked for in the stored solid",
            side.geometry.kind(),
            side.entity.text()
        )),
    }
}

// ---- what a constraint asks of its placed sides -----------------------------------------

/// How far placed sides are from what their constraint asks: mm and radians, each given when
/// the rule has such a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Residual {
    pub length: Option<f64>,
    pub angle: Option<f64>,
    pub rule: &'static str,
}

impl Residual {
    pub fn holds(&self) -> bool {
        self.length.is_none_or(|v| v <= LENGTH) && self.angle.is_none_or(|v| v <= ANGLE)
    }
}

/// (angle between two lines whatever their sense, distance between them).
fn lines(p1: V3, d1: V3, p2: V3, d2: V3) -> (f64, f64) {
    let a = angle(d1, d2);
    let n = cross(d1, d2);
    let apart = match unit(n).filter(|_| length(n) > 1e-9) {
        Some(n) => dot(sub(p2, p1), n).abs(),
        None => off_line(p2, p1, d1),
    };
    (a.min(std::f64::consts::PI - a), apart)
}

/// The residual of `c` on its sides as they stand in the assembly (`placed`, one per side,
/// mm), by the rules of FORMAT.md "What the kinds mean on the geometry"; or why there is no
/// rule.
pub fn residual(c: &Constraint, placed: &[Geometry]) -> Result<Residual, String> {
    use std::f64::consts::{PI, TAU};
    let value = c.parameter(0);
    let mm = value
        .filter(|p| p.unit == Unit::Length)
        .map_or(0.0, |p| p.value);
    let radians = value
        .filter(|p| p.unit == Unit::Angle)
        .map_or(0.0, |p| p.stored);
    let no_rule = || {
        Err(format!(
            "no rule for {} of {}",
            c.kind.text(),
            placed
                .iter()
                .map(Geometry::kind)
                .collect::<Vec<_>>()
                .join(" and ")
        ))
    };
    let (Some(a), Some(b)) = (placed.first(), placed.get(1)) else {
        return no_rule();
    };
    let (turn_a, turn_b) = (c.turned(0), c.turned(1));
    let both = |length: f64, angle: f64, rule: &'static str| {
        Ok(Residual {
            length: Some(length),
            angle: Some(angle),
            rule,
        })
    };
    match c.kind {
        Kind::Mate | Kind::Flush => match (a, b) {
            (
                Geometry::Plane {
                    origin: o1,
                    normal: n1,
                },
                Geometry::Plane {
                    origin: o2,
                    normal: n2,
                },
            ) => {
                let against = if c.kind == Kind::Mate {
                    mul(*n2, -1.0)
                } else {
                    *n2
                };
                both(
                    (dot(sub(*o2, *o1), *n1) - mm).abs(),
                    angle(*n1, against),
                    if c.kind == Kind::Mate {
                        "mate of planes"
                    } else {
                        "flush"
                    },
                )
            }
            _ if c.kind == Kind::Flush => no_rule(),
            (
                Geometry::Line {
                    point: p1,
                    direction: d1,
                },
                Geometry::Line {
                    point: p2,
                    direction: d2,
                },
            ) => {
                let (free, apart) = lines(*p1, *d1, *p2, *d2);
                let directed = angle(*d1, if turn_b { mul(*d2, -1.0) } else { *d2 });
                both(
                    (apart - mm.abs()).abs(),
                    if turn_a { directed } else { free },
                    "mate of lines",
                )
            }
            (Geometry::Plane { origin, normal }, Geometry::Line { point, direction })
            | (Geometry::Line { point, direction }, Geometry::Plane { origin, normal }) => both(
                (dot(sub(*point, *origin), *normal) - mm).abs(),
                dot(*normal, *direction).abs().min(1.0).asin(),
                "mate of line and plane",
            ),
            (Geometry::Plane { origin, normal }, Geometry::Point(p))
            | (Geometry::Point(p), Geometry::Plane { origin, normal }) => Ok(Residual {
                length: Some((dot(sub(*p, *origin), *normal) - mm).abs()),
                angle: None,
                rule: "mate of point and plane",
            }),
            (Geometry::Line { point, direction }, Geometry::Point(p))
            | (Geometry::Point(p), Geometry::Line { point, direction }) => Ok(Residual {
                length: Some((off_line(*p, *point, *direction) - mm.abs()).abs()),
                angle: None,
                rule: "mate of point and line",
            }),
            (Geometry::Point(p), Geometry::Point(q)) => Ok(Residual {
                length: Some((length(sub(*p, *q)) - mm.abs()).abs()),
                angle: None,
                rule: "mate of points",
            }),
            _ => no_rule(),
        },
        Kind::Insert => match (
            if turn_a { a.turned() } else { a.clone() },
            if turn_b { b.turned() } else { b.clone() },
        ) {
            (
                Geometry::Circle {
                    centre: c1,
                    normal: n1,
                    ..
                },
                Geometry::Circle {
                    centre: c2,
                    normal: n2,
                    ..
                },
            ) => {
                let opposed = c.flags & OPPOSED != 0;
                let along = (dot(sub(c2, c1), n1) - mm).abs();
                both(
                    along.max(off_line(c2, c1, n1)),
                    angle(n1, if opposed { mul(n2, -1.0) } else { n2 }),
                    if opposed {
                        "insert, opposed"
                    } else {
                        "insert, aligned"
                    },
                )
            }
            _ => no_rule(),
        },
        Kind::Angle => {
            let (Some(d1), Some(d2)) = (a.direction(), b.direction()) else {
                return no_rule();
            };
            let apart = |x: f64, y: f64| {
                let d = (x - y).rem_euclid(TAU);
                d.min(TAU - d)
            };
            if c.flags & EXPLICIT != 0 {
                let Some(about) = placed.get(2).and_then(Geometry::direction) else {
                    return no_rule();
                };
                let signed = dot(cross(d1, d2), about).atan2(dot(d1, d2));
                return Ok(Residual {
                    length: None,
                    angle: Some(apart(signed, radians)),
                    rule: "angle about a reference vector",
                });
            }
            let (d1, d2) = (
                if turn_a { mul(d1, -1.0) } else { d1 },
                if turn_b { mul(d2, -1.0) } else { d2 },
            );
            let folded = radians.rem_euclid(TAU);
            let wanted = if folded > PI { TAU - folded } else { folded };
            let rule = if c.flags & OPPOSED != 0 {
                "angle, undirected"
            } else {
                "angle, directed"
            };
            Ok(Residual {
                length: None,
                angle: Some((angle(d1, d2) - wanted).abs()),
                rule,
            })
        }
        Kind::Tangent => match (a, b) {
            (
                Geometry::Plane { origin, normal },
                Geometry::Cylinder {
                    point,
                    axis,
                    radius,
                },
            )
            | (
                Geometry::Cylinder {
                    point,
                    axis,
                    radius,
                },
                Geometry::Plane { origin, normal },
            ) => {
                let wanted = (radius + mm) * if turn_a { 1.0 } else { -1.0 };
                both(
                    (dot(sub(*point, *origin), *normal) - wanted).abs(),
                    dot(*normal, *axis).abs().min(1.0).asin(),
                    "tangent of plane and cylinder",
                )
            }
            (
                Geometry::Cylinder {
                    point: p1,
                    axis: a1,
                    radius: r1,
                },
                Geometry::Cylinder {
                    point: p2,
                    axis: a2,
                    radius: r2,
                },
            ) => {
                let (free, apart) = lines(*p1, *a1, *p2, *a2);
                let off = if turn_a {
                    (apart - (r1 + r2 + mm)).abs()
                } else {
                    (apart - ((r1 - r2).abs() + mm).abs())
                        .abs()
                        .min((apart - ((r1 - r2).abs() - mm).abs()).abs())
                };
                both(
                    off,
                    free,
                    if turn_a {
                        "tangent of cylinders, outside"
                    } else {
                        "tangent of cylinders, inside"
                    },
                )
            }
            _ => no_rule(),
        },
        kind if kind.is_joint() => {
            let Some(m) = JointMeasure::of(placed) else {
                return no_rule();
            };
            let gap = c.joint_gap();
            // the frames' z: against each other when flipped, else alike
            let z = if c.joint_flipped() { PI - m.z } else { m.z };
            let [x, y, along] = m.at;
            let off = |parts: &[f64]| parts.iter().map(|v| v * v).sum::<f64>().sqrt();
            let (length, angle, rule) = match kind {
                Kind::JointRigid => (
                    off(&[x, y, along - gap]),
                    Some(z.max(m.turn.abs())),
                    "joint rigid: the frames equal, the gap along z",
                ),
                Kind::JointRotational => (
                    off(&[x, y, along - gap]),
                    Some(z),
                    "joint rotational: one origin (the gap along z), one axis",
                ),
                Kind::JointCylindrical => (off(&[x, y]), Some(z), "joint cylindrical: one axis"),
                Kind::JointSlider => (
                    off(&[y, along - gap]),
                    Some(z.max(m.turn.abs())),
                    "joint slider: along x, nothing turned",
                ),
                Kind::JointPlanar => (
                    (along - gap).abs(),
                    Some(z),
                    "joint planar: one plane (the gap along z)",
                ),
                _ => (off(&m.at), None, "joint ball: one point"),
            };
            Ok(Residual {
                length: Some(length),
                angle,
                rule,
            })
        }
        _ => no_rule(),
    }
}

/// How the two frames of a joint stand to each other where its sides are placed: side 1's
/// frame seen from side 2's (docs/inventor/FORMAT.md "Joints").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointMeasure {
    /// Side 1's origin in side 2's frame, mm.
    pub at: V3,
    /// The angle from side 2's x to side 1's x about side 2's z, radians (−π to π).
    pub turn: f64,
    /// The angle between the two z, radians (0: alike, π: against each other).
    pub z: f64,
}

impl JointMeasure {
    /// Of the placed sides of a joint: two frames.
    pub fn of(placed: &[Geometry]) -> Option<JointMeasure> {
        let (Some(Geometry::Frame(f1)), Some(Geometry::Frame(f2))) =
            (placed.first(), placed.get(1))
        else {
            return None;
        };
        let axis = |f: &Placement, j: usize| [f.rotation[0][j], f.rotation[1][j], f.rotation[2][j]];
        let (x1, z1) = (axis(f1, 0), axis(f1, 2));
        let (x2, y2, z2) = (axis(f2, 0), axis(f2, 1), axis(f2, 2));
        let d = sub(f1.translation, f2.translation);
        Some(JointMeasure {
            at: [dot(d, x2), dot(d, y2), dot(d, z2)],
            turn: dot(cross(x2, x1), z2).atan2(dot(x2, x1)),
            z: angle(z1, z2),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_inside_the_hull_of_points_around_it() {
        let h = hull(vec![
            [0.0, 0.0],
            [4.0, 0.0],
            [2.0, 1.0],
            [4.0, 4.0],
            [0.0, 4.0],
            [1.0, 3.0],
        ]);
        assert_eq!(h.len(), 4);
        assert!(in_hull(&h, [2.0, 2.0]) && in_hull(&h, [2.0, 1.0]));
        assert!(!in_hull(&h, [5.0, 2.0]) && !in_hull(&h, [2.0, -0.1]));
    }
    use crate::brep::{NamedEdge, NamedFace};
    use std::f64::consts::PI;

    /// Bytes of a node, written field by field.
    #[derive(Default)]
    struct B(Vec<u8>);

    impl B {
        fn zeros(mut self, n: usize) -> B {
            self.0.extend(std::iter::repeat_n(0, n));
            self
        }
        fn bytes(mut self, v: &[u8]) -> B {
            self.0.extend(v);
            self
        }
        fn u8(mut self, v: u8) -> B {
            self.0.push(v);
            self
        }
        fn u16(mut self, v: u16) -> B {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn u32(mut self, v: u32) -> B {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn r(self, node: u32) -> B {
            self.u32(if node == 0 { 0 } else { node | 0x8000_0000 })
        }
        fn f64s(mut self, v: &[f64]) -> B {
            for x in v {
                self.0.extend(x.to_le_bytes());
            }
            self
        }
        fn text(mut self, t: &str) -> B {
            let units: Vec<u16> = t.encode_utf16().collect();
            self = self.u32(units.len() as u32);
            for u in units {
                self.0.extend(u.to_le_bytes());
            }
            self
        }
        /// A list of the given kind: its head, the prefix of a list with entries, the entries.
        fn list(mut self, kind: u16, entries: &[u32]) -> B {
            self = self.u16(kind).u16(0x3000).u32(entries.len() as u32);
            if !entries.is_empty() {
                self = self.zeros(if kind == 8 { 4 } else { 8 });
            }
            entries.iter().fold(self, |b, e| b.r(*e))
        }
        fn pairs(mut self, entries: &[(i32, i32)]) -> B {
            self = self.u16(2).u16(0x3000).u32(entries.len() as u32);
            if !entries.is_empty() {
                self = self.zeros(8);
            }
            entries
                .iter()
                .fold(self, |b, e| b.u32(e.0 as u32).u32(e.1 as u32))
        }
        fn head(self, l: &ConstraintLayout, first: u32, flags: u32, index: u32) -> B {
            self.zeros(6)
                .r(first)
                .u32(flags)
                .zeros(l.content_pad)
                .r(0)
                .u32(index)
        }
        /// The common start of a name entry.
        fn entry(self) -> B {
            self.zeros(6).u32(0).list(2, &[]).zeros(28)
        }
    }

    const WALL: FaceName = FaceName::Generated {
        sweep: true,
        makers: Vec::new(),
        entity: 4,
        second: 1,
        kind: 20,
    };

    fn wall(makers: &[(i32, i32)]) -> FaceName {
        match WALL {
            FaceName::Generated {
                sweep,
                entity,
                second,
                kind,
                ..
            } => FaceName::Generated {
                sweep,
                makers: makers.to_vec(),
                entity,
                second,
                kind,
            },
            other => other,
        }
    }

    /// An insert between a circle of a part (occurrence 2) and a work plane's stand-in of
    /// the assembly itself, as release `year` writes it; `label`: the name the user gave.
    fn segment(year: u32, label: &str) -> Vec<RawNode> {
        let l = ConstraintLayout::for_year(year);
        let circle = |b: B, context: u32, centre: [f64; 3]| {
            b.head(&l, 0, 0, 0)
                .zeros(l.header_pad)
                .u32(0)
                .r(context)
                .zeros(l.extra + 4)
                .f64s(&centre)
                .f64s(&[0.0, 0.0, 2.0, 1.0, 0.0, 0.0, 0.5, 0.0, 6.28])
                .zeros(4)
        };
        let context = |path: &str| {
            B::default()
                .zeros(layouts::CONTEXT_TEXT_AT + l.content_pad)
                .text("DCx")
                .text(path)
                .u16(1)
        };
        let data = vec![
            (GROUP, B::default().zeros(30)),
            (
                LABEL,
                B::default()
                    .zeros(layouts::LABEL_POSITION_AT + l.content_pad)
                    .u32(9)
                    .list(2, &[])
                    .text(label),
            ),
            (
                "4e86f047",
                B::default()
                    .head(&l, 2, 0x200 | TURNED[0] | OPPOSED, 7)
                    .u32(0xFFFF_FFFF)
                    .r(1)
                    .u8(5)
                    .list(2, &[4, 5])
                    .list(2, &[6])
                    .u8(0)
                    .u32(3)
                    .u32(0x2000)
                    .u8(3),
            ),
            (SIDE, B::default().zeros(6).r(0).r(8).u32(0)),
            (SIDE, B::default().zeros(6).r(0).r(9).u32(0)),
            (HOLDER, B::default().zeros(6).u16(3).r(7).u32(0)),
            (
                PARAMETER,
                B::default()
                    .head(&l, 0, 0, 0)
                    .zeros(l.header_pad)
                    .text("d5")
                    .zeros(4)
                    .r(0)
                    .r(0)
                    .f64s(&[1.0, 0.25]),
            ),
            ("9e43716a", circle(B::default(), 10, [1.0, 2.0, 3.0])),
            ("9e43716a", circle(B::default(), 0, [0.0, 0.0, 0.0])),
            (CONTEXT, context("2")),
            (CONTEXT, context("16:10")),
            (
                NAME_TABLE,
                B::default()
                    .zeros(6)
                    .r(0)
                    .u32(0)
                    .u32(2)
                    .u32(5)
                    .r(13)
                    .u32(6)
                    .r(14),
            ),
            (
                "f4360d18",
                B::default()
                    .entry()
                    .r(0)
                    .u32(0)
                    .r(0)
                    .u32(0)
                    .u8(1)
                    .pairs(&[(12, -1)])
                    .u32(1)
                    .r(12)
                    .u32(6)
                    .u8(4)
                    .pairs(&[])
                    .r(12)
                    .u32(6)
                    .u32(0)
                    .u32(4)
                    .u32(2),
            ),
            (
                "0645c2a5",
                B::default()
                    .entry()
                    .pairs(&[(12, -1)])
                    .u32(0)
                    .u32(1)
                    .u32(4)
                    .u32(20),
            ),
            (
                "6ca92d02",
                B::default()
                    .head(&l, 0, 0, 0)
                    .u32(0xFFFF_FFFF)
                    .u16(0x0500)
                    .u32(0)
                    .text("PmDCSegment::a:b:6")
                    .text("2")
                    .u16(1)
                    .u32(2)
                    .zeros(l.extra)
                    .u32(2)
                    .list(8, &[])
                    .list(8, &[])
                    .u8(0)
                    .r(8)
                    .r(12)
                    .u32(5)
                    .u8(1),
            ),
            (
                "0c48b861",
                B::default()
                    .head(&l, 0, 0, 0)
                    .u32(0xFFFF_FFFF)
                    .r(9)
                    .u16(0x0501)
                    .r(1)
                    .u32(3)
                    .zeros(l.extra),
            ),
        ];
        data.into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    /// A projected reference (an edge of occurrence 1 in a sketch of occurrence 2) and an
    /// add-in's association, as release `year` writes them.
    fn reference_segment(year: u32) -> Vec<RawNode> {
        let l = ConstraintLayout::for_year(year);
        let context = |path: &str| {
            B::default()
                .zeros(layouts::CONTEXT_TEXT_AT + l.content_pad)
                .text("DCx")
                .text(path)
                .u16(1)
        };
        let copy = |context: u32, id: u8, curves: &[u32]| {
            B::default()
                .head(&l, 0, 0, 0)
                .zeros(l.header_pad)
                .u32(0)
                .r(context)
                .zeros(l.extra + 4)
                .bytes(&[id; 16])
                .list(2, curves)
        };
        let curve = |code: u32, numbers: &[f64]| {
            B::default()
                .head(&l, 0, 0, 0)
                .zeros(l.header_pad)
                .u32(code)
                .f64s(numbers)
                .u32(1)
                .u32(1)
                .u32(1)
                .u8(0)
        };
        let node = |kind: u8, sides: &[u32]| {
            B::default()
                .head(&l, 0, 0x200, 7)
                .u32(0xFFFF_FFFF)
                .r(1)
                .u8(kind)
                .list(2, sides)
                .list(2, &[])
                .u8(0)
                .u32(4)
                .u32(0)
                .bytes(&vec![3; l.end])
        };
        let data = vec![
            (GROUP, B::default().zeros(30)),
            ("1e9612ba", node(11, &[3, 4])),
            (SIDE, B::default().zeros(6).r(14).r(5).u32(0)),
            (SIDE, B::default().zeros(6).r(15).r(6).u32(0)),
            ("76cf355f", copy(7, 0xA1, &[9])),
            ("f076940a", copy(8, 0xB2, &[10, 11, 12, 13]).u32(77)),
            (CONTEXT, context("1")),
            (CONTEXT, context("2")),
            (
                CURVE,
                curve(
                    layouts::CURVE_CIRCLE,
                    &[
                        0.0, 0.0, 3.81, 0.0, 0.0, -2.0, 1.0, 0.0, 0.0, 5.0, -3.0, 3.0,
                    ],
                ),
            ),
            (
                CURVE,
                curve(
                    layouts::CURVE_CIRCLE,
                    &[0.1, 0.2, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 5.0, 0.0, 6.0],
                ),
            ),
            (
                CURVE,
                curve(layouts::CURVE_SEGMENT, &[1.0, 2.0, 0.0, 0.0, 8.5, 0.0]),
            ),
            (CURVE, curve(layouts::CURVE_POINT, &[0.5, 0.25, 0.0])),
            (CURVE, curve(layouts::CURVE_SPLINE, &[0.0; 9])),
            ("90874d61", B::default().zeros(30)),
            ("90874d61", B::default().zeros(30)),
            ("fa0306f9", node(12, &[3, 4]).text("com.example.Maker")),
        ];
        data.into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    #[test]
    fn a_projected_reference_reads_its_curves_and_an_association_its_owner() {
        for year in [2013, 2017, 2019, 2022, 2024] {
            let read = read(&reference_segment(year), year);
            assert!(read.unread.is_empty(), "{year}: {:?}", read.unread);
            let [reference, association] = read.constraints.as_slice() else {
                panic!("{year}: {} constraints", read.constraints.len())
            };
            assert_eq!(
                (
                    reference.kind,
                    reference.kind.text().as_str(),
                    &reference.owner
                ),
                (Kind::ProjectedReference, "projected reference", &None),
                "{year}"
            );
            assert_eq!(reference.name, None, "{year}");
            let [source, sketch] = reference.sides.as_slice() else {
                panic!("{year}: sides")
            };
            assert_eq!(
                (source.path.as_slice(), sketch.path.as_slice()),
                (&[1][..], &[2][..]),
                "{year}"
            );
            let circle = |centre: V3, normal: V3, from: f64, to: f64| RefCurve::Circle {
                centre,
                normal,
                radius: 50.0,
                from,
                to,
            };
            assert_eq!(
                source.geometry,
                Geometry::Curves {
                    id: [0xA1; 16],
                    curves: vec![circle([0.0, 0.0, 38.1], [0.0, 0.0, -1.0], -3.0, 3.0)]
                },
                "{year}"
            );
            let flat = vec![
                circle([1.0, 2.0, 0.0], [0.0, 0.0, 1.0], 0.0, 6.0),
                RefCurve::Segment {
                    start: [10.0, 20.0, 0.0],
                    vector: [0.0, 85.0, 0.0],
                },
                RefCurve::Point([5.0, 2.5, 0.0]),
                RefCurve::Other("spline"),
            ];
            assert_eq!(
                sketch.geometry,
                Geometry::Curves {
                    id: [0xB2; 16],
                    curves: flat
                },
                "{year}"
            );
            assert_eq!(sketch.geometry.kind(), "curves");
            // placed: points move, vectors and normals turn
            let quarter = Placement {
                rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                translation: [100.0, 0.0, 0.0],
            };
            let Geometry::Curves { curves, .. } = sketch.geometry.placed(&quarter) else {
                panic!()
            };
            assert_eq!(
                curves[1],
                RefCurve::Segment {
                    start: [80.0, 10.0, 0.0],
                    vector: [-85.0, 0.0, 0.0]
                },
                "{year}"
            );
            assert_eq!(
                (association.kind, association.owner.as_deref()),
                (Kind::AddInAssociation, Some("com.example.Maker")),
                "{year}"
            );
            assert_eq!(association.kind.text(), "add-in association");
        }
    }

    #[test]
    fn a_constraint_reads_the_same_in_every_release() {
        for year in [2012, 2017, 2019, 2022, 2024] {
            let read = read(&segment(year, ""), year);
            assert!(read.unread.is_empty(), "{year}: {:?}", read.unread);
            let [c] = read.constraints.as_slice() else {
                panic!("{year}: {} constraints", read.constraints.len())
            };
            assert_eq!(
                (c.kind, c.name.as_deref(), c.renamed, c.number, c.index),
                (Kind::Insert, Some("Insert:3"), false, 3, 7)
            );
            assert!(c.turned(0) && !c.turned(1) && !c.suppressed() && c.flags & OPPOSED != 0);
            assert_eq!(c.state, (0, 0x2000));
            let value = c.parameter(0).expect("value");
            assert_eq!(
                (value.name.as_str(), value.unit, value.value, value.role),
                ("d5", Unit::Length, 2.5, 3)
            );
            assert!(c.parameter(1).is_none());
            let [a, b] = c.sides.as_slice() else {
                panic!("sides")
            };
            assert_eq!(a.path, vec![2]);
            assert_eq!(
                a.geometry,
                Geometry::Circle {
                    centre: [10.0, 20.0, 30.0],
                    normal: [0.0, 0.0, 1.0],
                    radius: 5.0
                }
            );
            let makers = [(12, -1)];
            let name = EdgeName {
                faces: vec![wall(&makers)],
                swept: Some((makers.to_vec(), 4, 2)),
            };
            assert_eq!(a.entity, Entity::Edge { of: Of::Edge, name }, "{year}");
            assert!(b.path.is_empty());
            assert_eq!(
                b.entity,
                Entity::Work {
                    own: true,
                    index: Some(3),
                    what: "work plane"
                }
            );
        }
    }

    /// A rotational joint of two parts (occurrences 2 and 3) as release `year` writes it:
    /// flipped, with a gap, an angle and limits of the angle, both in use. Side 1's frame
    /// stands at (10, 20, 30) mm with x along y and z along −z; side 2's at the origin, plain.
    fn joint_segment(year: u32) -> Vec<RawNode> {
        let l = ConstraintLayout::for_year(year);
        // a frame: the masks over the 16 cells (bit i: cell i is 1, or 0), then the open cells
        let frame = |context: u32, ones: u16, zeros: u16, open: &[f64]| {
            B::default()
                .head(&l, 0, 0, 0)
                .zeros(l.header_pad)
                .u32(0)
                .r(context)
                .zeros(l.extra + 4)
                .u16(ones)
                .u16(zeros)
                .f64s(open)
        };
        let context = |path: &str| {
            B::default()
                .zeros(layouts::CONTEXT_TEXT_AT + l.content_pad)
                .text("DCx")
                .text(path)
                .u16(1)
        };
        let holder =
            |role: u16, parameter: u32| B::default().zeros(6).u16(role).r(parameter).u32(0);
        let parameter = |stored: f64| {
            B::default()
                .head(&l, 0, 0, 0)
                .zeros(l.header_pad)
                .text("d7")
                .zeros(4)
                .r(0)
                .r(0)
                .f64s(&[1.0, stored])
        };
        let data = vec![
            (GROUP, B::default().zeros(30)),
            (
                LABEL,
                B::default()
                    .zeros(layouts::LABEL_POSITION_AT + l.content_pad)
                    .u32(9)
                    .list(2, &[])
                    .text(""),
            ),
            (
                "4e86f047",
                B::default()
                    .head(&l, 2, 0x200, 4)
                    .u32(0xFFFF_FFFF)
                    .r(1)
                    .u8(14)
                    .list(2, &[4, 5])
                    .list(2, &[6, 7, 8, 9])
                    .u8(0)
                    .u32(2)
                    .u32(JOINT_FLIPPED | JOINT_ANGLE_LIMITS[0] | JOINT_ANGLE_LIMITS[1] | 0x1000)
                    .u8(0),
            ),
            (SIDE, B::default().zeros(6).r(0).r(14).u32(0)),
            (SIDE, B::default().zeros(6).r(0).r(15).u32(0)),
            (HOLDER, holder(ROLE_GAP, 10)),
            (HOLDER, holder(ROLE_ANGLE, 11)),
            (HOLDER, holder(ROLE_ANGLE_LIMITS[0], 12)),
            (HOLDER, holder(ROLE_ANGLE_LIMITS[1], 13)),
            (PARAMETER, parameter(0.25)),
            (PARAMETER, parameter(std::f64::consts::FRAC_PI_2)),
            (PARAMETER, parameter(PI)),
            (PARAMETER, parameter(-PI / 4.0)),
            // rows (0 1 0 | 1), (1 0 0 | 2), (0 0 −1 | 3): cell 10 is in both masks
            (
                "55ce9b23",
                frame(
                    16,
                    0b1000_0100_0001_0010,
                    0b0111_0111_0110_0101,
                    &[1.0, 2.0, 3.0],
                ),
            ),
            // the identity at the origin: no open cell
            (
                "55ce9b23",
                frame(17, 0b1000_0100_0010_0001, 0b0111_1011_1101_1110, &[]),
            ),
            (CONTEXT, context("2")),
            (CONTEXT, context("3")),
            // side 1's frame is made from the point 19, which no proxy names
            (
                "c9a8bc23",
                B::default()
                    .head(&l, 0, 0x10_0200, 0)
                    .u32(0xFFFF_FFFF)
                    .u8(0)
                    .u32(0x1000)
                    .r(19)
                    .r(0)
                    .r(0)
                    .zeros(16)
                    .r(14),
            ),
            ("ce52df3e", B::default().zeros(40)),
        ];
        data.into_iter()
            .enumerate()
            .map(|(i, (t, b))| RawNode {
                number: i as u32 + 1,
                type_id: t.to_string(),
                data: b.0,
            })
            .collect()
    }

    #[test]
    fn a_joint_reads_its_frames_values_and_limits_in_every_release() {
        for year in [2015, 2017, 2019, 2022, 2024] {
            let read = read(&joint_segment(year), year);
            assert!(read.unread.is_empty(), "{year}: {:?}", read.unread);
            let [c] = read.constraints.as_slice() else {
                panic!("{year}: {} constraints", read.constraints.len())
            };
            assert_eq!(
                (c.kind, c.name.as_deref(), c.number),
                (Kind::JointRotational, Some("Rotational:2"), 2)
            );
            assert!(c.kind.is_joint() && c.joint_flipped() && c.parameter(0).is_none());
            assert_eq!(c.joint_gap(), 2.5);
            assert!((c.role(ROLE_ANGLE).expect("angle").value - 90.0).abs() < 1e-9);
            let limits = c.joint_limits(true).expect("limits");
            assert!(
                (limits.start - 180.0).abs() < 1e-9
                    && (limits.end + 45.0).abs() < 1e-9
                    && limits.in_use == [true, true]
            );
            assert!(c.joint_limits(false).is_none());
            let [a, b] = c.sides.as_slice() else {
                panic!("sides")
            };
            assert_eq!((a.path.as_slice(), b.path.as_slice()), (&[2][..], &[3][..]));
            let frame = Placement {
                rotation: [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
                translation: [10.0, 20.0, 30.0],
            };
            assert_eq!(a.geometry, Geometry::Frame(frame), "{year}");
            assert_eq!(b.geometry, Geometry::Frame(Placement::IDENTITY), "{year}");
            assert_eq!(
                a.entity,
                Entity::Unknown("the origin of the frame has no proxy that is decoded".into()),
                "{year}"
            );
        }
    }

    /// A frame at `origin` with its x turned `turn` degrees about z, its z up or down.
    fn frame(origin: V3, turn: f64, up: bool) -> Geometry {
        let (s, c) = turn.to_radians().sin_cos();
        let z = if up { 1.0 } else { -1.0 };
        // columns x, y = z × x, z
        Geometry::Frame(Placement {
            rotation: [[c, -s * z, 0.0], [s, c * z, 0.0], [0.0, 0.0, z]],
            translation: origin,
        })
    }

    fn joint(kind: Kind, flipped: bool, gap: f64) -> Constraint {
        let mut c = asks(kind, 0, None);
        c.state.1 = if flipped { JOINT_FLIPPED } else { 0 };
        c.parameters.push(Parameter {
            role: ROLE_GAP,
            name: "d1".into(),
            unit: Unit::Length,
            value: gap,
            stored: gap / MM,
        });
        c
    }

    #[test]
    fn a_joint_is_measured_as_side_1_seen_from_side_2() {
        // side 2 turned 30°: side 1 stands 3 along its x, 4 along its y, 5 up, turned 20° more
        let (s, c) = 30f64.to_radians().sin_cos();
        let at = [100.0 + 3.0 * c - 4.0 * s, 3.0 * s + 4.0 * c, 5.0];
        let m = JointMeasure::of(&[frame(at, 50.0, true), frame([100.0, 0.0, 0.0], 30.0, true)])
            .expect("two frames");
        for (got, want) in m.at.iter().zip([3.0, 4.0, 5.0]) {
            assert!((got - want).abs() < 1e-12, "{:?}", m.at);
        }
        assert!((m.turn.to_degrees() - 20.0).abs() < 1e-9 && m.z == 0.0);
        let against =
            JointMeasure::of(&[frame(at, 10.0, false), frame([100.0, 0.0, 0.0], 30.0, true)])
                .expect("two frames");
        assert!((against.turn.to_degrees() + 20.0).abs() < 1e-9 && (against.z - PI).abs() < 1e-12);
        assert!(
            JointMeasure::of(&[frame(at, 0.0, true), Geometry::Direction([0.0, 0.0, 1.0])])
                .is_none()
        );
    }

    #[test]
    fn each_kind_of_joint_holds_what_it_fixes_and_leaves_the_rest_free() {
        let base = frame([0.0, 0.0, 0.0], 0.0, true);
        let holds = |c: &Constraint, one: Geometry| {
            residual(c, &[one, base.clone()]).expect("a rule").holds()
        };
        // rigid: the frames equal but for the gap; not turned, not beside, not flipped unasked
        let rigid = joint(Kind::JointRigid, false, 5.0);
        assert!(holds(&rigid, frame([0.0, 0.0, 5.0], 0.0, true)));
        assert!(!holds(&rigid, frame([0.0, 0.0, 5.0], 10.0, true)));
        assert!(!holds(&rigid, frame([0.0, 1.0, 5.0], 0.0, true)));
        assert!(!holds(&rigid, frame([0.0, 0.0, 0.0], 0.0, true)));
        assert!(!holds(&rigid, frame([0.0, 0.0, 5.0], 0.0, false)));
        assert!(holds(
            &joint(Kind::JointRigid, true, 5.0),
            frame([0.0, 0.0, 5.0], 0.0, false)
        ));
        // rotational: any turn about z; flipped by the bit only
        let rotational = joint(Kind::JointRotational, true, 0.0);
        assert!(holds(&rotational, frame([0.0, 0.0, 0.0], 77.0, false)));
        assert!(!holds(&rotational, frame([0.0, 0.0, 0.0], 77.0, true)));
        assert!(!holds(&rotational, frame([0.0, 0.0, 2.0], 77.0, false)));
        // cylindrical: any turn, anywhere along z
        let cylindrical = joint(Kind::JointCylindrical, false, 0.0);
        assert!(holds(&cylindrical, frame([0.0, 0.0, 12.0], 33.0, true)));
        assert!(!holds(&cylindrical, frame([1.0, 0.0, 12.0], 33.0, true)));
        // slider: anywhere along x, the gap along z, not turned
        let slider = joint(Kind::JointSlider, false, 3.0);
        assert!(holds(&slider, frame([40.0, 0.0, 3.0], 0.0, true)));
        assert!(!holds(&slider, frame([40.0, 1.0, 3.0], 0.0, true)));
        assert!(!holds(&slider, frame([40.0, 0.0, 0.0], 0.0, true)));
        assert!(!holds(&slider, frame([40.0, 0.0, 3.0], 5.0, true)));
        // planar: anywhere in the plane, any turn
        let planar = joint(Kind::JointPlanar, false, 0.0);
        assert!(holds(&planar, frame([40.0, -7.0, 0.0], 5.0, true)));
        assert!(!holds(&planar, frame([40.0, -7.0, 1.0], 5.0, true)));
        // ball: one point, turned any way
        let ball = joint(Kind::JointBall, false, 0.0);
        assert!(holds(&ball, frame([0.0, 0.0, 0.0], 5.0, false)));
        assert!(!holds(&ball, frame([0.0, 0.5, 0.0], 5.0, false)));
        // one of the two sides is no frame: no rule
        assert!(residual(
            &rigid,
            &[Geometry::Direction([0.0, 0.0, 1.0]), base.clone()]
        )
        .is_err());
    }

    #[test]
    fn limits_are_in_use_by_their_bits() {
        let mut c = joint(Kind::JointSlider, false, 0.0);
        for (role, value) in [(ROLE_SLIDE_LIMITS[0], 38.1), (ROLE_SLIDE_LIMITS[1], -38.1)] {
            c.parameters.push(Parameter {
                role,
                name: "d2".into(),
                unit: Unit::Length,
                value,
                stored: value / MM,
            });
        }
        assert!(c.joint_limits(false).is_none());
        c.state.1 |= JOINT_SLIDE_LIMITS[0];
        assert_eq!(
            c.joint_limits(false),
            Some(JointLimits {
                start: 38.1,
                end: -38.1,
                in_use: [true, false]
            })
        );
        c.state.1 |= JOINT_SLIDE_LIMITS[1];
        assert_eq!(c.joint_limits(false).map(|l| l.in_use), Some([true, true]));
        assert!(c.joint_limits(true).is_none());
    }

    #[test]
    fn the_label_gives_the_name_and_a_broken_node_is_named() {
        let mut nodes = segment(2020, "Drive Me");
        let read_named = read(&nodes, 2020);
        assert_eq!(
            (
                read_named.constraints[0].name.as_deref(),
                read_named.constraints[0].renamed
            ),
            (Some("Drive Me"), true)
        );
        nodes[2].data.truncate(40);
        let broken = read(&nodes, 2020);
        assert!(broken.constraints.is_empty());
        assert_eq!(
            broken.unread,
            vec![(
                3,
                "4e86f047".to_string(),
                "its fields do not read".to_string()
            )]
        );
        // a node that may hold one kind only and holds another
        let mut other = segment(2020, "");
        other[2].type_id = "4e86f048".into();
        assert_eq!(
            read(&other, 2020).unread[0].2,
            "kind 5 in a node of another kind"
        );
    }

    /// A cylinder of radius 5 from z = 0 to z = 10 swept by entity 4 of feature 12; only its
    /// start cap carries the feature's name.
    fn part() -> Named {
        let circle = |z: f64| NamedEdge {
            curve: Some(Curve::Ellipse {
                centre: [0.0, 0.0, z],
                normal: [0.0, 0.0, 1.0],
                major: [1.0, 0.0, 0.0],
                radius: 5.0,
                ratio: 1.0,
            }),
            ends: Some(([5.0, 0.0, z], [5.0, 0.0, z])),
        };
        let name = |tail: [i32; 3]| {
            vec![(
                "NMx_Sweep_Generated_Brep_tag".to_string(),
                [vec![38, 1, 12, -1], tail.to_vec(), vec![0, 0, 0]].concat(),
            )]
        };
        Named {
            faces: vec![
                NamedFace {
                    names: name([0, 0, 4]),
                    surface: Some(Surface::Plane {
                        origin: [0.0; 3],
                        normal: [0.0, 0.0, 1.0],
                        u: [1.0, 0.0, 0.0],
                    }),
                    forward: false,
                    edges: vec![100],
                },
                NamedFace {
                    names: name([4, 1, 20]),
                    surface: Some(Surface::Cone {
                        centre: [0.0; 3],
                        axis: [0.0, 0.0, 1.0],
                        major: [1.0, 0.0, 0.0],
                        radius: 5.0,
                        ratio: 1.0,
                        sine: 0.0,
                        cosine: 1.0,
                    }),
                    forward: true,
                    edges: vec![100, 101],
                },
            ],
            edges: HashMap::from([(100, circle(0.0)), (101, circle(10.0))]),
        }
    }

    #[test]
    fn entities_are_found_by_their_names() {
        let named = part();
        let makers = [(12, -1)];
        assert_eq!(faces(&named, &wall(&makers)), Ok(vec![1]));
        // the second number belongs to the name
        let plain = FaceName::Generated {
            sweep: true,
            makers: makers.to_vec(),
            entity: 4,
            second: 0,
            kind: 20,
        };
        assert_eq!(faces(&named, &plain), Ok(vec![]));
        // a derived part's first maker is not in the solid's names
        assert_eq!(faces(&named, &wall(&[DERIVED, (12, -1)])), Ok(vec![1]));
        assert_eq!(
            faces(&named, &FaceName::Other("b1ed010f".into())),
            Err("face entry b1ed010f".into())
        );
        // the start of the swept face: its edge with the start cap
        let start = EdgeName {
            faces: vec![wall(&makers)],
            swept: Some((makers.to_vec(), 4, 2)),
        };
        assert_eq!(edges(&named, &start), Ok(vec![100]));
        // its end: the end cap is another feature's face, so every edge of the face
        let end = EdgeName {
            faces: vec![wall(&makers)],
            swept: Some((makers.to_vec(), 4, 10)),
        };
        assert_eq!(edges(&named, &end), Ok(vec![100, 101]));
        assert_eq!(
            edges(
                &named,
                &EdgeName {
                    faces: vec![],
                    swept: None
                }
            ),
            Err("the edge names no face".into())
        );

        let side = |geometry: Geometry, entity: Entity| Side {
            side_type: SIDE.into(),
            path: vec![2],
            geometry,
            entity,
        };
        // the copy tells the two edges apart and gives the circle its sense
        let top = Geometry::Circle {
            centre: [0.0, 0.0, 10.0],
            normal: [0.0, 0.0, -1.0],
            radius: 5.0,
        };
        let found = resolve(
            &named,
            &side(
                top.clone(),
                Entity::Edge {
                    of: Of::Edge,
                    name: end.clone(),
                },
            ),
        )
        .unwrap();
        assert_eq!(
            found,
            Resolved {
                geometry: top,
                candidates: 2,
                agrees: true
            }
        );
        // a copy that is no edge of the face
        let off = Geometry::Circle {
            centre: [0.0, 0.0, 7.0],
            normal: [0.0, 0.0, 1.0],
            radius: 5.0,
        };
        assert!(
            !resolve(
                &named,
                &side(
                    off,
                    Entity::Edge {
                        of: Of::Edge,
                        name: end.clone()
                    }
                )
            )
            .unwrap()
            .agrees
        );
        // a plane takes the face's outward normal, an axis the copy's sense
        let cap = FaceName::Generated {
            sweep: true,
            makers: makers.to_vec(),
            entity: 0,
            second: 0,
            kind: 4,
        };
        let bottom = Geometry::Plane {
            origin: [3.0, 4.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        };
        let found = resolve(
            &named,
            &side(
                bottom,
                Entity::Face {
                    of: Of::Face,
                    name: cap.clone(),
                },
            ),
        )
        .unwrap();
        assert_eq!(
            found.geometry,
            Geometry::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, -1.0]
            }
        );
        assert!(found.agrees);
        let up = Geometry::Plane {
            origin: [3.0, 4.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        assert!(
            !resolve(
                &named,
                &side(
                    up,
                    Entity::Face {
                        of: Of::Face,
                        name: cap
                    }
                )
            )
            .unwrap()
            .agrees
        );
        let axis = Geometry::Line {
            point: [0.0, 0.0, 7.0],
            direction: [0.0, 0.0, -1.0],
        };
        let found = resolve(
            &named,
            &side(
                axis,
                Entity::Face {
                    of: Of::AxisOfFace,
                    name: wall(&makers),
                },
            ),
        )
        .unwrap();
        assert_eq!(
            found.geometry,
            Geometry::Line {
                point: [0.0; 3],
                direction: [0.0, 0.0, -1.0]
            }
        );
        assert!(found.agrees);
        // the end of an edge
        let corner = Geometry::Point([5.0, 0.0, 10.0]);
        let found = resolve(
            &named,
            &side(
                corner.clone(),
                Entity::Edge {
                    of: Of::PointOnEdge(1.0),
                    name: end,
                },
            ),
        )
        .unwrap();
        assert_eq!((found.geometry, found.agrees), (corner, true));
        let work = Entity::Work {
            own: false,
            index: Some(3),
            what: "work plane",
        };
        assert_eq!(
            resolve(&named, &side(Geometry::Point([0.0; 3]), work)),
            Err("work plane: not in the stored solid".into())
        );
    }

    fn asks(kind: Kind, flags: u32, value: Option<(Unit, f64)>) -> Constraint {
        let parameters = value
            .map(|(unit, stored)| Parameter {
                role: if unit == Unit::Angle { 4 } else { 3 },
                name: "d1".into(),
                unit,
                value: if unit == Unit::Angle {
                    stored.to_degrees()
                } else {
                    stored * MM
                },
                stored,
            })
            .into_iter()
            .collect();
        Constraint {
            node: 1,
            node_type: "4e86f047".into(),
            index: 1,
            kind,
            name: None,
            renamed: false,
            number: 1,
            flags,
            state: (0, 0),
            parameters,
            sides: Vec::new(),
            owner: None,
        }
    }

    #[test]
    fn residuals_follow_the_rules_of_each_kind() {
        let (x, z) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let down = [0.0, 0.0, -1.0];
        let plane = |h: f64, normal: V3| Geometry::Plane {
            origin: [0.0, 0.0, h],
            normal,
        };
        // a mate with an offset of 2.5 mm: faces against each other, 2.5 apart along the first normal
        let mate = asks(Kind::Mate, 0x200, Some((Unit::Length, 0.25)));
        assert!(residual(&mate, &[plane(0.0, z), plane(2.5, down)])
            .unwrap()
            .holds());
        let apart = residual(&mate, &[plane(0.0, z), plane(4.0, down)]).unwrap();
        assert!((apart.length.unwrap() - 1.5).abs() < 1e-12 && !apart.holds());
        assert!(!residual(&mate, &[plane(0.0, z), plane(2.5, z)])
            .unwrap()
            .holds());
        let flush = asks(Kind::Flush, 0x200, None);
        assert!(residual(&flush, &[plane(1.0, z), plane(1.0, z)])
            .unwrap()
            .holds());
        assert!(residual(&flush, &[plane(1.0, z), Geometry::Point([0.0; 3])]).is_err());
        // lines: free in sense without the first turn bit, directed with it
        let line = |direction: V3| Geometry::Line {
            point: [0.0, 0.0, 3.0],
            direction,
        };
        assert!(
            residual(&asks(Kind::Mate, 0x200, None), &[line(z), line(down)])
                .unwrap()
                .holds()
        );
        assert!(!residual(
            &asks(Kind::Mate, 0x200 | TURNED[0], None),
            &[line(z), line(down)]
        )
        .unwrap()
        .holds());
        assert!(residual(
            &asks(Kind::Mate, 0x200 | TURNED[0] | TURNED[1], None),
            &[line(z), line(down)]
        )
        .unwrap()
        .holds());
        // an insert: the first circle is turned, the two then oppose, 2.5 along the turned normal
        let circle = |h: f64, normal: V3| Geometry::Circle {
            centre: [0.0, 0.0, h],
            normal,
            radius: 5.0,
        };
        let insert = asks(
            Kind::Insert,
            0x200 | TURNED[0] | OPPOSED,
            Some((Unit::Length, 0.25)),
        );
        assert!(residual(&insert, &[circle(0.0, down), circle(2.5, down)])
            .unwrap()
            .holds());
        let aligned = asks(Kind::Insert, 0x200 | TURNED[0], Some((Unit::Length, 0.25)));
        assert!(!residual(&aligned, &[circle(0.0, down), circle(2.5, down)])
            .unwrap()
            .holds());
        assert!(residual(&aligned, &[circle(0.0, down), circle(2.5, z)])
            .unwrap()
            .holds());
        // angles
        let third = std::f64::consts::FRAC_PI_6;
        let turned = Geometry::Direction([third.cos(), third.sin(), 0.0]);
        let undirected = asks(Kind::Angle, 0x200 | OPPOSED, Some((Unit::Angle, third)));
        assert!(
            residual(&undirected, &[Geometry::Direction(x), turned.clone()])
                .unwrap()
                .angle
                .unwrap()
                < 1e-12
        );
        let explicit = asks(Kind::Angle, 0x200 | EXPLICIT, Some((Unit::Angle, third)));
        assert!(
            residual(
                &explicit,
                &[
                    Geometry::Direction(x),
                    turned.clone(),
                    Geometry::Direction(z)
                ]
            )
            .unwrap()
            .angle
            .unwrap()
                < 1e-12
        );
        let against = residual(
            &explicit,
            &[Geometry::Direction(x), turned, Geometry::Direction(down)],
        )
        .unwrap();
        assert!((against.angle.unwrap() - 2.0 * third).abs() < 1e-12);
        // a tangent: the axis lies a radius from the plane, on the normal's side with the bit
        let cylinder = Geometry::Cylinder {
            point: [0.0, 0.0, 5.0],
            axis: x,
            radius: 5.0,
        };
        assert!(residual(
            &asks(Kind::Tangent, 0x200 | TURNED[0], None),
            &[plane(0.0, z), cylinder.clone()]
        )
        .unwrap()
        .holds());
        let inside = residual(
            &asks(Kind::Tangent, 0x200, None),
            &[plane(0.0, z), cylinder],
        )
        .unwrap();
        assert!((inside.length.unwrap() - 10.0).abs() < 1e-12);
        assert!(residual(
            &asks(Kind::Symmetry, 0x200, None),
            &[plane(0.0, z), plane(1.0, z)]
        )
        .is_err());
    }

    #[test]
    fn a_placement_moves_points_and_turns_directions() {
        let p = Placement {
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [10.0, 0.0, 0.0],
        };
        let placed = Geometry::Circle {
            centre: [1.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
            radius: 2.0,
        }
        .placed(&p);
        assert!(same(
            &placed,
            &Geometry::Circle {
                centre: [10.0, 1.0, 0.0],
                normal: [0.0, 1.0, 0.0],
                radius: 2.0
            }
        ));
        assert_eq!(Kind::of(16).text(), "joint rigid");
        assert_eq!(Kind::of(13), Kind::Unknown(13));
    }

    /// A square face 20 × 20 around the origin with a hole of radius 4 on it, and a corner
    /// rounded by an arc: the plane's origin lies in the hole, so the point is found beside an
    /// edge, inside the material and off the arc's circle.
    #[test]
    fn a_point_inside_a_planar_face_is_off_its_holes_and_edges() {
        let line = |a: V3, b: V3| NamedEdge {
            curve: Some(Curve::Line {
                origin: a,
                direction: unit(sub(b, a)).unwrap(),
            }),
            ends: Some((a, b)),
        };
        let z = [0.0, 0.0, 1.0];
        let edges = HashMap::from([
            (1, line([-10.0, -10.0, 0.0], [10.0, -10.0, 0.0])),
            (2, line([10.0, -10.0, 0.0], [10.0, 5.0, 0.0])),
            (
                3,
                NamedEdge {
                    curve: Some(Curve::Ellipse {
                        centre: [5.0, 5.0, 0.0],
                        normal: z,
                        major: [1.0, 0.0, 0.0],
                        radius: 5.0,
                        ratio: 1.0,
                    }),
                    ends: Some(([10.0, 5.0, 0.0], [5.0, 10.0, 0.0])),
                },
            ),
            (4, line([5.0, 10.0, 0.0], [-10.0, 10.0, 0.0])),
            (5, line([-10.0, 10.0, 0.0], [-10.0, -10.0, 0.0])),
            (
                6,
                NamedEdge {
                    curve: Some(Curve::Ellipse {
                        centre: [0.0; 3],
                        normal: z,
                        major: [1.0, 0.0, 0.0],
                        radius: 4.0,
                        ratio: 1.0,
                    }),
                    ends: Some(([4.0, 0.0, 0.0], [4.0, 0.0, 0.0])),
                },
            ),
        ]);
        let named = Named {
            faces: vec![NamedFace {
                names: vec![],
                surface: Some(Surface::Plane {
                    origin: [0.0; 3],
                    normal: z,
                    u: [1.0, 0.0, 0.0],
                }),
                forward: true,
                edges: vec![1, 2, 3, 4, 5, 6],
            }],
            edges,
        };
        let p = inside_plane_face(&named, 0, [0.0; 3], z).unwrap();
        assert!(
            p[2].abs() < 1e-12 && p[0].abs() < 10.0 && p[1].abs() < 10.0,
            "{p:?}"
        );
        assert!(length(p) > 4.0, "not in the hole: {p:?}");
        assert!(
            length(sub(p, [5.0, 5.0, 0.0])) > 5.0,
            "off the arc's circle: {p:?}"
        );
        // without the hole the origin itself is inside
        let mut solid = named.clone();
        solid.faces[0].edges.pop();
        assert_eq!(inside_plane_face(&solid, 0, [0.0; 3], z).unwrap(), [0.0; 3]);
    }
}
