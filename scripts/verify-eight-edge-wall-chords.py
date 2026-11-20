"""Independent normal-chord measurements for the eight-edge bipyramid fixture."""
import argparse
import hashlib
import json
import math
from pathlib import Path
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.STEPControl import STEPControl_Reader
from OCP.IFSelect import IFSelect_RetDone
from OCP.TopAbs import TopAbs_IN, TopAbs_REVERSED, TopAbs_OUT
from OCP.gp import gp_Pnt, gp_Dir, gp_Lin, gp_Vec


def measure(shape, azimuth):
    # Normal to a triangular face of the original regular octagonal bipyramid.
    radial = 1. / math.cos(math.pi / 8)
    direction = gp_Dir(radial * math.cos(azimuth), radial * math.sin(azimuth), 1.)
    origin = gp_Pnt(*[-12. * c for c in direction.Coord()])
    report = measure_ray(shape, origin, direction)
    expected = 20. / math.hypot(radial, 1.)
    assert abs(report['lengthMm'] - expected) <= 1e-7
    return dict(report, expectedMm=expected)


def measure_ray(shape, origin, direction):
    query = IntCurvesFace_ShapeIntersector()
    query.Load(shape, 1e-8)
    query.Perform(gp_Lin(origin, direction), 0., 24.)
    assert query.IsDone() and query.NbPnt() == 2
    hits = []
    for index in (1, 2):
        face = query.Face(index)
        point, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
        BRepAdaptor_Surface(face).D1(query.UParameter(index), query.VParameter(index),
                                     point, du, dv)
        normal = du.Crossed(dv).Normalized()
        if face.Orientation() == TopAbs_REVERSED:
            normal.Reverse()
        assert query.State(index) == TopAbs_IN
        hits.append(dict(t=query.WParameter(index), point=point.Coord(),
                         normalDot=normal.Dot(gp_Vec(direction)),
                         normalSineSquared=normal.Crossed(gp_Vec(direction)).SquareMagnitude()))
    entry, exit_hit = sorted(hits, key=lambda hit: hit['t'])
    assert entry['normalDot'] < -0.999999 and exit_hit['normalDot'] > 0.999999
    assert all(hit['normalSineSquared'] <= 1e-6 for hit in hits)
    middle = (entry['t'] + exit_hit['t']) / 2
    for t, expected in [(0., TopAbs_OUT), (middle, TopAbs_IN), (24., TopAbs_OUT)]:
        point = origin.Translated(gp_Vec(direction).Multiplied(t))
        assert BRepClass3d_SolidClassifier(shape, point, 1e-8).State() == expected
    length = exit_hit['t'] - entry['t']
    return dict(origin=origin.Coord(), direction=direction.Coord(), hits=[entry, exit_hit],
                lengthMm=length)


def main():
    if not __debug__:
        raise RuntimeError("Enable assertions to check endpoint classification and normals")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('step', type=Path)
    args = parser.parse_args()
    reader = STEPControl_Reader()
    if reader.ReadFile(str(args.step)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError('Expected one STEP root')
    samples = [measure(reader.OneShape(), (2*i+1)*math.pi/8) for i in range(8)]
    # Measured station on the curved strip, independent of the eight center lines.
    direction = gp_Dir(-0.2810846377148203, 0.678598344545847, -0.678598344545847)
    station = gp_Pnt(0.8838074364199837, -1.9252800256417018, 7.708623586133438)
    origin = station.Translated(gp_Vec(direction).Multiplied(-1.))
    strip = measure_ray(reader.OneShape(), origin, direction)
    assert min(s['lengthMm'] for s in samples) - strip['lengthMm'] > 1e-6
    print(json.dumps(dict(stepSha256=hashlib.sha256(args.step.read_bytes()).hexdigest(),
                          scope='Eight center chords and a shorter chord through the curved strip',
                          curvedStripChord=strip,
                          samples=samples), indent=2))


if __name__ == '__main__':
    main()
