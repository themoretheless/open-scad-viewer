"""B-rep change of chart checked against independent analytic solids."""
import math
import tempfile
from pathlib import Path
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeCylinder as Cylinder, BRepPrimAPI_MakeSphere as Sphere,
    BRepPrimAPI_MakeTorus as Torus, BRepPrimAPI_MakeCone as Cone,
)
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_FACE
from cad_kernel_exchange import bodies, read
from cad_kernel_forms import measurements, reference
from cad_kernel_protocols import check_lifts


def grids(checked):
    o = [0., 0., 0.]
    frame = dict(origin=o, axis=[0., 0., 1.])
    yield dict(kind='cylinder', **frame, radius=2, heights=[0, 8]), 4, Cylinder(2., 8.).Shape()
    for lo, hi, h in [(3., 1., 5.), (4., 0., 6.), (0., 4., 6.)]:
        yield (dict(kind='frustum', **frame, bottomRadius=lo, topRadius=hi, height=h),
               4, Cone(lo, hi, h).Shape())
    yield dict(kind='sphere', center=o, radius=2, poleCharts=True), 8, Sphere(2.).Shape()
    yield dict(kind='torus', center=o, axis=frame['axis'], major=3, minor=1), 16, Torus(3., 1.).Shape()
    sleeve = checked(BRepAlgoAPI_Cut(Cylinder(3., 5.).Shape(), Cylinder(1., 5.).Shape()))
    yield dict(kind='tube', **frame, outerRadius=3, innerRadius=1, height=5), 8, sleeve


def cycle(request, check, model, expected, path, units):
    is_step = path.suffix == '.step'
    options = dict(format='step' if is_step else 'iges', maxCells=1_000_000)
    export = request('brep_exchange_export', model=model, units=units, sharePoints=is_step, **options)
    path.write_text(export['text'], encoding='ascii')
    restored = read(path)
    if len(list(bodies(restored, TopAbs_FACE))) != len(model['faces']):
        raise AssertionError(('Changed number of faces', path, units))
    check_lifts(check, restored)
    # Split the integrator at all rational knot spans, including the
    # azimuthal cut. Periodicizing an unequal-weight seam distorts volume.
    props = GProp_GProps()
    error = BRepGProp.VolumePropertiesGK_s(restored, props, 1e-10, False, True, True)
    check('gridGKError', error, 1e-6)
    _, area, _ = reference(restored)
    group = 'gridStep' if is_step else 'gridIges'
    check(group+'VolumeMm3', abs(props.Mass()-expected[0]), 1e-6)
    check(group+'AreaMm2', abs(area-expected[1]), 1e-6)
    check(group+'CentreMm', math.dist(props.CentreOfMass().Coord(), expected[2]), 1e-7)
    copy = request('brep_exchange_import', text=export['text'], **options)
    if not copy['report']['identity']['preserved']:
        raise AssertionError(('Lost topology IDs', path, units))
    for kind in ('vertices', 'edges', 'faces', 'loops', 'shells', 'bodies'):
        if sorted(copy['model']['topologyIds'][kind]) != sorted(model['topologyIds'][kind]):
            raise AssertionError(('Lost identities', path, kind))
    measurements(request, check, copy['model'], expected, group+'Back')


def compare_grids(request, check, checked):
    with tempfile.TemporaryDirectory(prefix='cad-closed-grid-') as tmp:
        for shape, count, ref in grids(checked):
            expected = reference(ref)
            model = request('brep_make_primitive', shape=shape)['model']
            for n in [2, count]:
                result = request('brep_merge_faces', model=model, faces=list(range(n)), mode='grid')
                joined = result['model']
                groups = 2 if shape['kind'] == 'tube' and n == count else 1
                if len(joined['faces']) != len(model['faces']) - n + groups:
                    raise AssertionError(('Wrong grid layout', shape, result['proof']))
                measurements(request, check, joined, expected, 'gridInput')
                for ext in ['.step', '.igs']:
                    for units in ['mm', 'in']:
                        file = Path(tmp) / (shape['kind']+str(n)+'-'+units+ext)
                        cycle(request, check, joined, expected, file, units)

