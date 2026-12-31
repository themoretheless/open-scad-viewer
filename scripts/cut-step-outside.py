"""Cut a box out of the parts that the kernel has changed, in OpenCascade.

Every <case>-changed.step beside a <case>-changed.cut.json, written by
`cargo test -p cad-step --test outside_parts_step` with STEP_CORPUS_OUTPUT=<dir>,
becomes <case>-returned-AP203.step, -AP214.step and -AP242.step in the second folder.
<name>.measured.txt holds the volume and the number of faces as OpenCascade sees them.
"""
import json
import sys
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt

SCHEMAS = {'AP203': 'AP203', 'AP214': 'AP214IS', 'AP242': 'AP242DIS'}


def count(shape, kind):
    found, explorer = 0, TopExp_Explorer(shape, kind)
    while explorer.More():
        found += 1
        explorer.Next()
    return found


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-9)
    return props.Mass()


source, target = Path(sys.argv[1]), Path(sys.argv[2])
target.mkdir(parents=True, exist_ok=True)
STEPControl_Writer()  # Fills the registry of schemas.
written = 0
for cut_path in sorted(source.glob('*-changed.cut.json')):
    name = cut_path.name.removesuffix('-changed.cut.json')
    reader = STEPControl_Reader()
    if reader.ReadFile(str(source / f'{name}-changed.step')) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise SystemExit(f'{name}: OpenCascade did not read the changed part')
    part = reader.OneShape()
    low, high = json.loads(cut_path.read_text())
    operation = BRepAlgoAPI_Cut(part, BRepPrimAPI_MakeBox(gp_Pnt(*low), gp_Pnt(*high)).Shape())
    shape = operation.Shape()
    before, after = volume(part), volume(shape)
    if not operation.IsDone() or not BRepCheck_Analyzer(shape).IsValid() \
            or count(shape, TopAbs_SOLID) != 1 or not 0 < after < before * (1 - 1e-4):
        raise SystemExit(f'{name}: the cut gave {after} mm3 of {before} mm3')
    solid = TopExp_Explorer(shape, TopAbs_SOLID).Current()
    for protocol, schema in SCHEMAS.items():
        if not Interface_Static.SetCVal_s('write.step.schema', schema):
            raise SystemExit(f'Unknown schema {schema}')
        writer = STEPControl_Writer()
        if writer.Transfer(solid, STEPControl_AsIs) != IFSelect_RetDone:
            raise SystemExit(f'{name}: no transfer to {protocol}')
        path = target / f'{name}-returned-{protocol}'
        if writer.Write(f'{path}.step') != IFSelect_RetDone:
            raise SystemExit(f'{name}: {protocol} was not written')
        Path(f'{path}.measured.txt').write_text(f'{after!r} {count(solid, TopAbs_FACE)}\n')
        written += 1
    print(f'{name}: {before} -> {after} mm3, {count(solid, TopAbs_FACE)} faces')
assert written == 9, f'{written} files instead of 9'
