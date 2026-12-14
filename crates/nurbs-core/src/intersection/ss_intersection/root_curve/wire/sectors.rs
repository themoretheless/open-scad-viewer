//! Exact rotation system around certified contour crossings.
//!
//! A crossing is usable as a shared vertex of a joint arrangement only when the
//! four incident arc ends leave it in a provable cyclic order. Two contours that
//! cross alternate, and which end of one contour lies inside the other is
//! exactly what the original-UV winding witness can certify without any tangent.
//! Each end therefore gets a certified carrier-UV enclosure of an arc region
//! strictly away from the crossing, and the other contour's uncut wire must
//! classify that whole enclosure as inside or outside. Because the crossing
//! census is exhaustive and a partition piece holds no other crossing, the arc
//! from the crossing to its enclosure cannot have met the other contour in
//! between, so the enclosure's side is the side of the arc germ. Both contours
//! are queried, and the two derived cycles must agree. No tangent, derivative,
//! sampled midpoint or angle threshold enters the order, and a contact whose ends
//! share one side stays an explicit refusal.
use super::*;

/// Bounded work policy for one crossing rotation atlas.
#[derive(Clone, Copy, Debug)]
pub struct SsCrossingSectorLimits {
    /// Halvings of each arc region toward the crossing before the order is refused.
    pub max_refinements: usize,
    pub geometry: OriginalSsCurveLimits,
    pub winding: OriginalSsWindingLimits,
}

impl Default for SsCrossingSectorLimits {
    fn default() -> Self {
        Self {
            max_refinements: 12,
            geometry: Default::default(),
            winding: Default::default(),
        }
    }
}

/// One arc end leaving a crossing with the side it provably occupies.
#[derive(Clone, Debug)]
pub struct SectorEnd {
    contour: usize,
    group: usize,
    piece: usize,
    crossing_at_start: bool,
    inside_other: bool,
    winding: i32,
    carrier_uv: [[Q; 2]; 2],
}

impl SectorEnd {
    /// Contour of the overlay this end belongs to.
    pub fn contour(&self) -> usize {
        self.contour
    }
    /// Source edge group inside `CrossedWireOverlay::contour` that owns this end.
    pub fn group(&self) -> usize {
        self.group
    }
    /// Index inside `WirePieces::pieces` of the crossed source edge.
    pub fn piece(&self) -> usize {
        self.piece
    }
    /// True when the shared vertex is this piece's start selector, so the contour
    /// traversal leaves the crossing through this end.
    pub fn departing(&self) -> bool {
        self.crossing_at_start
    }
    /// True when the certified enclosure lies inside the other contour.
    pub fn inside_other(&self) -> bool {
        self.inside_other
    }
    /// Winding witness of the other contour over the whole enclosure.
    pub fn winding(&self) -> i32 {
        self.winding
    }
    /// Carrier-UV enclosure that carries the witness.
    pub fn carrier_uv(&self) -> &[[Q; 2]; 2] {
        &self.carrier_uv
    }
}

/// Certified counterclockwise order of the four arc ends of one crossing.
#[derive(Clone, Debug)]
pub struct CrossingSectors {
    crossing: usize,
    ends: [SectorEnd; 4],
    region: usize,
}

impl CrossingSectors {
    pub fn crossing(&self) -> usize {
        self.crossing
    }
    /// The four ends in counterclockwise order. Neighbours always alternate
    /// between the contours, which is what makes the vertex a crossing.
    pub fn cyclic(&self) -> &[SectorEnd; 4] {
        &self.ends
    }
    /// One over the largest arc-region fraction the certification needed.
    pub fn region(&self) -> usize {
        self.region
    }
    /// Position of one arc end inside the cyclic order. The pair of source group and
    /// fragment index names the end, because two groups can share a fragment index.
    pub fn position(&self, contour: usize, group: usize, piece: usize) -> Option<usize> {
        self.ends
            .iter()
            .position(|end| end.contour == contour && end.group == group && end.piece == piece)
    }
    /// The arc end a contour leaves the crossing through.
    pub fn departing(&self, contour: usize) -> Option<&SectorEnd> {
        self.ends
            .iter()
            .find(|end| end.contour == contour && end.crossing_at_start)
    }
    /// The next arc end counterclockwise, which is how a face walk turns left.
    pub fn next_ccw(&self, contour: usize, group: usize, piece: usize) -> Option<&SectorEnd> {
        let at = self.position(contour, group, piece)?;
        Some(&self.ends[(at + 1) % 4])
    }
    /// The previous arc end counterclockwise, which is how a face walk turns right.
    pub fn next_cw(&self, contour: usize, group: usize, piece: usize) -> Option<&SectorEnd> {
        let at = self.position(contour, group, piece)?;
        Some(&self.ends[(at + 3) % 4])
    }
}

/// Rotation system of every crossing of one split overlay.
#[derive(Clone, Debug)]
pub struct CrossedSectorAtlas {
    overlay: CrossedWireOverlay,
    sectors: Vec<CrossingSectors>,
    limits: SsCrossingSectorLimits,
}

impl CrossedSectorAtlas {
    /// Certify the rotation system of every crossing of one overlay.
    pub fn certify(overlay: &CrossedWireOverlay, limits: SsCrossingSectorLimits) -> Result<Self> {
        check(
            (1..=64).contains(&limits.max_refinements),
            "Invalid crossing sector refinement budget",
        )?;
        let sectors = overlay
            .crossings()
            .iter()
            .enumerate()
            .map(|(crossing, record)| atlas_of(overlay, crossing, record, limits))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            overlay: overlay.clone(),
            sectors,
            limits,
        })
    }
    pub fn overlay(&self) -> &CrossedWireOverlay {
        &self.overlay
    }
    pub fn sectors(&self) -> &[CrossingSectors] {
        &self.sectors
    }
    /// One crossing owns exactly one rotation system, indexed by census slot.
    pub fn get(&self, crossing: usize) -> Option<&CrossingSectors> {
        self.sectors.get(crossing)
    }
    /// Re-run the whole certification and demand the identical rotation system.
    pub fn reverify(&self) -> Result<()> {
        self.overlay.reverify()?;
        let fresh = Self::certify(&self.overlay, self.limits)?;
        check(
            fresh.sectors.len() == self.sectors.len()
                && self.sectors.iter().zip(&fresh.sectors).all(|(a, b)| {
                    a.crossing == b.crossing
                        && a.region == b.region
                        && a.ends.iter().zip(&b.ends).all(|(x, y)| {
                            x.contour == y.contour
                                && x.group == y.group
                                && x.piece == y.piece
                                && x.crossing_at_start == y.crossing_at_start
                                && x.inside_other == y.inside_other
                                && x.winding == y.winding
                        })
                }),
            "Crossing rotation system changed",
        )
    }
}

fn rational(value: f64) -> Result<Q> {
    Q::from_float(value).ok_or_else(|| crate::input("Nonfinite arc enclosure bound"))
}

/// Outward-rounded float of one exact bound, never inward.
fn float(value: &Q, lower: bool) -> Result<f64> {
    let x = value
        .to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| crate::input("Crossing arc enclosure overflow"))?;
    let exact = rational(x)?;
    Ok(if lower && exact > *value {
        x.next_down()
    } else if !lower && exact < *value {
        x.next_up()
    } else {
        x
    })
}

/// Carrier-UV enclosure of the arc region of `piece` between two clock fractions
/// measured from the crossing side.
fn region_uv(
    piece: &OriginalSsRootEdge,
    crossing_at_start: bool,
    from: (i64, i64),
    to: (i64, i64),
    carrier: usize,
    limits: OriginalSsCurveLimits,
) -> Result<[[Q; 2]; 2]> {
    let hull = piece.parameter_bounds();
    // A reversed edge is traversed from the high clock toward the low one, so
    // the crossing side of the hull follows the edge direction, not its index.
    let (near, far) = if crossing_at_start == piece.forward() {
        (hull[0].clone(), hull[1].clone())
    } else {
        (hull[1].clone(), hull[0].clone())
    };
    let fraction = |part: (i64, i64)| Q::from_integer(part.0.into()) / Q::from_integer(part.1.into());
    let span = &far - &near;
    let mut window = [&near + &span * fraction(from), &near + &span * fraction(to)];
    window.sort();
    let enclosed = piece.enclose_clock(window, limits)?;
    let mut out = [[Q::zero(), Q::zero()], [Q::zero(), Q::zero()]];
    for axis in 0..2 {
        for (slot, value) in enclosed.uv[2 * carrier + axis].into_iter().enumerate() {
            out[axis][slot] = rational(value)?;
        }
    }
    Ok(out)
}

/// Witness of the whole enclosure against one uncut contour.
fn witness(
    wire: &OriginalSsRootWire,
    support: usize,
    box_: &[[Q; 2]; 2],
    limits: SsCrossingSectorLimits,
) -> Result<i32> {
    let query = box_.each_ref().map(|axis| {
        let (lo, hi) = if axis[0] <= axis[1] {
            (&axis[0], &axis[1])
        } else {
            (&axis[1], &axis[0])
        };
        [lo, hi]
    });
    let query = [
        [float(query[0][0], true)?, float(query[0][1], false)?],
        [float(query[1][0], true)?, float(query[1][1], false)?],
    ];
    Ok(wire.winding_box(support, query, limits.winding)?.winding())
}

/// Certified side of one whole arc fragment against the other contour, taken from a
/// window strictly inside the fragment so neither endpoint is involved. A fragment
/// holds no crossing in its interior, so this side holds for the whole fragment.
pub(super) fn piece_side(
    overlay: &CrossedWireOverlay,
    contour: usize,
    group: usize,
    piece: usize,
    limits: SsCrossingSectorLimits,
) -> Result<bool> {
    let other = 1 - contour;
    let edge = &overlay.contour(contour)[group].pieces[piece];
    let box_ = region_uv(
        edge,
        true,
        (1, 3),
        (2, 3),
        overlay.report().carrier(contour),
        limits.geometry,
    )?;
    let winding = witness(
        overlay.report().contour(other),
        overlay.report().carrier(other),
        &box_,
        limits,
    )?;
    check(
        winding.abs() <= 1,
        "Arrangement arc needs a simple winding witness",
    )?;
    Ok(winding != 0)
}

/// The two arc ends of one contour at one crossing, classified against the other.
fn contour_ends(
    overlay: &CrossedWireOverlay,
    crossing: usize,
    record: &CertifiedWireCrossing,
    region: usize,
    limits: SsCrossingSectorLimits,
    contour: usize,
) -> Result<Vec<SectorEnd>> {
    let carrier = overlay.report().carrier(contour);
    let other = 1 - contour;
    let (group_index, group) = overlay
        .contour(contour)
        .iter()
        .enumerate()
        .find(|(_, pieces)| pieces.source == record.edge(contour))
        .ok_or_else(|| crate::input("Crossing lost its split source edge"))?;
    let slot = group
        .vertices
        .iter()
        .position(|owner| *owner == Some(crossing))
        .ok_or_else(|| crate::input("Crossing lost its partition vertex slot"))?;
    check(
        slot > 0 && slot < group.vertices.len() - 1,
        "Wire crossing does not own an interior vertex slot",
    )?;
    let inner = (1, region as i64 * 2);
    let outer = (1, region as i64);
    let mut found = Vec::with_capacity(2);
    for index in [slot - 1, slot] {
        let crossing_at_start = index == slot;
        let box_ = region_uv(
            &group.pieces[index],
            crossing_at_start,
            inner,
            outer,
            carrier,
            limits.geometry,
        )?;
        let value = witness(
            overlay.report().contour(other),
            overlay.report().carrier(other),
            &box_,
            limits,
        )?;
        check(
            value.abs() <= 1,
            "Crossing contours need a simple winding witness",
        )?;
        found.push(SectorEnd {
            contour,
            group: group_index,
            piece: index,
            crossing_at_start,
            inside_other: value != 0,
            winding: value,
            carrier_uv: box_,
        });
    }
    Ok(found)
}

/// Cyclic order implied by treating one contour as the reference side. A positive
/// witness means the reference contour keeps its interior to the left of its own
/// traversal, so the inside neighbour follows the departing end counterclockwise.
fn cycle(base: &[SectorEnd; 2], other: &[SectorEnd; 2]) -> Result<[SectorEnd; 4]> {
    let depart = base
        .iter()
        .find(|end| end.crossing_at_start)
        .ok_or_else(|| crate::input("Crossing contour lost its departing arc end"))?;
    let arrive = base
        .iter()
        .find(|end| !end.crossing_at_start)
        .ok_or_else(|| crate::input("Crossing contour lost its arriving arc end"))?;
    let inside = other
        .iter()
        .find(|end| end.inside_other)
        .ok_or_else(|| crate::input("Crossing contours touch without separating"))?;
    let outside = other
        .iter()
        .find(|end| !end.inside_other)
        .ok_or_else(|| crate::input("Crossing contours touch without separating"))?;
    check(
        inside.contour == outside.contour && inside.piece != outside.piece,
        "Crossing arc ends are not a contour pair",
    )?;
    check(
        inside.winding != 0 && outside.winding == 0,
        "Crossing arc ends share the same side of their contour",
    )?;
    Ok(if inside.winding > 0 {
        [
            depart.clone(),
            inside.clone(),
            arrive.clone(),
            outside.clone(),
        ]
    } else {
        [
            depart.clone(),
            outside.clone(),
            arrive.clone(),
            inside.clone(),
        ]
    })
}

/// True when two cycles name the same counterclockwise order.
fn same_cycle(first: &[SectorEnd; 4], second: &[SectorEnd; 4]) -> bool {
    let key = |end: &SectorEnd| {
        (
            end.contour,
            end.group,
            end.piece,
            end.crossing_at_start,
        )
    };
    (0..4).any(|shift| {
        (0..4).all(|index| {
            key(&first[index]) == key(&second[(index + shift) % 4])
        })
    })
}

/// One contour owns exactly the two arc ends a crossing separates.
fn two_ends(ends: &[SectorEnd]) -> Result<[SectorEnd; 2]> {
    check(
        ends.len() == 2,
        "Crossing contour lost one of its two arc ends",
    )?;
    Ok([ends[0].clone(), ends[1].clone()])
}

/// Certify the rotation system of one crossing at the smallest region that works.
fn atlas_of(
    overlay: &CrossedWireOverlay,
    crossing: usize,
    record: &CertifiedWireCrossing,
    limits: SsCrossingSectorLimits,
) -> Result<CrossingSectors> {
    let mut reason = String::from("no arc region reached the separating witness");
    for region in 1..=limits.max_refinements {
        let pair = (0..2)
            .map(|contour| contour_ends(overlay, crossing, record, region, limits, contour))
            .collect::<Result<Vec<Vec<SectorEnd>>>>();
        let pair = match pair {
            Ok(pair) => pair,
            Err(error) => {
                reason = error.message;
                continue;
            }
        };
        let ends = match (two_ends(&pair[0]), two_ends(&pair[1])) {
            (Ok(first), Ok(second)) => [first, second],
            (Err(error), _) | (_, Err(error)) => {
                reason = error.message;
                continue;
            }
        };
        let cycles = [cycle(&ends[0], &ends[1]), cycle(&ends[1], &ends[0])];
        let (first, second) = match (cycles[0].clone(), cycles[1].clone()) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(error), _) | (_, Err(error)) => {
                reason = error.message;
                continue;
            }
        };
        if !same_cycle(&first, &second) {
            reason = String::from("the two contours disagree on the rotation of their vertex");
            continue;
        }
        return Ok(CrossingSectors {
            crossing,
            ends: first,
            region,
        });
    }
    Err(crate::input(format!(
        "Crossing arc ends leave no certified rotation system: {reason}"
    )))
}
