"""Create a reference L-bracket with an open cubic rim for fillet acceptance."""
import sys
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepBuilderAPI import (BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace,
                                BRepBuilderAPI_MakeWire)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
from OCP.Geom import Geom_BSplineCurve
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.TopAbs import TopAbs_EDGE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from occt_surface_jets import TColgp_Array1OfPnt, TColStd_Array1OfInteger, TColStd_Array1OfReal
from OCP.gp import gp_Pnt, gp_Vec


def make_bracket():
    # The upper rim of this wall runs from (0,0,26) to (46,0,26).
    # Its two interior poles give a shallow asymmetric bow along the long leg.
    poles = TColgp_Array1OfPnt(1, 4)
    for i, (x, y) in enumerate([(0, 0), (12, -2), (34, -1), (46, 0)], 1):
        poles.SetValue(i, gp_Pnt(x, y, 0))
    knots = TColStd_Array1OfReal(1, 2)
    mults = TColStd_Array1OfInteger(1, 2)
    for i in (1, 2):
        knots.SetValue(i, i - 1)
        mults.SetValue(i, 4)
    curve = Geom_BSplineCurve(poles, knots, mults, 3)
    wire = BRepBuilderAPI_MakeWire()
    wire.Add(BRepBuilderAPI_MakeEdge(curve).Edge())
    corners = [(46, 0), (46, 5), (5, 5), (5, 30), (0, 30), (0, 0)]
    for a, b in zip(corners, corners[1:]):
        wire.Add(BRepBuilderAPI_MakeEdge(gp_Pnt(*a, 0), gp_Pnt(*b, 0)).Edge())
    face = BRepBuilderAPI_MakeFace(wire.Wire()).Face()
    solid = BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, 26)).Shape()
    if not BRepCheck_Analyzer(solid).IsValid():
        raise ValueError("Invalid reference bracket")
    return solid


def check_export(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError("Cannot reopen reference STEP")
    shape = reader.OneShape()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    if not solids.More() or not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError("Reference STEP has no valid solid")
    solid = solids.Current()
    solids.Next()
    if solids.More():
        raise ValueError("Expected one bracket solid")
    edges = TopExp_Explorer(solid, TopAbs_EDGE)
    matches = []
    while edges.More():
        edge = TopoDS.Edge(edges.Current())
        curve = BRepAdaptor_Curve(edge)
        a, b = curve.FirstParameter(), curve.LastParameter()
        ends = [curve.Value(a), curve.Value(b)]
        ends.sort(key=lambda point: point.X())
        if (ends[0].Distance(gp_Pnt(0, 0, 26)) < 1e-7
                and ends[1].Distance(gp_Pnt(46, 0, 26)) < 1e-7
                and curve.Value((a + b) / 2).Distance(gp_Pnt(23, -1.125, 26)) < 1e-7
                and not any(edge.IsSame(other) for other in matches)):
            matches.append(edge)
        edges.Next()
    if len(matches) != 1:
        raise ValueError("Expected one shared upper cubic rim")


if __name__ == '__main__':
    writer = STEPControl_Writer()
    if not Interface_Static.SetCVal_s("write.step.schema", "AP242DIS"):
        raise RuntimeError("Cannot select AP242")
    if writer.Transfer(make_bracket(), STEPControl_AsIs) != IFSelect_RetDone:
        raise RuntimeError("STEP transfer failed")
    if writer.Write(str(Path(sys.argv[1]))) != IFSelect_RetDone:
        raise RuntimeError("STEP write failed")
    check_export(Path(sys.argv[1]))
