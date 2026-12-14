"""Re-author edited carriers in OCCT and compare both sides of STEP exchange."""
import math
import tempfile
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.TopAbs import TopAbs_FACE, TopAbs_SHELL
from cad_kernel_exchange import bodies, read
from cad_kernel_edge_finishes import compare_edge_finishes
from cad_kernel_prism import compare_prism
from cad_kernel_lightening import compare_lightening
from cad_kernel_forms import measurements, reference
from cad_kernel_revolution import primitive


def cases():
    center = [12., -3., 5.]
    axis = [0., .6, .8]
    ring = dict(kind='torus', center=center, axis=axis, major=7, minor=2)
    ball = dict(kind='sphere', center=center, radius=4)
    stem = dict(kind='cylinder', origin=center, axis=axis, radius=5, heights=[0, 4])
    sleeve = dict(kind='tube', origin=center, axis=axis, outerRadius=6, innerRadius=5, height=4)
    taper = dict(kind='frustum', origin=center, axis=axis, bottomRadius=6, topRadius=3, height=4)
    cone = dict(kind='cone', apex=center, axis=axis, radius=3, height=4)

    def move(f, v):
        return dict(kind='move', face=f, vectorMm=v, scope='carrier')

    def offset(f, d):
        return dict(kind='offset', face=f, distanceMm=d, scope='carrier')

    def replace(f, kind, **args):
        return dict(kind='replace', face=f, target=dict(kind=kind, **args))

    yield 'ring', ring, [offset(4, .5), move(7, [2, -4, 1])], dict(ring, center=[14, -7, 6], minor=2.5)
    yield 'ring-resize', ring, [replace(2, 'torus', majorMm=6, minorMm=1.25)], dict(ring, major=6, minor=1.25)
    yield 'ball', ball, [move(3, [3, -2, 6]), replace(4, 'sphere', radiusMm=3.5)], dict(ball, center=[15, -5, 11], radius=3.5)
    yield 'taper', stem, [replace(0, 'frustum', radiiMm=[6, 3])], taper
    yield 'taper-cap', taper, [move(5, [5, 1.2, 1.6])], dict(taper, height=6, topRadius=1.5)
    yield 'taper-side', taper, [offset(1, .8)], dict(taper, bottomRadius=7, topRadius=4)
    yield 'apex', cone, [offset(1, .6)], dict(cone, apex=[12, -3.6, 4.2], radius=3.75, height=5)
    yield 'annulus', sleeve, [offset(0, .5), offset(6, .25)], dict(sleeve, outerRadius=6.5, innerRadius=4.75)
    yield 'wall', sleeve, [replace(4, 'tube', outerMm=8, innerMm=7.5), move(9, [5, .6, .8])], dict(sleeve, outerRadius=8, innerRadius=7.5, height=5)


def reference_solid(target, checked):
    if target['kind'] != 'tube':
        return primitive(target).Shape()
    def wall(radius, lo, hi):
        return primitive(dict(kind='cylinder', axis=target['axis'], origin=target['origin'],
                              radius=radius, heights=[lo, hi])).Shape()
    h = target['height']
    return checked(BRepAlgoAPI_Cut(wall(target['outerRadius'], 0, h), wall(target['innerRadius'], -1, h+1)))


def compare_direct(request, check, checked):
    compare_edge_finishes(request, check, checked)
    compare_prism(request, check)
    compare_lightening(request, check, checked)
    with tempfile.TemporaryDirectory(prefix='cad-direct-') as folder:
        for i, (name, stock, edits, target) in enumerate(cases()):
            state = request('brep_direct_history', action='create', model=stock)
            ids = state['model']['topologyIds']
            for k, edit in enumerate(edits):
                state = request('brep_direct_history', action='commit', document=state['document'],
                                current=state['model'], change=dict(type='append', id=f's{k}', edit=edit))
                report = state['steps'][-1]['report']
                if not report['closed'] or report['supportErrorMm'] > state['model']['toleranceMm']:
                    raise AssertionError((name, report))
            model = state['model']
            if any(model['topologyIds'][key] != ids[key] for key in ('vertices', 'edges', 'faces')):
                raise AssertionError(('Lost identities', name))
            expected = reference(reference_solid(target, checked))
            measurements(request, check, model, expected, 'direct')
            step = dict(format='step', maxCells=1000000)
            data = request('brep_exchange_export', model=model, units=('mm','cm','in','m')[i%4],
                           sharePoints=True, **step)['text']
            path = Path(folder) / (name+'.step')
            path.write_text(data, encoding='ascii')
            restored = read(path)
            for kind, field in [(TopAbs_FACE, 'faces'), (TopAbs_SHELL, 'shells')]:
                if len(list(bodies(restored, kind))) != len(model[field]):
                    raise AssertionError(('STEP topology changed', name, field))
            v, a, c = reference(restored)
            check('directStepVolumeMm3', abs(v-expected[0]), 1e-6)
            check('directStepAreaMm2', abs(a-expected[1]), 1e-6)
            check('directStepCentroidMm', math.dist(c, expected[2]), 1e-7)
            copy = request('brep_exchange_import', text=data, **step)['model']
            if copy['topologyIds']['faces'] != ids['faces']:
                raise AssertionError(('STEP names changed', name))
            measurements(request, check, copy, expected, 'directReimport')
