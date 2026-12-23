"""Read the exported assemblies with OCCT XDE, independently of the native kernel."""
import json
import sys
from pathlib import Path

import OCP
from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.Quantity import Quantity_Color, Quantity_TOC_RGB
from OCP.STEPCAFControl import STEPCAFControl_Reader
from OCP.TCollection import TCollection_AsciiString, TCollection_ExtendedString
from OCP.collections import Sequence_TDF_Label
from OCP.TDataStd import TDataStd_Name
from OCP.TDF import TDF_Label, TDF_Tool
from OCP.TDocStd import TDocStd_Document
from OCP.TopAbs import TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.XCAFDoc import XCAFDoc_ColorSurf, XCAFDoc_ColorGen, XCAFDoc_DocumentTool, XCAFDoc_ShapeTool


def label_name(label):
    name = TDataStd_Name()
    return name.Get().ToExtString() if label.FindAttribute(TDataStd_Name.GetID_s(), name) else ''


def entry(label):
    text = TCollection_AsciiString()
    TDF_Tool.Entry_s(label, text)
    return text.ToCString()


def matrix(location):
    move = location.Transformation()
    return [[round(move.Value(row, column), 9) + 0.0 for column in range(1, 5)] for row in range(1, 4)]


def measure(shape):
    mass, box, faces = GProp_GProps(), Bnd_Box(), 0
    BRepGProp.VolumeProperties_s(shape, mass)
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    walk = TopExp_Explorer(shape, TopAbs_FACE)
    while walk.More():
        faces += 1
        walk.Next()
    if not faces:
        return dict(faces=0)
    return dict(valid=BRepCheck_Analyzer(shape).IsValid(), volume_mm3=round(mass.Mass(), 6), faces=faces,
                box_mm=[round(value, 6) + 0.0 for corner in (box.CornerMin(), box.CornerMax()) for value in corner.Coord()])


def read(path):
    document = TDocStd_Document(TCollection_ExtendedString('step'))
    reader = STEPCAFControl_Reader()
    reader.SetNameMode(True)
    reader.SetColorMode(True)
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.Transfer(document):
        raise SystemExit(f'OCCT refused {path}')
    tool = XCAFDoc_DocumentTool.ShapeTool_s(document.Main())
    colours = XCAFDoc_DocumentTool.ColorTool_s(document.Main())
    roots, rows, definitions = Sequence_TDF_Label(), [], set()
    tool.GetFreeShapes(roots)

    def colour(label, shape):
        value = Quantity_Color()
        for kind in (XCAFDoc_ColorSurf, XCAFDoc_ColorGen):
            if colours.GetInstanceColor(shape, kind, value) or colours.GetColor_s(label, kind, value):
                return [round(channel, 4) for channel in value.Values(Quantity_TOC_RGB)]

    def visit(label, parent, world):
        target = TDF_Label()
        reference = XCAFDoc_ShapeTool.GetReferredShape_s(label, target)
        definition = target if reference else label
        local = XCAFDoc_ShapeTool.GetLocation_s(label) if reference else TopLoc_Location()
        world = world.Multiplied(local)
        row = dict(name=label_name(label), definition=label_name(definition), parent=parent, frame=matrix(local))
        rows.append(row)
        children = Sequence_TDF_Label()
        XCAFDoc_ShapeTool.GetComponents_s(definition, children)
        if children.Length():
            index = len(rows) - 1
            for i in range(1, children.Length() + 1):
                visit(children.Value(i), index, world)
        else:
            shape = XCAFDoc_ShapeTool.GetShape_s(definition).Located(world)
            row.update(measure(shape), colour=colour(label, shape))
            if row['faces']:
                definitions.add(entry(definition))

    for i in range(1, roots.Length() + 1):
        visit(roots.Value(i), None, TopLoc_Location())
    return dict(roots=roots.Length(), definitions=len(definitions), nodes=rows)


folder = Path(__file__).resolve().parent
report = dict(reader='OCCT via OCP ' + OCP.__version__,
              files={path.name: read(path) for path in sorted(folder.glob('*.step'))})
(folder / 'report.json').write_text(json.dumps(report, indent=1, ensure_ascii=False) + '\n')
for name, scene in report['files'].items():
    print(name, scene['roots'], 'root', scene['definitions'], 'definitions')
    for row in scene['nodes']:
        print('  ', {key: value for key, value in row.items()})
