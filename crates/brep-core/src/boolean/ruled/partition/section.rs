//! One finite cutter, one arrangement. Build both material halves and both
//! clipped sheet regions from it, including the exact panel coincidences.
use super::*;
use nurbs_core::curve::Curve;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Interior,
    Boundary,
    Exterior,
}

impl Region {
    fn retained(self) -> bool {
        self != Self::Exterior
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interior => "interior",
            Self::Boundary => "boundary",
            Self::Exterior => "exterior",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Slice {
    /// Solid on the negative side of the cutter's native Su x Sv.
    pub below: Model,
    /// Solid on the positive side. Either half may be empty.
    pub above: Model,
    /// Open cutter panels in the closed solid, including coincident panels.
    pub inside: Model,
    /// Closure of the remaining sheet panels.
    pub outside: Model,
    /// Shared curves between the two sheet outputs, counted once.
    pub curves: Vec<Curve>,
    /// Location of the cutter on each open panel in partition order.
    pub regions: Vec<Region>,
    pub partition: RuledPartition,
}

fn open_sheet(
    sheets: &[&Surface],
    p: &RuledPartition,
    mut unused: Vec<bool>,
    sources: &[&Model],
    tol: f64,
) -> Result<Model> {
    let mut raw = None;
    while let Some(first) = unused.iter().position(|x| *x) {
        let mut piece = shell::Builder::new(tol)?;
        let mut todo = vec![first];
        unused[first] = false;
        while let Some(i) = todo.pop() {
            let last = sheets.len() - 1;
            piece.cap(i, last, sheets, p, p.maps[last].opposite_normals)?;
            for edge in p.rims(i) {
                if let Some(j) = edge.adjacent_panel
                    && unused[j]
                {
                    todo.push(j);
                    unused[j] = false;
                }
            }
        }
        stage(&mut raw, piece.model(false));
    }
    match raw {
        Some(m) => finish(m, sources),
        None => Model::empty(tol),
    }
}

/// Cut registered freeform layers by an entire NURBS chart over their common
/// footprint. No implicit extension outside the finite cutter is allowed.
/// A coincident panel belongs to the closed solid but has zero thickness
/// and never creates a second solid on the other side.
pub fn slice_solid(stock: &Model, cutter: &Surface, max_work: usize) -> Result<Slice> {
    slice_retained(stock, cutter, None, max_work)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    All,
    SheetOnly,
    SolidOnly,
}

pub(crate) fn slice_retained(
    stock: &Model,
    cutter: &Surface,
    window: Option<(&crate::same_surface_uv_boolean::UvRegion, bool)>,
    max_work: usize,
) -> Result<Slice> {
    check_tolerance(stock.tolerance_mm)?;
    if !counts(stock) || stock.bodies.len() > 7 {
        return Err(refuse("Expected 1..7 complete freeform cells"));
    }
    stock.validate()?;
    validate_operands(&[stock], stock.tolerance_mm)?;
    let sheets = stock
        .faces
        .chunks_exact(6)
        .flat_map(|f| [&f[0].surface, &f[1].surface])
        .collect::<Vec<_>>();
    let mut rules = vec![];
    for i in (0..sheets.len()).step_by(2) {
        rules.push(Rule::Between(i, i + 1, None));
        if rules.len() > 1 {
            rules.push(Rule::Union(rules.len() - 2, rules.len() - 1));
        }
    }
    let (mut masks, mut scope) = (vec![], Scope::All);
    if let Some((region, trim_solid)) = window {
        masks.push(
            RuledPolygon {
                surface: sheets.len(),
                outer: region.outer.clone(),
                holes: region.holes.clone(),
            }
            .into(),
        );
        scope = if trim_solid {
            Scope::SolidOnly
        } else {
            Scope::SheetOnly
        };
    }
    section(
        &sheets,
        &rules,
        &masks,
        cutter,
        stock.tolerance_mm,
        max_work,
        (Some(stock), scope),
    )
}

/// Evaluate a reusable region expression and cut it in the same arrangement.
/// The last input in the returned chart maps is always the cutter.
pub fn slice_regions(
    surfaces: &[&Surface],
    rules: &[Rule],
    cutter: &Surface,
    tolerance_mm: f64,
    max_work: usize,
) -> Result<Slice> {
    slice_trimmed_regions(surfaces, rules, &[], cutter, tolerance_mm, max_work)
}

/// Section a composite stock with through windows or partial-depth trims.
/// The cutter must cover the common chart. The footprints trim the stock.
pub fn slice_trimmed_regions(
    surfaces: &[&Surface],
    rules: &[Rule],
    footprints: &[RuledFootprint],
    cutter: &Surface,
    tolerance_mm: f64,
    max_work: usize,
) -> Result<Slice> {
    section(
        surfaces,
        rules,
        footprints,
        cutter,
        tolerance_mm,
        max_work,
        (None, Scope::All),
    )
}

fn section(
    surfaces: &[&Surface],
    rules: &[Rule],
    footprints: &[RuledFootprint],
    cutter: &Surface,
    tol: f64,
    max_work: usize,
    (source, scope): (Option<&Model>, Scope),
) -> Result<Slice> {
    let sources = source.as_slice();
    let id = surfaces.len();
    if !(2..=15).contains(&id) {
        return Err(refuse("Supply 2..15 surfaces and a cutter"));
    }
    regions::validate(id, rules, footprints.len(), tol)?;
    if scope == Scope::All && footprints.iter().any(|f| f.surface() >= id) {
        return Err(refuse("Stock footprint must reference a stock surface"));
    }
    let mut sheets = surfaces.to_vec();
    sheets.push(cutter);
    let partition = partition_ruled_footprints(&sheets, footprints, max_work)?;
    let mut regions = vec![];
    let mut negative = vec![];
    let mut positive = vec![];
    for (panel, groups) in partition.levels.iter().enumerate() {
        let cut = groups
            .iter()
            .position(|g| g.contains(&id))
            .ok_or_else(|| refuse("Missing cutter in partition"))?;
        let mut lower = vec![];
        let mut upper = vec![];
        let mut location = Region::Exterior;
        for [a, b] in regions::intervals(rules, &partition, panel) {
            if a < cut {
                lower.push([a, cut.min(b)]);
            }
            if cut < b {
                upper.push([cut.max(a), b]);
            }
            if a < cut && cut < b {
                location = Region::Interior;
            } else if a == cut || b == cut {
                location = Region::Boundary;
            }
        }
        regions.push(location);
        negative.push(lower);
        positive.push(upper);
    }
    if (partition.orientation < 0) ^ partition.maps[id].opposite_normals {
        std::mem::swap(&mut negative, &mut positive);
    }
    // An absent piece of a finite sheet is neither of its two outputs.
    // Never extend a clipped cutter through any missing part of a cap.
    let active = |i: usize| scope == Scope::All || partition.footprints[i].contains(&0);
    if scope == Scope::SolidOnly
        && (!regions.contains(&Region::Interior)
            || regions
                .iter()
                .enumerate()
                .any(|(i, r)| *r == Region::Interior && !active(i)))
    {
        return Err(Error::new(
            "BREP_SHEET_BOOLEAN_UNSUPPORTED",
            "Finite freeform sheet does not cover the solid section",
        ));
    }
    let mut curves = vec![];
    for i in 0..partition.panels.len() {
        if !active(i) || !regions[i].retained() {
            continue;
        }
        for arc in partition.rims(i) {
            if let Some(j) = arc.adjacent_panel
                && active(j)
                && !regions[j].retained()
            {
                // A finite trim can expose a wall *between* two levels.
                // Along it no stock cap need coincide with the cutting sheet.
                if partition.footprints[i] == partition.footprints[j]
                    && (!arc.seam || !arc.ranks[..id].contains(&arc.ranks[id]))
                {
                    return Err(refuse("Missing contact between sheet and solid boundary"));
                }
                curves.push(arc.images[id].clone());
            }
        }
    }
    let body = |intervals: &[Vec<[usize; 2]>]| {
        if scope == Scope::SheetOnly {
            return Model::empty(tol);
        }
        construct(&sheets, &partition, intervals, sources, tol)
    };
    let sheet = |keep: bool| {
        if scope == Scope::SolidOnly {
            return Model::empty(tol);
        }
        let flags = regions
            .iter()
            .enumerate()
            .map(|(i, r)| active(i) && r.retained() == keep)
            .collect();
        open_sheet(&sheets, &partition, flags, sources, tol)
    };
    Ok(Slice {
        below: body(&negative)?,
        above: body(&positive)?,
        inside: sheet(true)?,
        outside: sheet(false)?,
        regions,
        curves,
        partition,
    })
}
