//! Joint cell decomposition of two contours sharing certified crossing vertices.
//!
//! Splitting both contours at their crossings turns them into one planar graph whose
//! vertices are either a certified crossing or an ordinary contour corner, and whose
//! edges are the split arc fragments. Walking that graph with the crossing rotation
//! system yields every region of the carrier chart cut by both contours. Each region
//! then receives the same pair of inside/outside bits the rest of the pipeline already
//! uses for nested contours, because two independent exact facts determine it: an arc
//! keeps its own contour's interior on one side according to that contour's certified
//! winding orientation, and an arc lies wholly inside or outside the other contour as
//! the winding witness proves. Both derivations are applied to every arc of a region and
//! must agree, so a mis-walk, a missed crossing or a stale witness cannot survive.
use super::*;
use sectors::piece_side;

/// One directed arc fragment of the arrangement graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrangementArc {
    contour: usize,
    group: usize,
    piece: usize,
    reversed: bool,
    from: usize,
    to: usize,
}

impl ArrangementArc {
    /// Contour this arc belongs to.
    pub fn contour(&self) -> usize {
        self.contour
    }
    /// Source edge group inside `CrossedWireOverlay::contour`.
    pub fn group(&self) -> usize {
        self.group
    }
    /// Fragment index inside that group.
    pub fn piece(&self) -> usize {
        self.piece
    }
    /// True when the cell walks this fragment against its own traversal.
    pub fn reversed(&self) -> bool {
        self.reversed
    }
    /// Arrangement node the arc leaves.
    pub fn from(&self) -> usize {
        self.from
    }
    /// Arrangement node the arc enters.
    pub fn to(&self) -> usize {
        self.to
    }
    /// The reverse walk of the same fragment, which bounds the other side.
    fn mirror(&self) -> Self {
        Self {
            reversed: !self.reversed,
            from: self.to,
            to: self.from,
            ..*self
        }
    }
}

/// One connected region of the carrier chart cut by both contours.
#[derive(Clone, Debug)]
pub struct ArrangementCell {
    arcs: Vec<ArrangementArc>,
    signature: [bool; 2],
}

impl ArrangementCell {
    /// Boundary arcs in counterclockwise order, so the region keeps its interior left.
    pub fn arcs(&self) -> &[ArrangementArc] {
        &self.arcs
    }
    /// For every contour, whether this region lies inside it.
    pub fn signature(&self) -> &[bool; 2] {
        &self.signature
    }
}

/// Arrangement vertex: a certified crossing or an ordinary contour corner.
#[derive(Clone, Debug)]
pub struct ArrangementNode {
    point: Arc<OriginalSsRootPoint>,
    crossing: Option<usize>,
}

impl ArrangementNode {
    /// Exact shared point of this node.
    pub fn point(&self) -> &Arc<OriginalSsRootPoint> {
        &self.point
    }
    /// Census slot of the crossing, or none for an ordinary contour corner.
    pub fn crossing(&self) -> Option<usize> {
        self.crossing
    }
}

/// Cells, arcs and shared vertices of one crossed contour pair.
#[derive(Clone, Debug)]
pub struct CrossedFaceArrangement {
    atlas: CrossedSectorAtlas,
    limits: SsCrossingSectorLimits,
    nodes: Vec<ArrangementNode>,
    arcs: Vec<ArrangementArc>,
    cells: Vec<ArrangementCell>,
    orientation: [i32; 2],
}

impl CrossedFaceArrangement {
    /// Walk the joint cells of one crossed overlay.
    pub fn certify(
        overlay: &CrossedWireOverlay,
        limits: SsCrossingSectorLimits,
    ) -> Result<Self> {
        let atlas = CrossedSectorAtlas::certify(overlay, limits)?;
        let walked = walk(overlay, &atlas, limits)?;
        Ok(Self {
            atlas,
            limits,
            nodes: walked.nodes,
            arcs: walked.arcs,
            cells: walked.cells,
            orientation: walked.orientation,
        })
    }
    /// Rotation system this arrangement walked with.
    pub fn atlas(&self) -> &CrossedSectorAtlas {
        &self.atlas
    }
    pub fn overlay(&self) -> &CrossedWireOverlay {
        self.atlas.overlay()
    }
    /// Region count is fixed by the crossing census, so a lost cell is visible.
    pub fn cells(&self) -> &[ArrangementCell] {
        &self.cells
    }
    /// Arrangement vertices, each shared by every arc that meets there.
    pub fn nodes(&self) -> &[ArrangementNode] {
        &self.nodes
    }
    pub fn node(&self, id: usize) -> Option<&ArrangementNode> {
        self.nodes.get(id)
    }
    /// Number of arrangement vertices, which bounds every arc endpoint index.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    /// Every directed arc fragment of the arrangement graph.
    pub fn arcs(&self) -> &[ArrangementArc] {
        &self.arcs
    }
    /// Certified winding orientation of one contour: positive keeps its interior left.
    pub fn orientation(&self, contour: usize) -> i32 {
        self.orientation[contour]
    }
    /// Region of one exhaustive inside/outside pair, which is how material is placed.
    pub fn cell_for_signature(&self, signature: &[bool]) -> Option<usize> {
        self.cells
            .iter()
            .position(|cell| cell.signature.as_slice() == signature)
    }
    /// The exact fragment behind one arrangement arc.
    pub fn edge(&self, arc: &ArrangementArc) -> &OriginalSsRootEdge {
        &self.overlay().contour(arc.contour)[arc.group].pieces[arc.piece]
    }
    /// Re-run the whole walk and demand the identical cell decomposition.
    pub fn reverify(&self) -> Result<()> {
        self.atlas.reverify()?;
        let fresh = Self::certify(self.overlay(), self.limits)?;
        let key = |cell: &ArrangementCell| {
            (
                cell.signature,
                cell.arcs
                    .iter()
                    .map(|arc| {
                        (
                            arc.contour,
                            arc.group,
                            arc.piece,
                            arc.reversed,
                            arc.from,
                            arc.to,
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let before: Vec<_> = self.cells.iter().map(key).collect();
        let after: Vec<_> = fresh.cells.iter().map(key).collect();
        check(
            before == after
                && self.nodes.len() == fresh.nodes.len()
                && self.orientation == fresh.orientation,
            "Crossed face arrangement changed",
        )
    }
}

/// Every arc of both contours, grouped by the node it leaves.
struct Graph<'a> {
    overlay: &'a CrossedWireOverlay,
    atlas: &'a CrossedSectorAtlas,
    limits: SsCrossingSectorLimits,
    nodes: Vec<ArrangementNode>,
    arcs: Vec<ArrangementArc>,
    outward: Vec<Vec<usize>>,
}

impl<'a> Graph<'a> {
    fn new(
        overlay: &'a CrossedWireOverlay,
        atlas: &'a CrossedSectorAtlas,
        limits: SsCrossingSectorLimits,
    ) -> Result<Self> {
        let mut graph = Self {
            overlay,
            atlas,
            limits,
            nodes: Vec::new(),
            arcs: Vec::new(),
            outward: Vec::new(),
        };
        for (crossing, record) in overlay.crossings().iter().enumerate() {
            let at = graph.node(record.vertex(), Some(crossing));
            check(
                graph.nodes[at].crossing == Some(crossing),
                "Crossing shares its point with a contour corner",
            )?;
        }
        for contour in 0..2 {
            for (group, pieces) in overlay.contour(contour).iter().enumerate() {
                for (piece, edge) in pieces.pieces.iter().enumerate() {
                    let start = edge.start().point();
                    let end = edge.end().point();
                    check(
                        !start.same_selector(end),
                        "Crossed contour fragment collapsed to one point",
                    )?;
                    let from = graph.node(start, None);
                    let to = graph.node(end, None);
                    let forward = ArrangementArc {
                        contour,
                        group,
                        piece,
                        reversed: false,
                        from,
                        to,
                    };
                    let backward = forward.mirror();
                    graph.push(forward);
                    graph.push(backward);
                }
            }
        }
        Ok(graph)
    }

    fn push(&mut self, arc: ArrangementArc) -> usize {
        let at = self.arcs.len();
        self.arcs.push(arc);
        if self.outward.len() <= arc.from {
            self.outward.resize(arc.from + 1, Vec::new());
        }
        self.outward[arc.from].push(at);
        at
    }

    /// Canonical node of one exact point, so both contours meet at shared vertices.
    fn node(&mut self, point: &Arc<OriginalSsRootPoint>, crossing: Option<usize>) -> usize {
        if let Some(at) = self
            .nodes
            .iter()
            .position(|node| node.point.same_selector(point))
        {
            return at;
        }
        self.nodes.push(ArrangementNode {
            point: point.clone(),
            crossing,
        });
        self.nodes.len() - 1
    }

    /// Continue a left-hand walk through a node, turning by the certified rotation.
    fn next(&self, at: usize, arrived: &ArrangementArc) -> Result<usize> {
        let leaving = self.outward.get(at).ok_or_else(|| {
            crate::input("Arrangement node owns no arc to leave through")
        })?;
        let back = leaving
            .iter()
            .copied()
            .find(|&id| {
                let arc = &self.arcs[id];
                arc.contour == arrived.contour
                    && arc.group == arrived.group
                    && arc.piece == arrived.piece
            })
            .ok_or_else(|| crate::input("Arrangement node lost the arc it entered through"))?;
        let rest = leaving
            .iter()
            .copied()
            .filter(|&id| id != back)
            .collect::<Vec<_>>();
        let Some(crossing) = self.nodes[at].crossing else {
            check(
                rest.len() == 1,
                "Ordinary contour corner does not continue the arrangement walk",
            )?;
            return Ok(rest[0]);
        };
        check(
            leaving.len() == 4,
            "Arrangement crossing does not own exactly four arc ends",
        )?;
        let sectors = self
            .atlas
            .get(crossing)
            .ok_or_else(|| crate::input("Arrangement crossing lost its rotation system"))?;
        let at_order = sectors
            .position(arrived.contour, arrived.group, arrived.piece)
            .ok_or_else(|| crate::input("Arrangement arc is absent from its crossing order"))?;
        // Turning right off the branch we arrived on keeps the same region on the left.
        let want = &sectors.cyclic()[(at_order + 3) % 4];
        rest.into_iter()
            .find(|&id| {
                let arc = &self.arcs[id];
                arc.contour == want.contour()
                    && arc.group == want.group()
                    && arc.piece == want.piece()
            })
            .ok_or_else(|| crate::input("Arrangement crossing lost the arc its order names"))
    }
}

struct Walked {
    nodes: Vec<ArrangementNode>,
    arcs: Vec<ArrangementArc>,
    cells: Vec<ArrangementCell>,
    orientation: [i32; 2],
}

/// Orientation of each contour, read from the witness that classified the other one.
fn orientations(atlas: &CrossedSectorAtlas) -> Result<[i32; 2]> {
    let mut out = [0; 2];
    for sectors in atlas.sectors() {
        for contour in 0..2 {
            let inside = sectors
                .cyclic()
                .iter()
                .filter(|end| end.contour() != contour && end.inside_other())
                .collect::<Vec<_>>();
            check(
                inside.len() <= 1,
                "Crossing has more than one arc end inside its contour",
            )?;
            let Some(end) = inside.first() else {
                continue;
            };
            let sign = end.winding();
            check(
                sign != 0 && sign.abs() <= 1,
                "Crossing witness cannot orient its contour",
            )?;
            if out[contour] == 0 {
                out[contour] = sign;
            } else {
                check(
                    out[contour] == sign,
                    "Crossed contour orients differently at its crossings",
                )?;
            }
        }
    }
    check(
        out.iter().all(|sign| *sign != 0),
        "Crossed contours were never classified inside one another",
    )?;
    Ok(out)
}

/// Merge one derived bit into a region signature, refusing a contradiction.
fn merge(bits: &mut [Option<bool>; 2], contour: usize, value: bool, reason: &str) -> Result<()> {
    match bits[contour] {
        None => bits[contour] = Some(value),
        Some(held) if held == value => {}
        Some(_) => return Err(crate::input(reason)),
    }
    Ok(())
}

/// Region bits one arc proves: its own contour side follows from the certified winding
/// orientation of that contour, the other side is the winding witness of the whole
/// fragment. Indexed by contour, so both derivations meet in one signature.
fn sides(graph: &Graph, orientation: &[i32; 2], arc: &ArrangementArc) -> Result<[bool; 2]> {
    let own = if arc.reversed {
        orientation[arc.contour] < 0
    } else {
        orientation[arc.contour] > 0
    };
    let witness = piece_side(
        graph.overlay,
        arc.contour,
        arc.group,
        arc.piece,
        graph.limits,
    )?;
    let mut out = [false; 2];
    out[arc.contour] = own;
    out[1 - arc.contour] = witness;
    Ok(out)
}

/// Demand that an arc adjacent to a crossing agrees with its certified germ side.
fn agrees_with_germ(graph: &Graph, arc: &ArrangementArc, witness: bool) -> Result<()> {
    for at in [arc.from, arc.to] {
        let Some(crossing) = graph.nodes[at].crossing else {
            continue;
        };
        let Some(sectors) = graph.atlas.get(crossing) else {
            return Err(crate::input("Arrangement crossing lost its rotation system"));
        };
        let Some(end) = sectors
            .cyclic()
            .iter()
            .find(|end| {
                end.contour() == arc.contour && end.group() == arc.group && end.piece() == arc.piece
            })
        else {
            continue;
        };
        check(
            end.inside_other() == witness,
            "Arc fragment side disagrees with its crossing germ",
        )?;
    }
    Ok(())
}

/// Walk every left-hand cycle of the arrangement graph and certify its region bits.
fn walk(
    overlay: &CrossedWireOverlay,
    atlas: &CrossedSectorAtlas,
    limits: SsCrossingSectorLimits,
) -> Result<Walked> {
    let graph = Graph::new(overlay, atlas, limits)?;
    let orientation = orientations(atlas)?;
    let mut seen = vec![false; graph.arcs.len()];
    let mut cells = Vec::new();
    for start in 0..graph.arcs.len() {
        if seen[start] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut at = start;
        for _ in 0..=graph.arcs.len() {
            check(!seen[at], "Arrangement arc closes two region walks")?;
            seen[at] = true;
            cycle.push(at);
            let next = graph.next(graph.arcs[at].to, &graph.arcs[at])?;
            at = next;
            if at == start {
                break;
            }
        }
        check(
            at == start && cycle.len() >= 2,
            "Arrangement region walk never closes",
        )?;
        let mut bits = [None; 2];
        for &id in &cycle {
            let arc = graph.arcs[id];
            let derived = sides(&graph, &orientation, &arc)?;
            agrees_with_germ(&graph, &arc, derived[1 - arc.contour])?;
            for (contour, value) in derived.into_iter().enumerate() {
                merge(
                    &mut bits,
                    contour,
                    value,
                    if contour == arc.contour {
                        "Region crosses its own contour"
                    } else {
                        "Region lies on both sides of one contour"
                    },
                )?;
            }
        }
        let signature = match (bits[0], bits[1]) {
            (Some(first), Some(second)) => [first, second],
            _ => return Err(crate::input("Arrangement region lost a contour side")),
        };
        cells.push(ArrangementCell {
            arcs: cycle.iter().map(|&id| graph.arcs[id]).collect(),
            signature,
        });
    }
    check(
        seen.iter().all(|&at| at),
        "Arrangement left an arc outside every region",
    )?;
    check(
        overlay.crossings().len() >= 2 && overlay.crossings().len() % 2 == 0,
        "Crossed contours need an even crossing census",
    )?;
    check(
        cells.len() == overlay.crossings().len() + 2,
        "Arrangement region count disagrees with the crossing census",
    )?;
    let mut signatures: Vec<_> = cells.iter().map(|cell| cell.signature).collect();
    signatures.sort();
    check(
        signatures.windows(2).all(|pair| pair[0] != pair[1]),
        "Two arrangement regions share one signature",
    )?;
    Ok(Walked {
        nodes: graph.nodes,
        arcs: graph.arcs,
        cells,
        orientation,
    })
}
