"""Compare the validation properties of our STEP files with what OpenCascade reads and measures.

`cargo test -p cad-step --test validation_properties_step` with STEP_VALIDATION_OUTPUT=<dir>
writes <part>-<unit>.step and a <part>-<unit>-wrong.step whose stated volume is 1 % too large.
The first must agree with the shape that OpenCascade builds, the second must not.

    python scripts/verify-step-validation-properties.py <dir>
"""
import json
import sys
from pathlib import Path

import OCP
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPCAFControl import STEPCAFControl_Reader
from OCP.TCollection import TCollection_ExtendedString
from OCP.TDocStd import TDocStd_Document
from OCP.XCAFDoc import XCAFDoc_Area, XCAFDoc_Centroid, XCAFDoc_DocumentTool, XCAFDoc_ShapeTool, XCAFDoc_Volume

try:
    from OCP.collections import Sequence_TDF_Label as Labels
except ImportError:
    from OCP.TDF import TDF_LabelSequence as Labels

RELATIVE = 1e-6
UNITS = {'mm': 1.0, 'm': 1000.0, 'inch': 25.4}
# From release 8 on the reader gives volume and area in millimetres, before in the unit of the file.
CONVERTED = int(OCP.__version__.split('.')[0]) >= 8


def attribute(label, kind):
    found = kind()
    return found if label.FindAttribute(kind.GetID_s(), found) else None


def read(path):
    document = TDocStd_Document(TCollection_ExtendedString('XmlXCAF'))
    reader = STEPCAFControl_Reader()
    reader.SetPropsMode(True)
    assert reader.ReadFile(str(path)) == IFSelect_RetDone, f'{path.name} was not read'
    assert reader.Transfer(document), f'{path.name} was not transferred'
    labels = Labels()
    XCAFDoc_DocumentTool.ShapeTool_s(document.Main()).GetFreeShapes(labels)
    assert labels.Length() == 1, f'{path.name} has {labels.Length()} products'
    label = labels.Value(1)
    volume, area, centroid = (attribute(label, kind) for kind in (XCAFDoc_Volume, XCAFDoc_Area, XCAFDoc_Centroid))
    assert volume and area and centroid, f'{path.name} has no volume, area or centroid for OpenCascade'
    shape = XCAFDoc_ShapeTool.GetShape_s(label)
    solid, skin = GProp_GProps(), GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, solid, 1e-9)
    BRepGProp.SurfaceProperties_s(shape, skin, 1e-9)
    point, own = centroid.Get(), solid.CentreOfMass()
    return dict(
        stated=dict(volume=volume.Get(), area=area.Get(), centroid=[point.X(), point.Y(), point.Z()]),
        measured=dict(volume=solid.Mass(), area=skin.Mass(), centroid=[own.X(), own.Y(), own.Z()]),
    )


def differences(row, unit):
    # The reader always converts the point to millimetres.
    unit = 1.0 if CONVERTED else unit
    stated, measured = row['stated'], row['measured']
    size = measured['area'] ** 0.5
    checks = dict(
        volume=abs(stated['volume'] * unit ** 3 / measured['volume'] - 1),
        area=abs(stated['area'] * unit ** 2 / measured['area'] - 1),
        centroid=max(abs(a - b) for a, b in zip(stated['centroid'], measured['centroid'])) / size,
    )
    return [name for name, error in checks.items() if error > RELATIVE]


folder = Path(sys.argv[1])
rows, failures = [], []
for path in sorted(folder.glob('*.step')):
    name = path.stem.removesuffix('-wrong')
    row = read(path)
    row.update(file=path.name, differences=differences(row, UNITS[name.rsplit('-', 1)[1]]))
    rows.append(row)
    if row['differences'] != (['volume'] if path.stem.endswith('-wrong') else []):
        failures.append(row)
(folder / 'validation-properties-occt.json').write_text(json.dumps(rows, indent=2) + '\n')
assert rows, 'no files'
print(json.dumps(failures or f'{len(rows)} files as expected', indent=2))
sys.exit(1 if failures else 0)
