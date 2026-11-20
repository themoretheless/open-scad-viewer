"""Independently measure a native STEP export from the cyclic corner fixture."""
import argparse
import hashlib
import json
import runpy
from pathlib import Path

from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE
from OCP.TopExp import TopExp_Explorer


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('step', type=Path)
    parser.add_argument('arms', type=int, choices=(5, 6, 8))
    args = parser.parse_args()
    reader = STEPControl_Reader()
    if reader.ReadFile(str(args.step)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError('Expected one independently readable STEP root')
    shape = reader.OneShape()
    scripts = Path(__file__).parent
    topology = runpy.run_path(str(scripts / 'verify-cad-mixed-dimensions-occt.py'))['topology']
    check_intersections = runpy.run_path(str(scripts / 'verify-step-self-intersections-occt.py'))['inspect_shape']
    shell = topology(shape)
    faces = set()
    explorer = TopExp_Explorer(shape, TopAbs_FACE)
    while explorer.More():
        faces.add(explorer.Current())
        explorer.Next()
    properties = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, properties, True)
    intersections = check_intersections(shape)
    passed = (shell['passed'] and shell['shells'] == 1 and len(faces) == 6 * args.arms
              and properties.Mass() > 0 and intersections['noInterferencesFound'])
    print(json.dumps(dict(passed=passed, arms=args.arms, topology=shell, faces=len(faces),
                          volumeMm3=properties.Mass(), numericalIntersections=intersections,
                          stepSha256=hashlib.sha256(args.step.read_bytes()).hexdigest()), indent=2))
    return 0 if passed else 1


if __name__ == '__main__':
    raise SystemExit(main())
