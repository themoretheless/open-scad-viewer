"""Measure the canonical six-arm STEP at its six prescribed midline stations."""
import argparse
import hashlib
import json
import math
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.STEPControl import STEPControl_Reader
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt


def measure(path, placement=None, sample_branches=False, requested_radii=None):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError("Expected one readable STEP root")
    ray = IntCurvesFace_ShapeIntersector()
    ray.Load(reader.OneShape(), 1e-9)
    scale = 138600 / 262144
    stations = [(0,-8), (0,8), (-8,0), (8,0), (-8,8), (8,-8)]
    radii = [2.55,2.62,2.72,2.84,0.87,0.93] if requested_radii is None else requested_radii
    if len(radii) != 6 or not all(math.isfinite(r) and r > 0 for r in radii):
        raise ValueError("Expected six positive finite station radii")
    gauges = list(zip(stations, radii))
    if placement is None:
        placement = [[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,1]]
    rows = placement[:3]
    if (len(placement) != 4 or any(len(row) != 4 for row in placement)
            or placement[3] != [0,0,0,1]
            or any(abs(sum(a*b for a,b in zip(rows[i][:3], rows[j][:3])) - int(i==j)) > 1e-12
                   for i in range(3) for j in range(3))):
        raise ValueError("Expected a rigid station placement")
    direction = [row[2] for row in rows]
    results = []
    if sample_branches:
        # Stations beyond the outboard transition and before the end wall.
        gauges = [((x*t/8, y*t/8), radius) for (x,y),radius in gauges
                  for t in [8 + i/8 for i in range(32)]]
    for (x, y), target in gauges:
        origin = [row[3] + scale*(row[0]*x + row[1]*y) for row in rows]
        line = gp_Lin(gp_Pnt(*origin), gp_Dir(*direction))
        ray.Perform(line, 1e-6, 100)
        if not ray.IsDone() or ray.NbPnt() == 0:
            raise ValueError(f"Missing roof at {(x, y)}")
        radii = []
        for hit in range(1,ray.NbPnt()+1):
            if ray.Pnt(hit).Distance(ray.Pnt(1)) > 1e-9:
                raise ValueError(f"Multiple roof elevations at {(x,y)}")
            surface = BRepAdaptor_Surface(ray.Face(hit))
            props = BRepLProp_SLProps(surface, ray.UParameter(hit), ray.VParameter(hit), 2, 1e-10)
            if not props.IsCurvatureDefined():
                raise ValueError(f"Undefined curvature at {(x, y)}")
            radii.append(1 / max(abs(props.MinCurvature()), abs(props.MaxCurvature())))
        radius = max(radii,key=lambda r:abs(r-target))
        results.append(dict(stationMm=[x * scale, y * scale], worldRayOriginMm=origin, worldRayDirection=direction, requestedMm=target,
                            measuredMm=radius, incidentMeasurementsMm=radii,errorMm=abs(radius-target)))
    return dict(stepSha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                scope=("32 outboard midline stations per arm" if sample_branches else "Six canonical midline stations"), toleranceMm=0.000001,
                passed=all(r["errorMm"] <= 0.000001 for r in results), stations=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", type=Path)
    parser.add_argument("--placement", type=Path, help="4x4 rigid transform from the design to the STEP frame")
    parser.add_argument("--sample-branches", action="store_true")
    parser.add_argument("--radii", type=float, nargs=6, metavar="MM",
                        help="Requested radii in station order: -Y,+Y,-X,+X,(-X,+Y),(+X,-Y)")
    args = parser.parse_args()
    report = measure(args.step, json.loads(args.placement.read_text()) if args.placement else None, args.sample_branches, args.radii)
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report["passed"] else 1)
