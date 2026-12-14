"""Check a spinner-sun bore with OCCT Booleans, rolling fillets and revolution."""
import math
import tempfile
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire,
)
from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakeRevol
from OCP.GC import GC_MakeArcOfCircle
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt

from cad_kernel_exchange import read, bodies
from cad_kernel_forms import reference


def cylinder(radius, z, height):
    axis = gp_Ax2(gp_Pnt(0, 0, z), gp_Dir(0, 0, 1))
    return BRepPrimAPI_MakeCylinder(axis, radius, height).Shape()


def revolved_tool(r, h, bottom, top):
    """One through cutter with extended shoulders and tangent circular arcs."""
    def point(a, z):
        return gp_Pnt(a, 0, z)
    ring = [(0, -1), (r + bottom, -1), (r + bottom, 0), (r, bottom),
            (r, h - top), (r + top, h), (r + top, h + 1), (0, h + 1)]
    c = 1 - 1 / math.sqrt(2)
    middle = {2: (r + c * bottom, c * bottom), 4: (r + c * top, h - c * top)}
    wire = BRepBuilderAPI_MakeWire()
    for i, p in enumerate(ring):
        a, b = point(*p), point(*ring[(i + 1) % len(ring)])
        args = (GC_MakeArcOfCircle(a, point(*middle[i]), b).Value(),) if i in middle else (a, b)
        wire.Add(BRepBuilderAPI_MakeEdge(*args).Edge())
    face = BRepBuilderAPI_MakeFace(wire.Wire()).Face()
    return BRepPrimAPI_MakeRevol(face, gp_Ax1(point(0, 0), gp_Dir(0, 0, 1))).Shape()


def rolling(cut, radius, ends, checked):
    fillet = BRepFilletAPI_MakeFillet(cut)
    selected = set()
    for raw in bodies(cut, TopAbs_EDGE):
        edge = TopoDS.Edge(raw)
        curve = BRepAdaptor_Curve(edge)
        u, v = curve.FirstParameter(), curve.LastParameter()
        samples = [curve.Value(t) for t in (u, (u + v) / 2, v)]
        z = round(samples[0].Z())
        # A cap intersection can be split into two BSplines in the STEP
        # reader. Let OCCT propagate along a single tangent contour.
        if z not in ends or z in selected:
            continue
        if any(abs(p.Z() - z) > 1e-6 or abs(math.hypot(p.X(), p.Y()) - radius) > 1e-6
               for p in samples):
            continue
        fillet.Add(ends[z], edge)
        selected.add(z)
    if selected != set(ends):
        raise AssertionError('Could not resolve both original rims in OCCT')
    fillet.Build()
    return checked(fillet)


def stats(check, group, shape, expected, bounds):
    v, a, center = reference(shape)
    check(group + 'VolumeMm3', abs(v - expected[0]), bounds[0])
    check(group + 'AreaMm2', abs(a - expected[1]), bounds[1])
    check(group + 'CentroidMm', math.dist(center, expected[2]), bounds[2])


def compare_bore(request, check, checked):
    sun = dict(kind='gear', module=1.5, teeth=32, height=10, helixAngle=-35, herringbone=True,
               bore=42, clearance=.1, backlash=.05)
    radius, height = 22, 10
    cutter = dict(kind='cylinder', origin=[0, 0, 0], axis=[0, 0, 1], radius=radius, heights=[0, height])
    pre = request('brep_solid_boolean', first=sun, second=cutter, operation='difference')['model']
    if len(pre['bodies']) != 1 or len(pre['faces']) != 390 or not pre['shells'][0]['closed']:
        raise AssertionError('The retained cut lost a tooth or left a cap unclosed')

    def load(folder, name, data, faces, shells):
        file = Path(folder) / (name + '.step')
        file.write_text(data, encoding='ascii')
        obj = read(file)
        if len(list(bodies(obj, TopAbs_FACE))) != faces or len(list(bodies(obj, TopAbs_SHELL))) != shells:
            raise AssertionError('Unexpected OCCT topology in ' + name)
        return obj

    def export(model):
        return request('brep_exchange_export', model=model, units='mm', format='step',
                       sharePoints=True, maxCells=1000000)['text']

    rims = {.0: .08, 10.: .10}
    channel = dict(radiiMm=[22.15, 22.25], zMm=[.4, 9.6])
    ends = [dict(kind='round', radiusMm=d) for d in rims.values()]
    out = request('brep_finish_bore', model=pre, boreRadiusMm=radius, ends=ends,
                  channel=channel, step=dict(units='mm', sharePoints=True))
    if out['metadataLoss'] or out['report']['resultFaces'] != 408:
        raise AssertionError(('Missing part history or faces', out['metadataLoss']))
    with tempfile.TemporaryDirectory(prefix='cad-spinner-') as folder:
        stock = load(folder, 'original', export(sun), 418, 1)
        enlarged = load(folder, 'cut', export(pre), 390, 1)
        finished = load(folder, 'rounds', out['step'], 408, 2)
    cut = checked(BRepAlgoAPI_Cut(stock, cylinder(radius, -1, height + 2)))
    stats(check, 'boreCut', enlarged, reference(cut), (1e-5, 1e-5, 1e-7))
    # OCCT uses approximate splines for a rolling fillet on a STEP spline
    # cap. Also compare against a separate tool made of two circular arcs.
    rolled = rolling(cut, radius, rims, checked)
    tool = revolved_tool(radius, height, *rims.values())
    profiled = checked(BRepAlgoAPI_Cut(stock, tool))
    void = checked(BRepAlgoAPI_Cut(cylinder(22.25, .4, 9.2), cylinder(22.15, -1, 12)))
    for name, part, bounds in [
        ('boreRolling', rolled, (5e-4, 5e-4, 2e-6)),
        ('boreRevolve', profiled, (5e-5, 5e-5, 2e-7)),
    ]:
        hollow = checked(BRepAlgoAPI_Cut(part, void))
        stats(check, name, finished, reference(hollow), bounds)

    # Compare only the added cuts. All tooth faces and the large outer
    # loops of the planar caps cancel in these differences.
    before, area0, _ = reference(enlarged)
    after, area1, _ = reference(finished)
    chamber_volume, chamber_area, _ = reference(void)
    check('boreChamberMm3', abs(chamber_volume - out['report']['channelVolumeMm3']), 1e-9)
    check('boreEndCutsMm3', abs(before - after - chamber_volume - sum(out['report']['endCutMm3'])), 1e-6)
    # A quadrant between a cylinder and the upper plane revolves about Z.
    # Subtract the old end annulus and the covered straight land from its area.
    delta = sum(2 * math.pi * d * ((radius + d) * math.pi / 2 - d - radius)
                - math.pi * d * (2 * radius + d) for d in rims.values())
    check('boreEndCutsMm2', abs(area1 - area0 - chamber_area - delta), 1e-6)
    check('boreClearanceMm', abs(out['report']['radialClearanceLowerMm'] - .05), 1e-9)
