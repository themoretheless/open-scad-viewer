"""Ask OpenCascade for the dimensions that our STEP files state.

`cargo test -p cad-step --test retained_pmi` with STEP_DIMENSION_OUTPUT=<dir> writes the files.

    python scripts/verify-step-dimensions.py <dir>
"""
import sys
from pathlib import Path

from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPCAFControl import STEPCAFControl_Reader
from OCP.TCollection import TCollection_ExtendedString
from OCP.TDocStd import TDocStd_Document
from OCP.XCAFDoc import XCAFDoc_Dimension, XCAFDoc_DocumentTool

try:
    from OCP.collections import Sequence_TDF_Label as Labels
except ImportError:
    from OCP.TDF import TDF_LabelSequence as Labels

# Nominal value, lower and upper deviation, faces on the two ends.
EXPECTED = {
    'distance.step': (26.0, 0.1, 0.25, (1, 1)),
    'diameter.step': (12.0, 0.1, 0.05, (1, 0)),
}


def dimension(path):
    document = TDocStd_Document(TCollection_ExtendedString('XmlXCAF'))
    reader = STEPCAFControl_Reader()
    reader.SetGDTMode(True)
    assert reader.ReadFile(str(path)) == IFSelect_RetDone, f'{path.name} was not read'
    assert reader.Transfer(document), f'{path.name} was not transferred'
    tool = XCAFDoc_DocumentTool.DimTolTool_s(document.Main())
    labels = Labels()
    tool.GetDimensionLabels(labels)
    assert labels.Length() == 1, f'{path.name} has {labels.Length()} dimensions for OpenCascade'
    label = labels.Value(1)
    assert label.IsAttribute(XCAFDoc_Dimension.GetID_s()), f'{path.name} has an empty dimension'
    # Set gives the attribute that is there; a copy from FindAttribute knows no label.
    size = XCAFDoc_Dimension.Set_s(label).GetObject()
    first, second = Labels(), Labels()
    tool.GetRefShapeLabel_s(label, first, second)
    # Releases of OpenCascade differ in the sign of the lower deviation.
    return size.GetValue(), abs(size.GetLowerTolValue()), size.GetUpperTolValue(), (first.Length(), second.Length())


for name, expected in EXPECTED.items():
    found = dimension(Path(sys.argv[1]) / name)
    print(name, found)
    near = all(abs(a - b) <= 1e-9 for a, b in zip(found[:3], expected[:3]))
    assert near and found[3] == expected[3], f'{name}: expected {expected}'
