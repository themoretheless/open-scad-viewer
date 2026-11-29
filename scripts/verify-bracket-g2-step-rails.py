"""Verify the full two planar G2 joins of the longitudinal bracket STEP strip."""
import hashlib
import json
import sys
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.STEPControl import STEPControl_Reader
from OCP.IFSelect import IFSelect_RetDone
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def members(shape, kind, cast):
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield cast(explorer.Current())
        explorer.Next()


def verify(directory):
    path = directory / 'part.step'
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    faces = list(members(reader.OneShape(), TopAbs_FACE, TopoDS.Face))
    surfaces = [BRep_Tool.Surface_s(face) for face in faces]
    (index,) = [i for i, s in enumerate(surfaces) if (s.UDegree(), s.VDegree()) == (5, 1)]
    strip = surfaces[index]
    reference = json.loads((directory / 'strip.json').read_text())
    assert (strip.NbUPoles(), strip.NbVPoles()) == (6, 2)
    assert not strip.IsURational() and not strip.IsVRational()
    assert strip.Bounds() == (0., 1., 0., 1.)
    points = [[strip.Pole(i, j).Coord() for j in (1, 2)] for i in range(1, 7)]
    if points[0][0][0] == 6.:
        points.reverse()  # STEP may reverse the transverse parameter.
    error = max(abs(x-y) for row, source in zip(points, reference['controlPoints'])
                for pole, expected in zip(row, source) for x, y in zip(pole, expected))
    assert error <= 1e-12
    strip_edges = list(members(faces[index], TopAbs_EDGE, TopoDS.Edge))
    for axis, level, rows in [(1, 0., points[:3]), (0, 6., points[-3:])]:
        # The first three Bernstein rows determine the full boundary two-jet.
        assert all(p[axis] == level for row in rows for p in row)
        adjacent = []
        for i, s in enumerate(surfaces):
            if i == index or not all(s.Pole(u, v).Coord()[axis] == level
                                     for u in range(1, s.NbUPoles()+1)
                                     for v in range(1, s.NbVPoles()+1)):
                continue
            adjacent.extend(e for e in members(faces[i], TopAbs_EDGE, TopoDS.Edge)
                            if any(e.IsSame(edge) for edge in strip_edges))
        assert len(adjacent) == 1
    field = json.loads((directory / 'field.json').read_text())
    assert field['complete'] and field['withinLimit'] and field['absoluteCurvatureUpperPerMm'] <= 10
    return dict(stepSha256=hashlib.sha256(path.read_bytes()).hexdigest(), planarG2Rails=2,
                maxPoleCoordinateDifferenceMm=error, nativeCurvatureBoundPerMm=field['absoluteCurvatureUpperPerMm'])


if __name__ == '__main__':
    print(json.dumps(verify(Path(sys.argv[1])), indent=2))
