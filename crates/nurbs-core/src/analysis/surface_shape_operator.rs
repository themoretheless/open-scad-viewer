//! World-coordinate curvature tensor for future geometric G2 seam inspection.
#[path = "surface_shape_operator/spectrum.rs"]
mod spectrum;
pub use spectrum::absolute_spectral_bounds;
use crate::{
    Result,
    curve_differential::Side,
    distance_bounds::{Interval as I, box_distance},
    numerics::interval_vec3::dot,
    surface::Surface,
    surface_differential::{self, Status},
    surface_measure::jets,
};
#[derive(Clone, Debug)]
pub struct Report {
    pub status: Status,
    pub normal: Option<[[f64; 2]; 3]>,
    /// A G^-1 II G^-1 A^T, extended by zero on the normal direction.
    /// Signed curvature uses orientation S_u cross S_v.
    pub tensor: Option<[[[f64; 2]; 3]; 3]>,
}
pub(crate) struct Shape {
    pub normal: [I; 3],
    pub tensor: [[I; 3]; 3],
    principal_upper: Option<f64>,
}
pub(crate) fn from_jets(j: &jets::Jets) -> Result<Option<Shape>> {
    let u = j[1][0];
    let v = j[0][1];
    let mut normal = [I::point(0.); 3];
    for k in 0..3 {
        let a = (k + 1) % 3;
        let b = (k + 2) % 3;
        normal[k] = u[a].mul(v[b])?.sub(u[b].mul(v[a])?)?;
    }
    let (lo, hi) = box_distance(&normal, &[I::point(0.); 3])?;
    if lo <= 0. {
        return Ok(None);
    }
    let area = I::new(lo, hi)?;
    let determinant = area.mul(area)?;
    for x in &mut normal {
        *x = x.div(area)?.intersect(-1., 1.)?;
    }
    let e = dot(u, u)?;
    let f = dot(u, v)?;
    let g = dot(v, v)?;
    let minus_f = I::new(-f.hi, -f.lo)?;
    let inverse = [
        [g.div(determinant)?, minus_f.div(determinant)?],
        [minus_f.div(determinant)?, e.div(determinant)?],
    ];
    let second = [
        [dot(normal, j[2][0])?, dot(normal, j[1][1])?],
        [dot(normal, j[1][1])?, dot(normal, j[0][2])?],
    ];
    let mut coefficients = [[I::point(0.); 2]; 2];
    for a in 0..2 {
        for b in 0..2 {
            for r in 0..2 {
                for s in 0..2 {
                    coefficients[a][b] = coefficients[a][b]
                        .add(inverse[a][r].mul(second[r][s])?.mul(inverse[s][b])?)?;
                }
            }
        }
    }
    let vectors = [u, v];
    let mut tensor = [[I::point(0.); 3]; 3];
    for a in 0..3 {
        for b in 0..3 {
            for r in 0..2 {
                for s in 0..2 {
                    tensor[a][b] = tensor[a][b]
                        .add(vectors[r][a].mul(coefficients[r][s])?.mul(vectors[s][b])?)?;
                }
            }
        }
    }
    let principal_upper = orthonormal_upper(e, f, area, determinant, second).ok();
    Ok(Some(Shape { normal, tensor, principal_upper }))
}
// Orthogonalize S_v against S_u. In the resulting orthonormal basis the
// shape operator is symmetric 2x2, so absolute row sums bound its spectrum.
// This avoids interval expansion from forming a world-space tensor via G^-1 twice.
fn orthonormal_upper(e: I, f: I, area: I, determinant: I, second: [[I; 2]; 2]) -> Result<f64> {
    let [[l, m], [_, n]] = second;
    let q = f.div(e)?;
    let a = l.div(e)?;
    let b = m.sub(q.mul(l)?)?.div(area)?;
    let c = n.sub(I::point(2.).mul(q)?.mul(m)?)?
        .add(q.mul(q)?.mul(l)?)?.mul(e)?.div(determinant)?;
    let mag = |x: I| x.lo.abs().max(x.hi.abs());
    Ok((mag(a).max(mag(c)) + mag(b)).next_up())
}
/// Recover the world graph derivatives through a proved nonsingular XY chart.
/// This avoids subtracting independent wide tangent boxes to prove a nearly
/// planar curvature. No planarity or orthonormality of the proposal is assumed.
pub(crate) fn from_graph_jets(j:&jets::Jets,frame:([usize;3],[f64;2]))->Result<Option<Shape>> {
    let (axes,plane)=frame;
    let (xu,xv,yu,yv)=(j[1][0][0],j[0][1][0],j[1][0][1],j[0][1][1]);
    let determinant=xu.mul(yv)?.sub(xv.mul(yu)?)?;
    if determinant.lo<=0.&&determinant.hi>=0. {return Ok(None);}
    let neg=|x:I|I::new(-x.hi,-x.lo);
    let divide=|x:I|if determinant.hi<0. {neg(x)?.div(neg(determinant)?)}else{x.div(determinant)};
    let inverse=[[divide(yv)?,divide(neg(xv)?)?],[divide(neg(yu)?)?,divide(xu)?]];
    let gradient=std::array::from_fn::<_,2,_>(|a|j[1][0][2].mul(inverse[0][a]).and_then(|x|x.add(j[0][1][2].mul(inverse[1][a])?)));
    let gradient=[gradient[0].clone()?,gradient[1].clone()?];
    let mut second=[[I::point(0.);2];2];
    for a in 0..2 {for b in 0..2 {
        let (u,v)=(usize::from(a==0)+usize::from(b==0),usize::from(a==1)+usize::from(b==1));
        second[a][b]=j[u][v][2].sub(gradient[0].mul(j[u][v][0])?)?.sub(gradient[1].mul(j[u][v][1])?)?;
    }}
    let mut graph=[[[I::point(0.);3];4];4];
    graph[1][0][axes[0]]=I::point(1.);graph[0][1][axes[1]]=I::point(1.);
    graph[1][0][axes[2]]=I::point(plane[0]).add(gradient[0])?;
    graph[0][1][axes[2]]=I::point(plane[1]).add(gradient[1])?;
    for a in 0..2 {for b in a..2 {
        let mut value=I::point(0.);
        for r in 0..2 {for s in 0..2 {value=value.add(inverse[r][a].mul(second[r][s])?.mul(inverse[s][b])?)?;}}
        graph[usize::from(a==0)+usize::from(b==0)][usize::from(a==1)+usize::from(b==1)][axes[2]]=value;
    }}
    let Some(mut shape)=from_jets(&graph)? else{return Ok(None);};
    if determinant.hi<0. {
        for x in &mut shape.normal {*x=neg(*x)?;}
        for row in &mut shape.tensor {for x in row {*x=neg(*x)?;}}
    }
    Ok(Some(shape))
}
fn graph_proposal(s:&Surface,edge:crate::analysis::surface_boundary::Boundary,range:[f64;2],reverse:bool)->Option<([usize;3],[f64;2])> {
    use crate::analysis::surface_boundary::Boundary;
    let d=[[s.knots_u[s.degree_u],s.knots_u[s.control_points.len()]],[s.knots_v[s.degree_v],s.knots_v[s.control_points[0].len()]]];
    let (fixed,max)=match edge {Boundary::UMin=>(0,false),Boundary::UMax=>(0,true),Boundary::VMin=>(1,false),Boundary::VMax=>(1,true)};
    let mut t=range[0]*0.5+range[1]*0.5;if reverse{t=1.-t;}
    let mut uv=[0.;2];uv[fixed]=d[fixed][usize::from(max)];uv[1-fixed]=d[1-fixed][0]+t*(d[1-fixed][1]-d[1-fixed][0]);
    let n=s.evaluate(uv[0],uv[1]).ok()?.unit_normal()?;
    let c=(0..3).max_by(|&a,&b|n[a].abs().total_cmp(&n[b].abs()))?;
    if n[c]==0. {return None;}
    let axes=[(c+1)%3,(c+2)%3,c];let plane=[-n[axes[0]]/n[c],-n[axes[1]]/n[c]];
    plane.iter().all(|x|x.is_finite()).then_some((axes,plane))
}

/// Local query only: this is not a whole-seam G2 certificate. Automatic needs
/// a C2 basis at interior knots; explicit sides resolve one-sided jet queries.
pub fn at(surface: &Surface, parameter: [f64; 2], sides: [Side; 2]) -> Result<Report> {
    let status = surface_differential::at(surface, parameter, sides)?.status;
    let mut report = Report {
        status,
        normal: None,
        tensor: None,
    };
    if status != Status::Available {
        return Ok(report);
    }
    let mut spans = [0; 2];
    for axis in 0..2 {
        let (p, k, n) = if axis == 0 {
            (
                surface.degree_u,
                &surface.knots_u,
                surface.control_points.len(),
            )
        } else {
            (
                surface.degree_v,
                &surface.knots_v,
                surface.control_points[0].len(),
            )
        };
        let t = parameter[axis];
        let left = sides[axis] == Side::Left || t == k[n];
        spans[axis] = (p..n)
            .find(|&i| {
                k[i] < k[i + 1]
                    && if left {
                        k[i] < t && t <= k[i + 1]
                    } else {
                        k[i] <= t && t < k[i + 1]
                    }
            })
            .ok_or_else(|| crate::input("No span owns the curvature tensor query"))?;
    }
    let j = jets::calculate_partial_stable(surface, spans, parameter.map(|t| [t, t]), [None; 2])?;
    let Some(shape) = from_jets(&j)? else {
        report.status = Status::RegularityNotProven;
        return Ok(report);
    };
    report.normal = Some(shape.normal.map(|x| [x.lo, x.hi]));
    report.tensor = Some(shape.tensor.map(|row| row.map(|x| [x.lo, x.hi])));
    Ok(report)
}

pub struct RegionReport {
    pub shape: Report,
    pub principal_curvature_upper: Option<f64>,
    pub cells: usize,
}
/// Whole natural-UV rectangle on the original representation, including
/// degenerate rectangles on interior trim lines. Differentiate original spans
/// before restriction; no rounded cropped surface is used as evidence.
pub fn rectangle_bounds(
    surface: &Surface,
    query: [[f64; 2]; 2],
    max_cells: usize,
) -> Result<RegionReport> {
    rectangle_bounds_impl(surface, query, max_cells, false, None)
}
/// Exact original C2 jets authorize crossing storage knot lines. Regularity,
/// full original-span tensor enclosures and the cell limit remain mandatory.
pub fn rectangle_bounds_with_continuity(
    surface: &Surface,
    query: [[f64; 2]; 2],
    max_cells: usize,
    continuity: &super::surface_continuity::Certificate<'_>,
) -> Result<RegionReport> {
    crate::check(
        continuity.order() >= 2 && std::ptr::eq(continuity.source(), surface),
        "Shape continuity must certify this same original surface to order two",
    )?;
    rectangle_bounds_impl(surface, query, max_cells, true, None)
}
/// One-sided tensor enclosure on one specified ORIGINAL positive knot cell.
/// Includes that cell's limiting jets at its closed boundary. No continuity,
/// regularity on other cells, pole quotient or whole-surface admission follows.
pub fn rectangle_span_bounds(surface: &Surface, span: [usize;2],
    query: [[f64;2];2], max_cells: usize) -> Result<RegionReport> {
    surface.validate()?;
    let axes = [(surface.degree_u, &surface.knots_u, surface.control_points.len()),
        (surface.degree_v, &surface.knots_v, surface.control_points[0].len())];
    crate::check(surface.control_points[0][0].len() == 3 && axes.iter().enumerate().all(|(k,(p,knots,n))|
        *p <= span[k] && span[k] < *n && knots[span[k]] < knots[span[k]+1]
        && query[k].iter().all(|v| v.is_finite()) && query[k][0] <= query[k][1]
        && knots[span[k]] <= query[k][0] && query[k][1] <= knots[span[k]+1]),
        "One-sided shape query must belong to one original positive span")?;
    rectangle_bounds_impl(surface,query,max_cells,false,Some(span))
}
fn rectangle_bounds_impl(
    surface: &Surface,
    query: [[f64; 2]; 2],
    max_cells: usize,
    exact_c2: bool,
    original_span: Option<[usize;2]>,
) -> Result<RegionReport> {
    surface.validate()?;
    crate::check(
        max_cells <= 100000,
        "Shape region needs at most 100000 cells",
    )?;
    let domains = [
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    ];
    crate::check(
        !surface.periodic_u
            && !surface.periodic_v
            && (0..2).all(|k| {
                query[k].iter().all(|x| x.is_finite())
                    && domains[k][0] <= query[k][0]
                    && query[k][0] <= query[k][1]
                    && query[k][1] <= domains[k][1]
            }),
        "Shape rectangle must lie in a nonperiodic original domain",
    )?;
    let missing = |status, cells| RegionReport {
        shape: Report {
            status,
            normal: None,
            tensor: None,
        },
        cells,
        principal_curvature_upper: None,
    };
    for (degree, knots, axis) in [
        (surface.degree_u, &surface.knots_u, 0),
        (surface.degree_v, &surface.knots_v, 1),
    ] {
        for &node in knots {
            if original_span.is_none() && !exact_c2 && domains[axis][0] < node
                && node < domains[axis][1]
                && query[axis][0] <= node
                && node <= query[axis][1]
                && (degree as isize - knots.iter().filter(|&&k| k == node).count() as isize) < 2
            {
                return Ok(missing(Status::ContinuityNotProven, 0));
            }
        }
    }
    let midpoint = query.map(|d| d[0] * 0.5 + d[1] * 0.5);
    let frame = surface
        .evaluate(midpoint[0], midpoint[1])
        .ok()
        .and_then(|p| p.unit_normal())
        .and_then(|n| {
            let z = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))?;
            if n[z] == 0. {
                return None;
            }
            let axes = [(z + 1) % 3, (z + 2) % 3, z];
            let plane = [-n[axes[0]] / n[z], -n[axes[1]] / n[z]];
            plane.iter().all(|x| x.is_finite()).then_some((axes, plane))
        });
    let mut result: Option<Shape> = None;
    let mut cells = 0;
    for u in surface.degree_u..surface.control_points.len() {
        for v in surface.degree_v..surface.control_points[0].len() {
            if original_span.is_some_and(|span| span != [u,v]) { continue; }
            let full = [
                [surface.knots_u[u], surface.knots_u[u + 1]],
                [surface.knots_v[v], surface.knots_v[v + 1]],
            ];
            let clipped =
                std::array::from_fn(|k| [query[k][0].max(full[k][0]), query[k][1].min(full[k][1])]);
            if (0..2).any(|k| full[k][0] == full[k][1] || clipped[k][0] > clipped[k][1]) {
                continue;
            }
            if cells == max_cells {
                return Ok(missing(Status::RegularityNotProven, cells));
            }
            cells += 1;
            let graph = frame
                .map(|f| {
                    jets::calculate_partial_stable_graph(surface, [u, v], clipped, [None; 2], f)
                })
                .transpose()?;
            let proposed = if let (Some(f), Some(j)) = (frame, graph.as_ref()) {
                from_graph_jets(j, f)?
            } else {
                None
            };
            let shape = match proposed {
                Some(x) => Some(x),
                None => from_jets(&jets::calculate_partial_stable(
                    surface,
                    [u, v],
                    clipped,
                    [None; 2],
                )?)?,
            };
            let Some(shape) = shape else {
                return Ok(missing(Status::RegularityNotProven, cells));
            };
            if let Some(current) = &mut result {
                current.principal_upper = current.principal_upper.zip(shape.principal_upper)
                    .map(|(a, b)| a.max(b));
                for i in 0..3 {
                    current.normal[i].lo = current.normal[i].lo.min(shape.normal[i].lo);
                    current.normal[i].hi = current.normal[i].hi.max(shape.normal[i].hi);
                    for j in 0..3 {
                        current.tensor[i][j].lo =
                            current.tensor[i][j].lo.min(shape.tensor[i][j].lo);
                        current.tensor[i][j].hi =
                            current.tensor[i][j].hi.max(shape.tensor[i][j].hi);
                    }
                }
            } else {
                result = Some(shape);
            }
        }
    }
    let Some(shape) = result else {
        return Ok(missing(Status::RegularityNotProven, cells));
    };
    Ok(RegionReport {
        shape: Report {
            status: Status::Available,
            normal: Some(shape.normal.map(|x| [x.lo, x.hi])),
            tensor: Some(shape.tensor.map(|r| r.map(|x| [x.lo, x.hi]))),
        },
        cells,
        principal_curvature_upper: shape.principal_upper,
    })
}

/// Continuous tensor/normal boxes on a normalized boundary subinterval.
/// This does not compare two surfaces or certify G2. An interior free-axis
/// knot in the query requires a C2 basis; storage seam closure is not inferred.
pub fn boundary_bounds(
    surface: &Surface,
    edge: crate::analysis::surface_boundary::Boundary,
    range: [f64; 2],
    reverse: bool,
) -> Result<Report> {
    surface.validate()?;
    crate::check(
        range.iter().all(|x| x.is_finite())
            && 0. <= range[0]
            && range[0] <= range[1]
            && range[1] <= 1.,
        "Tensor boundary range must lie in [0,1]",
    )?;
    use crate::analysis::surface_boundary::Boundary;
    let (p, k, n) = match edge {
        Boundary::UMin | Boundary::UMax => (
            surface.degree_v,
            &surface.knots_v,
            surface.control_points[0].len(),
        ),
        Boundary::VMin | Boundary::VMax => (
            surface.degree_u,
            &surface.knots_u,
            surface.control_points.len(),
        ),
    };
    let mut t = I::new(range[0], range[1])?;
    if reverse {
        t = I::point(1.).sub(t)?.intersect(0., 1.)?;
    }
    let query = I::point(k[p])
        .add(I::point(k[n]).sub(I::point(k[p]))?.mul(t)?)?
        .intersect(k[p], k[n])?;
    for &node in k {
        if k[p] < node
            && node < k[n]
            && query.lo <= node
            && node <= query.hi
            && (p as i32 - k.iter().filter(|&&x| x == node).count() as i32) < 2
        {
            return Ok(Report {
                status: Status::ContinuityNotProven,
                normal: None,
                tensor: None,
            });
        }
    }
    let frame=graph_proposal(surface,edge,range,reverse);
    let graph=frame.map(|frame|crate::analysis::surface_boundary::boundary_graph_jets(surface,edge,range,reverse,frame)).transpose()?;
    let mut result: Option<Shape> = None;
    for (index,j) in crate::analysis::surface_boundary::boundary_jets(surface, edge, range, reverse)?.iter().enumerate() {
        let graph_shape=if let (Some(frame),Some(graph))=(frame,graph.as_ref()) {from_graph_jets(&graph[index],frame)?}else{None};
        let Some(shape) = (if graph_shape.is_some(){graph_shape}else{from_jets(j)?}) else {
            return Ok(Report {
                status: Status::RegularityNotProven,
                normal: None,
                tensor: None,
            });
        };
        if let Some(result) = &mut result {
            for a in 0..3 {
                result.normal[a].lo = result.normal[a].lo.min(shape.normal[a].lo);
                result.normal[a].hi = result.normal[a].hi.max(shape.normal[a].hi);
                for b in 0..3 {
                    result.tensor[a][b].lo = result.tensor[a][b].lo.min(shape.tensor[a][b].lo);
                    result.tensor[a][b].hi = result.tensor[a][b].hi.max(shape.tensor[a][b].hi);
                }
            }
        } else {
            result = Some(shape);
        }
    }
    let Some(shape) = result else {
        return Ok(Report {
            status: Status::RegularityNotProven,
            normal: None,
            tensor: None,
        });
    };
    Ok(Report {
        status: Status::Available,
        normal: Some(shape.normal.map(|x| [x.lo, x.hi])),
        tensor: Some(shape.tensor.map(|r| r.map(|x| [x.lo, x.hi]))),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tangential_speed_shear_and_nonlinear_terms_preserve_world_tensor() {
        // Graph z=x²+2y² at the origin, composed with x=2u+v+3u²,y=3v.
        let mut j = [[[I::point(0.); 3]; 4]; 4];
        j[1][0] = [I::point(2.), I::point(0.), I::point(0.)];
        j[0][1] = [I::point(1.), I::point(3.), I::point(0.)];
        j[2][0] = [I::point(6.), I::point(0.), I::point(8.)];
        j[1][1] = [I::point(0.), I::point(0.), I::point(4.)];
        j[0][2] = [I::point(0.), I::point(0.), I::point(38.)];
        let shape = from_jets(&j).unwrap().unwrap();
        for a in 0..3 {
            for b in 0..3 {
                let value = if a == b { [2., 4., 0.][a] } else { 0. };
                let x = shape.tensor[a][b];
                assert!(x.lo <= value && value <= x.hi);
                assert!(x.hi - x.lo < 1e-8);
            }
        }
    }
}

#[path = "surface_shape_operator/span.rs"]
mod span;
pub use span::span_rectangle_bounds;

#[path = "surface_shape_operator/flat_pole.rs"]
mod flat_pole;
pub use flat_pole::{FlatPoleCertificate, FlatPoleInspection, FlatPoleReport, inspect_original_flat_pole};
mod region_pair;
pub use region_pair::{RegionPairReport, ShapeDifference, compare_rectangles};

pub(crate) use region_pair::compare_reports;
