//! Wire representation of the analytic chart, including endpoint ownership.
use super::*;
use value_codec::{Serialize, Value, json};

impl Serialize for AnalyticSsComponent {
    fn to_value(&self) -> Value {
        match self {
            Self::InfiniteLine { origin, direction } => {
                json!({"kind":"infiniteLine","origin":origin,"direction":direction,"multiplicity":1})
            }
            Self::CoincidentPlane { origin, normal } => {
                json!({"kind":"coincidentPlane","origin":origin,"normal":normal})
            }
            Self::CoincidentSphere { center, radius } => {
                json!({"kind":"coincidentSphere","center":center,"radius":radius})
            }
            Self::Empty => json!({"kind":"empty"}),
            Self::Point { point, contact } => {
                let class = match contact {
                    Contact::Boundary => "boundary",
                    Contact::Tangent { .. } => "tangent",
                    Contact::Transverse => "transverse",
                };
                json!({"kind":"point","point":point,"contact":class,"multiplicity":contact.multiplicity()})
            }
            Self::Line { start, end } => {
                json!({"kind":"line","start":start,"end":end,"multiplicity":1})
            }
            Self::TangentLine {
                start,
                end,
                multiplicity,
            } => json!({"kind":"line","start":start,"end":end,"multiplicity":multiplicity}),
            Self::Circle {
                center,
                normal,
                radius,
            } => {
                json!({"kind":"circle","center":center,"normal":normal,"radius":radius,"multiplicity":1})
            }
            Self::TangentCircle {
                center,
                normal,
                radius,
                multiplicity,
            } => {
                json!({"kind":"circle","center":center,"normal":normal,"radius":radius,"multiplicity":multiplicity})
            }
            Self::Ellipse {
                center,
                major,
                minor,
            } => {
                json!({"kind":"ellipse","center":center,"major":major,"minor":minor,"multiplicity":1})
            }
            Self::CoincidentBand {
                origin,
                axis,
                heights,
                radii,
            } => {
                json!({"kind":"coincidentBand","origin":origin,"axis":axis,"heights":heights,"radii":radii})
            }
            Self::AxialArc(a) => {
                json!({"kind":"axialArc","origin":a.origin,"axis":a.axis,"radial":a.radial,
                "radius":a.radius,"x":a.x,"side":a.side,"heights":a.heights,"generators":a.generators,"multiplicity":1})
            }
            Self::CoincidentTorus(r) => {
                json!({"kind":"coincidentTorus","center":r.center,"axis":r.axis,"major":r.major,"minor":r.minor})
            }
            Self::GeneratorArc(a) => {
                json!({"kind":"generatorArc","apex":a.apex,"axis":a.axis,"radial":a.radial,"slope":a.slope,"interval":a.interval,"hemisphere":a.hemisphere,"branch":a.branch,
            "a":a.a,"b":a.b,"c":a.c,"endpoints":a.endpoints,"multiplicity":a.multiplicity})
            }
            Self::RevolutionArc(a) => {
                json!({"kind":"revolutionArc","origin":a.origin,"axis":a.axis,"radial":a.radial,
            "separation":a.separation,"profiles":a.profiles,"heights":a.heights,"generators":a.generators,"zeroMasks":a.zero_masks,"side":a.side,"multiplicity":a.multiplicity})
            }
            Self::TorusArc(a) => {
                json!({"kind":"torusArc","center":a.center,"axis":a.axis,"radial":a.radial,
                "major":a.major,"minor":a.minor,"x":a.x,"side":a.side,"angles":a.angles,"generators":a.generators,"multiplicity":1})
            }
            Self::CrossedCylinderArc(a) => {
                json!({"kind":"crossedCylinderArc","origin":a.origin,"axis":a.axis,"normal":a.normal,
                "direction":a.direction,"sine":a.sine,"cosine":a.cosine,"separation":a.separation,"radii":a.radii,
                "sides":a.sides,"interval":a.interval,"zeroMasks":a.zero_masks,"multiplicity":1})
            }
        }
    }
}
