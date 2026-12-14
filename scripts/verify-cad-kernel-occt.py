#!/usr/bin/env python3
"""Differential checks for the retained CAD kernel against OpenCascade.

Build with npm run build:cad-kernel. Use a Python environment with cadquery-ocp.
No exported triangles or sampled polygons are used as reference geometry.
"""
import json
import math
import subprocess
import sys
from pathlib import Path

import OCP
from cad_kernel_grid import compare_grids
from cad_kernel_exchange import ap242_pmi, ap242_replicas, bounded_sheet, exported_solids
from cad_kernel_contacts import compare_contacts
from cad_kernel_forms import compare_forms
from cad_kernel_ridge import compare_ridge
from cad_kernel_bore import compare_bore
from cad_kernel_direct import compare_direct
from cad_kernel_protocols import compare_protocols
from cad_kernel_columns import compare_columns
from cad_kernel_revolution import compare_sections, compare_solids
from OCP.BRep import BRep_Tool
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_MakeVertex,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeHalfSpace
from OCP.GProp import GProp_GProps
from OCP.Geom import Geom_BezierCurve, Geom_BezierSurface
from OCP.GeomAPI import GeomAPI_IntCS
from OCP.TopAbs import TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.collections import Array1_double, Array1_gp_Pnt, Array2_double, Array2_gp_Pnt
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt, gp_Vec

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'crates' / 'target' / 'debug' / ('osv-cad-kernel.exe' if sys.platform == 'win32' else 'osv-cad-kernel')
STATS = {}


def request(op, **args):
    # The native comparison suite runs a debug kernel under shared CI load.
    deadline = 240 if op in ('nurbs_analytic_section','brep_solid_boolean','brep_validate_continuous',
                             'nurbs_quadratic_contacts', 'brep_full_round', 'brep_miter_shell',
                             'brep_direct_edit', 'brep_direct_history', 'brep_merge_faces',
                             'brep_finish_bore', 'brep_make_primitive', 'brep_ridge_corner', 'brep_exchange_export', 'brep_exchange_import') else 30
    response = subprocess.run([str(BINARY)], input=json.dumps(dict(op=op, **args)),
                              text=True, capture_output=True, check=True, timeout=deadline)
    reply = json.loads(response.stdout)
    if not reply.get('ok'):
        raise RuntimeError((op, reply.get('error')))
    return reply['value']


def check(group, error, bound):
    if not math.isfinite(error) or not 0 <= error <= bound:
        raise AssertionError(f'{group}: error {error} exceeds {bound}')
    stat = STATS.setdefault(group, {'comparisons': 0, 'maximum': 0., 'limit': bound})
    stat['comparisons'] += 1
    stat['maximum'] = max(stat['maximum'], error)


def patch(control, n=4, weights=None):
    k = [0.] * n + [1.] * n
    return dict(degreeU=n - 1, degreeV=n - 1, knotsU=k, knotsV=k,
                controlPoints=[[list(control(i, j)) for j in range(n)] for i in range(n)],
                weights=weights or [[1.] * n for _ in range(n)])


def surface(data):
    net = data['controlPoints']
    n, m = len(net), len(net[0])
    if (n, m) != (data['degreeU'] + 1, data['degreeV'] + 1):
        raise AssertionError('Expected a Bezier net')
    poles = Array2_gp_Pnt(1, n, 1, m)
    weights = Array2_double(1, n, 1, m)
    for i, row in enumerate(net, 1):
        for j, p in enumerate(row, 1):
            poles.SetValue(i, j, gp_Pnt(*p))
            weights.SetValue(i, j, data['weights'][i - 1][j - 1])
    return Geom_BezierSurface(poles, weights)


def curve(data):
    n = len(data['controlPoints'])
    if n != data['degree'] + 1:
        raise AssertionError('Expected a Bezier curve')
    poles = Array1_gp_Pnt(1, n)
    weights = Array1_double(1, n)
    for i, (p, w) in enumerate(zip(data['controlPoints'], data['weights']), 1):
        poles.SetValue(i, gp_Pnt(*p))
        weights.SetValue(i, w)
    return Geom_BezierCurve(poles, weights)


def members(shape, kind, cast):
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield cast(explorer.Current())
        explorer.Next()


def checked(operation):
    if not operation.IsDone() or not BRepCheck_Analyzer(operation.Shape()).IsValid():
        raise AssertionError('OCCT reference operation failed')
    return operation.Shape()


def sheet(s, outer=None, holes=None, reversed_use=False):
    region = dict(outer=outer or [[0, 0], [1, 0], [1, 1], [0, 1]], holes=holes or [])
    return request('brep_make_uv_sheet', surface=s, regions=[region], reversed=reversed_use,
                   toleranceMm=1e-7)['model']


def solid_trims():
    box = request('brep_make_box', min=[0]*3, max=[1]*3)['model']
    stock = BRepPrimAPI_MakeBox(1., 1., 1.).Shape()
    for x, y, z in [(0., 0., .125), (0., 0., .75), (1., 1., 1.5),
                    (.25, .5, .875), (-.5, .25, .375), (1., 0., .625)]:
        s = patch(lambda u, v: (u, v, z - x*u - y*v), 2)
        support = gp_Pln(gp_Pnt(0, 0, z), gp_Dir(x, y, 1))
        face = BRepBuilderAPI_MakeFace(support).Face()
        for reverse in (False, True):
            reference_point = gp_Pnt(0., 0., z + (1. if reverse else -1.))
            half = BRepPrimAPI_MakeHalfSpace(face, reference_point).Solid()
            expected = checked(BRepAlgoAPI_Common(stock, half))
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(expected, props)
            cut = request('brep_sheet_boolean', first=box, second=sheet(s, reversed_use=reverse),
                          operation='trimSolidBySheet')['model']
            actual = request('brep_validate_continuous', model=cut, maxCells=100000,
                             massProperties=True, tolerance=1e-9)['massProperties']
            check('solidVolumeMm3', abs(actual['signedVolumeMm3'] - props.Mass()), 1e-9)
            check('solidCentroidMm', gp_Pnt(*actual['centroid']).Distance(props.CentreOfMass()), 1e-9)


def graph_solid_trims():
    box = request('brep_make_box', min=[0]*3, max=[1]*3)['model']
    stock = BRepPrimAPI_MakeBox(1., 1., 1.).Shape()
    for axis in range(3):
        def pole(i, j):
            p = [0.] * 3
            x, y = i - .5, j - .5
            p[(axis+1)%3], p[(axis+2)%3] = x, y
            p[axis] = .25 + x*y*.25
            return p
        s = patch(pole, 3)
        face = BRepBuilderAPI_MakeFace(surface(s), 1e-9).Face()
        for reverse in (False, True):
            p = [.5] * 3
            p[axis] = .875 if reverse else .125
            half = BRepPrimAPI_MakeHalfSpace(face, gp_Pnt(*p)).Solid()
            expected = checked(BRepAlgoAPI_Common(stock, half))
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(expected, props, 1e-11)
            cut = request('brep_sheet_boolean', first=box, second=sheet(s, reversed_use=reverse),
                          operation='trimSolidBySheet')['model']
            actual = request('brep_validate_continuous', model=cut, maxCells=100000,
                             massProperties=True, tolerance=1e-9)['massProperties']
            check('graphSolidVolumeMm3', abs(actual['signedVolumeMm3'] - props.Mass()), 2e-7)
            check('graphSolidCentroidMm', gp_Pnt(*actual['centroid']).Distance(props.CentreOfMass()), 2e-7)


def restricted_surfaces():
    for weights in (None, [[1, 2, 3, 4], [1, .25, 1, 3], [2, .25, .25, .5], [4, 1, .5, 2]]):
        s = patch(lambda i, j: (i, j, (i-1)*(j-1)/8), weights=weights)
        source = surface(s)
        for domain in [[.25, 1., 0., .75], [.1, .7, .23, .875], [0., .375, .25, .88]]:
            a, b, c, d = domain
            result = request('nurbs_restrict_surface', surface=s, domain=domain,
                             maxExactWork=1000000, toleranceMm=1e-10)
            restricted = surface(result['surface'])
            for u in [0., .125, .25, .375, .5, .625, .75, .875, 1.]:
                for v in [0., .125, .25, .375, .5, .625, .75, .875, 1.]:
                    expected = source.Value(a + (b-a)*u, c + (d-c)*v)
                    check('restrictedSurfaceMm', restricted.Value(u, v).Distance(expected), 1e-10)


def closed_sections():
    for slope in (0., .125):
        def z(i, j):
            return .25 + slope*i*j
        k = [.25, -.25, .25]
        a = patch(lambda i, j: (i/2, j/2, z(i, j)+k[i]+k[j]-.0625), 3)
        b = patch(lambda i, j: (i/2, j/2, z(i, j)), 3)
        faces = [BRepBuilderAPI_MakeFace(surface(s), 1e-9).Face() for s in (a, b)]
        section = BRepAlgoAPI_Section(*faces, False)
        section.Approximation(True)
        section.Build()
        ref = checked(section)
        if not list(members(ref, TopAbs_EDGE, TopoDS.Edge)):
            raise AssertionError('Missing OCCT closed section')
        result = request('nurbs_graph_section', first=a, second=b, toleranceMm=1e-8,
                         parameterTolerance=1e-10, maxCurveWork=1000000, maxClassificationWork=4096)
        branch, = result['branches']
        if not branch['closed'] or len(branch['edges']) != 4 or result['kind'] != 'closedEllipse':
            raise AssertionError('Lost the closed component')
        curves = [curve(result['edges'][i]['curve']) for i in branch['edges']]
        for index, c in enumerate(curves):
            check('ellipseSeamMm', c.Value(1.).Distance(curves[(index+1)%len(curves)].Value(0.)), 1e-8)
            for t in [j/12 for j in range(13)]:
                p = c.Value(t)
                d = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(p).Vertex(), ref)
                if not d.IsDone():
                    raise AssertionError('No OCCT section distance')
                check('closedSectionMm', d.Value(), 2e-6)
                check('ellipseProjectedRadius', abs(math.hypot(p.X()-.5, p.Y()-.5)-.25), 1e-8)
                check('ellipseHeightMm', abs(p.Z()-.25-4*slope*p.X()*p.Y()), 1e-8)


def sections():
    xy = patch(lambda u, v: (u, v, 0))
    rational = patch(lambda u, v: (u, v, (v-1)*(v-2) + u*v/4), weights=[[1., 2., .5, 1.]] * 4)
    for graph in (xy, rational):
        for start, step in [(.5, .5), (1., .5), (0., 1.)]:
            plane = patch(lambda u, v: (1.5, start + u*step, 2*v - 1))
            faces = [BRepBuilderAPI_MakeFace(surface(s), 1e-8).Face() for s in (graph, plane)]
            ref = checked(BRepAlgoAPI_Section(*faces))
            edges = list(members(ref, TopAbs_EDGE, TopoDS.Edge))
            if len(edges) != 1:
                raise AssertionError(f'Expected one OCCT section edge, found {len(edges)}')
            ends = [BRep_Tool.Pnt_s(v) for v in members(ref, TopAbs_VERTEX, TopoDS.Vertex)]
            for first, second in [(graph, plane), (plane, graph)]:
                result = request('brep_intersect_surface_surface', first=first, second=second)
                if result['unresolved'] or result['permitsTopologyChange']:
                    raise AssertionError('Unexpected intersection scope')
                component, = result['components']
                curves = [curve(request('brep_intersection_trace_curve', trace=component[key]))
                          for key in ('first', 'second')]
                for endpoint in ends:
                    error = min(endpoint.Distance(curves[0].Value(t)) for t in (0., 1.))
                    check('sectionEndpointMm', error, 2e-6)
                for i in range(17):
                    t = i/16
                    p, q = (c.Value(t) for c in curves)
                    check('pairedTraceMm', p.Distance(q), 1e-8)
                    distance = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(p).Vertex(), ref)
                    if not distance.IsDone():
                        raise AssertionError('OCCT distance unresolved')
                    check('sectionDistanceMm', distance.Value(), 2e-6)


def sheet_trims():
    # A re-entrant outline and a square hole are modeled independently as OCCT
    # wires, including a tool crossing a corner of the hole.
    s = patch(lambda x, y: (4*x, 4*y, 0.5), 2)
    xy = [[0, 0], [1, 0], [1, 1], [.75, 1], [.75, .5], [.625, .5], [.625, 1], [0, 1]]
    hole = [[.125, .125], [.125, .375], [.375, .375], [.375, .125]]
    original = sheet(s, xy, [hole])

    def wire(ring):
        polygon = BRepBuilderAPI_MakePolygon()
        for u, v in ring:
            polygon.Add(gp_Pnt(4*u, 4*v, .5))
        polygon.Close()
        return polygon.Wire()

    maker = BRepBuilderAPI_MakeFace(wire(xy))
    maker.Add(wire(hole))
    reference = checked(maker)
    for x0, y0, x1, y1 in [(.25, .25, 2., 2.), (1., 1., 3.5, 3.5),
                           (-1., 2.25, 5., 3.75), (-1., -1., 5., 5.), (5., 5., 6., 6.)]:
        lower, upper = [x0, y0, 0], [x1, y1, 1]
        tool = request('brep_make_box', min=lower, max=upper)['model']
        result = request('brep_sheet_boolean', first=original, second=tool, operation='splitSheetBySolid')
        solid = BRepPrimAPI_MakeBox(gp_Pnt(*lower), gp_Pnt(*upper)).Shape()
        area = 0.
        for key, op in [('inside', BRepAlgoAPI_Common), ('outside', BRepAlgoAPI_Cut)]:
            expected = checked(op(reference, solid))
            props = GProp_GProps()
            BRepGProp.SurfaceProperties_s(expected, props)
            actual = result[key]
            value = 0.
            for face in actual['faces']:
                for idx in [face['outer'], *face['holes']]:
                    for coedge in actual['loops'][idx]['coedges']:
                        edge = actual['edges'][coedge['edge']]
                        a, b = [actual['vertices'][v]['point'] for v in edge['vertices']]
                        sign = -1 if coedge.get('reversed', False) else 1
                        value += sign * (a[0]*b[1] - b[0]*a[1])/2
            check('trimmedSheetAreaMm2', abs(value-props.Mass()), 1e-8)
            area += value
        check('sheetAreaConservationMm2', abs(area-14.), 1e-8)


def curve_contacts():
    s = patch(lambda i, j: (i/2, j/2, (-1. if i == 1 else 1.) + i*j/4), 3)
    curved = patch(lambda i, j: (i/2, j/2, (-1. if i == 1 else 1.) + i*j/4), 3,
                   [[1., .625, 2.], [1.5, 1., .75], [2., 1.25, 1.]])
    curved['controlPoints'][1][2][0] += 0.0625
    for patch_data in (s, curved):
        geom = surface(patch_data)
        paths = []
        for u, v in [(.2, .6), (.375, .5625), (.75, .75), (.94, .09), (.01, .5)]:
            x, y, z = geom.Value(u, v).Coord()
            paths.append([[x, y, z-1.], [x, y, z+1.]])
        if patch_data is s:
            paths.append([[0., .5, .25], [1., .5, .75]])
        for path in paths:
            for weights in ([1., 1.], [1., 2.]):
                source = dict(degree=1, controlPoints=path, weights=weights, knots=[0., 0., 1., 1.])
                occ = GeomAPI_IntCS(curve(source), geom)
                result = request('brep_intersect_curve_surface', curve=source, surface=patch_data)
                roots = result['components']
                if (not occ.IsDone() or occ.NbSegments() or not roots or len(roots) != occ.NbPoints()
                        or result['unresolved'] or result['permitsTopologyChange']):
                    raise AssertionError(('Inconsistent finite point census', result, occ.NbPoints()))
                remaining = set(range(1, occ.NbPoints()+1))
                for r in roots:
                    pt = gp_Pnt(*r['curve']['point'])
                    k = min(remaining, key=lambda j: pt.Distance(occ.Point(j)))
                    remaining.remove(k)
                    check('curveSurfacePointMm', pt.Distance(occ.Point(k)), 2e-6)
                    u, v, t = occ.Parameters(k)
                    for expected, value in zip([u, v, t], [*r['uv'], r['curve']['parameter']]):
                        check('curveSurfaceParameter', abs(value-expected), 2e-6)
                    check('curveSurfaceReplayMm', pt.Distance(geom.Value(*r['uv'])), 1e-9)


def continued_surfaces():
    sources = [
        patch(lambda u, v: (u*(1+2*v), v, u*v), 2),
        patch(lambda u, v: (u, v, (u-v)**2/5), weights=[[1., 2., .5, 1.]] * 4),
    ]
    for source in sources:
        original = surface(source)
        for axis in ('u', 'v'):
            for end, target in [('start', -.025), ('stop', 1.025)]:
                extended = request('nurbs_extend_surface', surface=source, axis=axis, end=end,
                                   targetParameter=target, continuity='c2')
                if not extended['stable']:
                    raise AssertionError('Unexpected instability')
                a, b, c, d = extended['domain']
                widened = surface(extended['surface'])
                for i in range(9):
                    for j in range(9):
                        u, v = i/8, j/8
                        expected = original.Value(a + (b-a)*u, c + (d-c)*v)
                        check('surfaceContinuationMm', widened.Value(u, v).Distance(expected), 1e-10)


def root_contact():
    source = dict(degree=2, knots=[0., 0., 0., 1., 1., 1.], weights=[1., 1., 1.],
                  controlPoints=[[0., 0., 1.], [1., 0., -2.], [2., 0., 4.]])
    result = request('brep_intersect_curve_plane', curve=source, plane={'normal': [0, 0, 1], 'offset': 0})
    event, = result['components']
    root = event['curve']
    if root['multiplicity'] != 2 or not root['parameterInterval'][0] <= 1/3 <= root['parameterInterval'][1]:
        raise AssertionError('Incorrect contact order or enclosure')
    p, d1, d2 = gp_Pnt(), gp_Vec(), gp_Vec()
    curve(source).D2(root['parameter'], p, d1, d2)
    check('contactPositionMm', p.Distance(gp_Pnt(*root['point'])), 1e-12)
    check('contactFirstDerivative', abs(d1.Z()), 1e-12)
    check('contactSecondDerivative', abs(d2.Z()-18), 1e-12)


if __name__ == '__main__':
    compare_contacts(request, check, surface)
    compare_forms(request, check, checked)
    compare_grids(request, check, checked)
    compare_ridge(request, check)
    compare_bore(request, check, checked)
    compare_direct(request, check, checked)
    compare_protocols(request, check, checked)
    compare_sections(request, check, checked)
    compare_solids(request, check, checked)
    bounded_sheet(request, check, surface)
    ap242_replicas(request, check)
    ap242_pmi(request, check)
    exported_solids(request, check)
    compare_columns(request, check, patch, surface, checked)
    root_contact()
    solid_trims()
    graph_solid_trims()
    restricted_surfaces()
    closed_sections()
    sheet_trims()
    curve_contacts()
    sections()
    continued_surfaces()
    print(json.dumps({'ocp': OCP.__version__, 'results': STATS}, indent=2))
