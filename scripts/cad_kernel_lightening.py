"""Compare independent OCCT cuts with retained prismatic grids, including voids."""
import tempfile
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.gp import gp_Pnt
from cad_kernel_forms import reference
from cad_kernel_protocols import cycle


def compare_lightening(request, check, checked):
    def proof(key, error, bound):
        check('lighten'+key.removeprefix('protocol'), error, bound)

    def box(a, b):
        return BRepPrimAPI_MakeBox(gp_Pnt(*a), gp_Pnt(*b)).Shape()

    with tempfile.TemporaryDirectory(prefix='cut-grid-') as folder:
        for axis in range(3):
            origin = [2., -17., 60.]
            def pt(x, y, z):
                value = origin.copy()
                for i, v in enumerate([x, y, z]):
                    value[(axis+1+i) % 3] += v
                return value

            far = pt(20, 16, 10)
            stock = dict(kind='block', min=origin, max=far)
            for bottom, top in [(0, 0), (0, 2.5), (1.25, 0), (1.25, 2.5)]:
                op = dict(kind='lighten', pattern='grid', axis='xyz'[axis], cellMm=9, ribMm=1.2,
                          rimMm=1, bottomMm=bottom, topMm=top, seed=42, jitter=.6,
                          lineWidthMm=.4, perimeters=2)
                result = request('brep_direct_edit', model=stock, edit=op)
                report = result['report']
                count = 4 if bottom and top else 0
                if (report['cutCount'], report['skipped'], report['closedCavities']) != (4, 0, count):
                    raise AssertionError(('Incorrect cell ownership', report))
                target = box(origin, far)
                for x in [1.6, 10.6]:
                    for y in [1.6, 8.6]:
                        tool = box(pt(x, y, bottom or -1.), pt(x+7.8, y+5.8, 10-(top or -1.)))
                        target = checked(BRepAlgoAPI_Cut(target, tool))
                expected = reference(target)
                proof('CutVolumeMm3', abs(3200.-expected[0]-report['removedMm3']), 1.e-7)
                proof('CutAreaMm2', abs(expected[1]-1360.-report['addedAreaMm2']), 1.e-7)
                try:
                    cycle(request, proof, Path(folder)/'grid.step', result['model'], expected)
                except Exception as e:
                    raise AssertionError((op, 'STEP cycle failed')) from e
