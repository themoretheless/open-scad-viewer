"""Measure the 19-edit flange and its rebuilt outer rim in an independent STEP reader."""
import argparse
import hashlib
import json
import math
from pathlib import Path

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.IFSelect import IFSelect_RetDone
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt


def measure(shape, origin, direction, expected):
    query = IntCurvesFace_ShapeIntersector()
    query.Load(shape, 1e-8)
    query.Perform(gp_Lin(gp_Pnt(*origin), gp_Dir(*direction)), 0, 100)
    assert query.IsDone()
    hits = []
    for t in sorted(query.WParameter(i) for i in range(1, query.NbPnt() + 1)):
        if not hits or abs(t - hits[-1]) > 1e-7:
            hits.append(t)
    assert len(hits) == len(expected), (origin, direction, hits, expected)
    error = max(abs(a-b) for a, b in zip(hits, expected))
    assert error <= 1e-6, (origin, direction, hits, expected)
    return dict(origin=origin, direction=direction, expectedMm=expected, actualMm=hits, maxErrorMm=error)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('step', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(args.step)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    assert solids.More() and BRepCheck_Analyzer(shape).IsValid()
    solids.Next()
    assert not solids.More()
    gauges = [measure(shape, [16, 0, -1], [0, 0, 1], [1, 13])]
    for quadrant in range(4):
        angle = math.pi * (quadrant + .5) / 2
        axis = [math.cos(angle), math.sin(angle), 0]
        gauges.append(measure(shape, [6, 0, 6], axis, [6.5, 20]))
        for t in (.25, .5, .75):
            basis = [math.comb(4,i)*t**i*(1-t)**(4-i) for i in range(5)]
            z = sum(b*c for b,c in zip(basis,[11,11.5,12,12,12]))
            r = sum(b*c for b,c in zip(basis,[20,20,20,19.5,19]))
            gauges.append(measure(shape, [6, 0, z], axis, [6.5, r]))
    args.report.write_text(json.dumps(dict(stepSha256=hashlib.sha256(args.step.read_bytes()).hexdigest(),
        validSolid=True, gauges=gauges), indent=2)+'\n')


if __name__ == '__main__':
    main()
