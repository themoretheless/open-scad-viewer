"""Measure STEP exports from both input paths of the primitive history browser test."""
import json
import math
import sys
from pathlib import Path

from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt

def near(value, expected, tolerance):
    assert abs(value - expected) <= tolerance, (value, expected, tolerance)

def measure(path, index):
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    assert solids.More() and BRepCheck_Analyzer(shape).IsValid()
    solids.Next()
    assert not solids.More()
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    spans = [b-a for a,b in zip(box.CornerMin().Coord(), box.CornerMax().Coord())]
    for value, expected in zip(spans, (30,30,10) if index == 7 else (20,20,20)):
        near(value, expected, 1e-5)
    mass = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, mass, 1e-9)
    volumes = [8000, 4000, 2000*math.pi, 20*175*math.pi/3,
               20*51*math.pi, 2000*math.pi/3, 4000*math.pi/3, 500*math.pi**2]
    near(mass.Mass(), volumes[index], volumes[index]*1e-6)
    result = dict(file=path.name, spansMm=spans, volumeMm3=mass.Mass())
    if index in (4,7):
        vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(0,0,10 if index == 4 else 0)).Vertex()
        probe = BRepExtrema_DistShapeShape(vertex, shape)
        assert probe.IsDone()
        near(probe.Value(), 7 if index == 4 else 5, 1e-6)
        result['boreRadiusMm'] = probe.Value()
    return result

if __name__ == '__main__':
    directory = Path(sys.argv[1])
    cases = [measure(directory/f'primitive-{i}-{method}.step',i)
             for i in range(8) for method in ('mouse','keyboard')]
    print(json.dumps(dict(cases=cases),indent=2))
