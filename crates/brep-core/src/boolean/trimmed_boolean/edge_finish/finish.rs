//! What replaces an edge.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finish {
    Round {
        radius_mm: f64,
    },
    Bevel {
        distance_mm: f64,
    },
    /// A round of one edge whose radius changes from its first vertex to its second. Its
    /// sections across the edge are circles. Edges that go on smoothly keep the radius of
    /// the joint.
    Taper {
        from_mm: f64,
        to_mm: f64,
    },
    /// A face that comes to both neighbours with their own curvature. It touches them where
    /// a round of this radius would. The radius may change along one edge like that of a
    /// [`Finish::Taper`].
    Smooth {
        from_mm: f64,
        to_mm: f64,
    },
}

impl Finish {
    /// The smallest and the largest size.
    pub(super) fn sizes(self) -> [f64; 2] {
        match self {
            Self::Round { radius_mm: size } | Self::Bevel { distance_mm: size } => [size; 2],
            Self::Taper { from_mm, to_mm } | Self::Smooth { from_mm, to_mm } => {
                if from_mm.is_nan() || to_mm.is_nan() {
                    return [f64::NAN; 2];
                }
                [from_mm.min(to_mm), from_mm.max(to_mm)]
            }
        }
    }
}
