"""Independent validation of the exported star blend with OCCT."""
import math
import tempfile
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepTools import BRepTools, BRepTools_WireExplorer
from OCP.GeomLProp import GeomLProp_SLProps
from OCP.TopoDS import TopoDS
from OCP.TopAbs import TopAbs_IN, TopAbs_ON, TopAbs_FACE, TopAbs_EDGE
from OCP.gp import gp_Pnt, gp_Pnt2d, gp_Vec

from cad_kernel_exchange import bodies, read
from cad_kernel_forms import reference


def at_station(shape, point):
    # Select the carriers geometrically. The kernel's face numbering and its
    # reported radius intervals do not participate in this check.
    for raw in bodies(shape, TopAbs_FACE):
        face = TopoDS.Face(raw)
        u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
        geom = BRep_Tool.Surface_s(face)
        x, y = point.X(), point.Y()
        if not u0-1e-6 <= x <= u1+1e-6 or not v0-1e-6 <= y <= v1+1e-6:
            continue
        q = geom.Value(x, y)
        if q.Distance(point) > 1e-6:
            continue
        if BRepClass_FaceClassifier(face, gp_Pnt2d(x, y), 1e-7).State() not in [TopAbs_IN, TopAbs_ON]:
            continue
        props = GeomLProp_SLProps(geom, x, y, 2, 1e-10)
        if not props.IsCurvatureDefined():
            raise AssertionError('Undefined curvature on a developed ridge')
        yield props, q.Distance(point)


def check_stations(shape, radii, check):
    for (i, j), r in zip([(-1, -1), (1, -1), (1, 1), (-1, 1), (0, 0)], [*radii, 460.8]):
        # The two unit-slope support planes meet at a right angle in XY.
        # The elevation at a developed station is 8 - 3 w/16, w=sqrt(3/2) R.
        z = 8. - 3.*r*math.sqrt(1.5)/16. if i else 12.5
        n = math.hypot(i, j, 2)
        expected = (i/n, j/n, 2/n)
        found = list(at_station(shape, gp_Pnt(i*10, j*10, z)))
        if len(found) != (2 if i else 1):
            raise AssertionError('Missing or duplicate ridge station')
        for props, dist in found:
            check('ridgePositionMm', dist, 1e-8)
            check('ridgeNormal', math.dist(expected, props.Normal().Coord()), 1e-8)
            check('ridgeRadiusMm', abs(-1. / props.MinCurvature() - r), 1e-7)
            check('ridgeOtherCurvaturePerMm', abs(props.MaxCurvature() + (0 if i else 1./r)), 1e-8)


def graph_faces(shape):
    # The exported roof surfaces have X(u,v)=u and Y(u,v)=v. This holds
    # for the whole support, including the portions outside trim curves.
    for raw in bodies(shape, TopAbs_FACE):
        face = TopoDS.Face(raw)
        geom = BRep_Tool.Surface_s(face)
        u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
        if all(math.dist([u, v], geom.Value(u, v).Coord()[:2]) <= 1e-8
               for u in [u0, u1] for v in [v0, v1]):
            if abs(geom.Value(u0, v0).Z()) > 1e-8 or abs(geom.Value(u1, v1).Z()) > 1e-8:
                yield face, geom


def check_edges(shape, report, check):
    # Build the incidence table from the transferred topology. A full
    # Hessian check catches mixed-derivative errors that normal curvature
    # in the direction of the edge would miss.
    edges = []
    faces = list(graph_faces(shape))
    if len(faces) != report['roofFaces']:
        raise AssertionError(('Roof face count', len(faces), report['roofFaces']))
    for face, geom in faces:
        for item in bodies(face, TopAbs_EDGE):
            edge = TopoDS.Edge(item)
            other = next((g for e, g in edges if e.IsSame(edge)), None)
            if other is None:
                edges.append((edge, [geom]))
            else:
                other.append(geom)
    smooth = 0
    for edge, sides in edges:
        if len(sides) == 1:
            continue
        if len(sides) != 2:
            raise AssertionError('Nonmanifold ridge')
        smooth += 1
        curve = BRepAdaptor_Curve(edge)
        a, b = curve.FirstParameter(), curve.LastParameter()
        for t in (0.125, 0.375, 0.5, 0.625, 0.875):
            p = curve.Value(a+t*(b-a))
            left, right = (GeomLProp_SLProps(s, p.X(), p.Y(), 2, 1e-11) for s in sides)
            for prop in [left, right]:
                check('ridgeEdgeMm', p.Distance(prop.Value()), 1e-7)
            for derivative in ('D1U', 'D1V', 'D2U', 'D2V', 'DUV'):
                x, y = (getattr(prop, derivative)().Coord() for prop in (left, right))
                check('ridgeSeam'+derivative, math.dist(x, y), 1e-7)
    if smooth != len(report['smoothEdges']):
        raise AssertionError(('Smooth edge count', smooth, len(report['smoothEdges'])))


def integrated_area(shape, order):
    # OCCT's unsplit surface area fluctuates on the degree-12 supports even
    # with a tight requested epsilon. Use its transferred controls and first
    # derivatives directly. Compare two quadrature orders on each set of
    # convex fan triangles in world XY. Only the five planar stops use GProp.
    from numpy.polynomial.legendre import leggauss
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps
    nodes, weights = leggauss(order)
    rule = list(zip(((nodes + 1) / 2).tolist(), (weights / 2).tolist()))
    roof = list(graph_faces(shape))
    areas = []
    for raw in bodies(shape, TopAbs_FACE):
        if not any(raw.IsSame(face) for face, _ in roof):
            props = GProp_GProps()
            BRepGProp.SurfaceProperties_s(raw, props, 1e-12)
            areas.append(props.Mass())
    if len(areas) != 5:
        raise AssertionError('Missing wall or floor')
    p, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    for face, geom in roof:
        wire = BRepTools_WireExplorer(BRepTools.OuterWire_s(face), face)
        ring = []
        while wire.More():
            ring.append(BRep_Tool.Pnt_s(wire.CurrentVertex()).Coord()[:2])
            wire.Next()
        x, y = [math.fsum(axis) / len(axis) for axis in zip(*ring)]
        for a, b in zip(ring, ring[1:]+ring[:1]):
            ax, ay, bx, by = a[0]-x, a[1]-y, b[0]-x, b[1]-y
            det = ax*by - ay*bx
            if det <= 0:
                raise AssertionError('Degenerate or inverted roof triangle')
            total = 0.
            for t, wt in rule:
                for r, wr in rule:
                    u = (1-t)*r
                    geom.D1(x+t*ax+u*bx, y+t*ay+u*by, p, du, dv)
                    total += wt*wr*(1-t)*du.Crossed(dv).Magnitude()
            areas.append(total*det)
    return math.fsum(areas)


def compare_ridge(request, check):
    stock = dict(apex=[0, 0, 18], rim=[[-12, -12, 6], [12, -12, 6], [12, 12, 6], [-12, 12, 6]],
                 baseZMm=0, toleranceMm=1e-7)
    plan = dict(transitionMm=[3, 8], radiiMm=[7, 1, 8, .75], trimToWalls=True)
    result = request('brep_ridge_corner', action='round', stock=stock, plan=plan)
    report, model = result['report'], result['model']
    if report['clippedEnds'] != [0, 2]:
        raise AssertionError('Incorrect wall intersections')
    with tempfile.TemporaryDirectory(prefix='cad-ridge-') as folder:
        path = Path(folder) / 'ridge.stp'
        data = request('brep_exchange_export', model=model, format='step', units='mm',
                       sharePoints=True, maxCells=1000000)
        path.write_text(data['text'], encoding='ascii')
        shape = read(path)
        volume, _, centroid = reference(shape)
        area = integrated_area(shape, 24)
        check('ridgeAreaConvergenceMm2', abs(area-integrated_area(shape, 16)), 1e-8)
        check('ridgeDesignVolumeMm3', abs(volume-report['volumeMm3']), 1e-7)
        check_stations(shape, plan['radiiMm'], check)
        check_edges(shape, report, check)
        props = request('brep_validate_continuous', model=model, massProperties=True,
                        maxCells=1000000, tolerance=1e-8)['massProperties']
        check('ridgeVolumeMm3', abs(volume-props['signedVolumeMm3']), 1e-6)
        check('ridgeAreaMm2', abs(area-props['surfaceAreaMm2']), 1e-5)
        check('ridgeCentroidMm', math.dist(centroid, props['centroid']), 1e-7)
