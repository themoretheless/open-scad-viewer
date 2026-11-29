"""Measure the longitudinal bracket's two contact rails in transverse STEP sections."""
import argparse
import json
from math import dist, sqrt
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_VERTEX
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Dir, gp_Pln, gp_Pnt


def check(path, end_setback):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError("Expected one STEP root")
    rows = []
    for z in [2, 6.5, 13, 19.5, 24]:
        plane = gp_Pln(gp_Pnt(0, 0, z), gp_Dir(0, 0, 1))
        section = BRepAlgoAPI_Section(reader.OneShape(), plane, True)
        if not section.IsDone():
            raise ValueError(f"Section failed at z={z}")
        vertices = TopExp_Explorer(section.Shape(), TopAbs_VERTEX)
        points = []
        while vertices.More():
            points.append(BRep_Tool.Pnt_s(TopoDS.Vertex(vertices.Current())).Coord())
            vertices.Next()
        setback = 1 + (end_setback - 1) * z / 26
        expected = [(6 + setback, 0, z), (6, setback, z)]
        measured = [min(points, key=lambda p: dist(p, q)) for q in expected]
        error = max(dist(p, q) for p, q in zip(measured, expected))
        # At u=1/2 the quintic Bernstein coefficients are [1,5,10,10,5,1]/32.
        # The symmetric bracket profile has two equal tangent handles on each rail.
        handle = .214 * sqrt(2)
        middle_offset = setback * (16 - 25 * handle) / 32
        midpoint = gp_Pnt(6 + middle_offset, middle_offset, z)
        clearance = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(midpoint).Vertex(), section.Shape())
        if not clearance.IsDone():
            raise ValueError(f"Mid-profile distance failed at z={z}")
        profile_error = clearance.Value()
        rows.append(dict(zMm=z, expectedSetbackMm=setback, measuredPointsMm=measured,
                         railErrorMm=error, midProfileErrorMm=profile_error,
                         maxErrorMm=max(error, profile_error)))
    return dict(toleranceMm=1e-6, passed=all(r['maxErrorMm'] <= 1e-6 for r in rows), sections=rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('path', type=Path)
    parser.add_argument('end_setback', choices=[1., 1.5], type=float)
    args = parser.parse_args()
    report = check(args.path, args.end_setback)
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report['passed'] else 1)
