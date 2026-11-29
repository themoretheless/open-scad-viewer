"""Trim the two side panels of the G2 turn against the source tetrahedron."""
import json
import runpy
import sys
from pathlib import Path
from OCP.BRep import BRep_Tool
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_Sewing
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepFeat import BRepFeat_SplitShape
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader, STEPControl_Writer, STEPControl_AsIs
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX, TopAbs_SHELL
from OCP.TopExp import TopExp, TopExp_Explorer
from OCP.TopoDS import TopoDS

base = runpy.run_path(str(Path(__file__).with_name('verify-double-cut-transition-shell.py')))


def members(shape, kind, cast):
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield cast(it.Current())
        it.Next()


def vertices(shape):
    return [BRep_Tool.Pnt_s(v) for v in members(shape, TopAbs_VERTEX, TopoDS.Vertex)]


def inspect(shape):
    shell, = members(shape, TopAbs_SHELL, TopoDS.Shell)
    assert BRepCheck_Analyzer(shell).IsValid()
    assert len(list(members(shell, TopAbs_FACE, TopoDS.Face))) == 3
    edges = base['EdgeFaceMap']()
    TopExp.MapShapesAndAncestors_s(shell, TopAbs_EDGE, TopAbs_FACE, edges)
    incidence = sorted(edges.FindFromIndex(i).Size() for i in range(1, edges.Extent()+1))
    assert incidence == [1]*8 + [2]*2


def main(directory):
    opposite, = [f for f in base['other_source_faces'](directory/'double-cut.step', None)
                 if max(p.X() for p in vertices(f)) > .9]
    def face(name):
        data = json.loads((directory/(name+'.surface.json')).read_text())
        return BRepBuilderAPI_MakeFace(base['bezier'](data), 1e-7).Face()
    sew = BRepBuilderAPI_Sewing(1e-7)
    sew.Add(face('left-g2-turn'))
    for side in range(2):
        panel = face(f'left-g2-side-{side}')
        cut = BRepAlgoAPI_Section(panel, opposite, False)
        cut.ComputePCurveOn1(True)
        cut.Approximation(True)
        cut.Build()
        assert cut.IsDone()
        edge, = members(cut.Shape(), TopAbs_EDGE, TopoDS.Edge)
        split = BRepFeat_SplitShape(panel)
        split.Add(edge, panel)
        split.Build()
        assert split.IsDone()
        parts = list(members(split.Shape(), TopAbs_FACE, TopoDS.Face))
        assert len(parts) == 2
        # Material lies on the x+y+z-x²/4 <= 1 side of the original face.
        inside, = [f for f in parts if all(p.X()+p.Y()+p.Z()-p.X()**2/4 < 1+1e-7
                                           for p in vertices(f))]
        sew.Add(inside)
    sew.Perform()
    shell = sew.SewedShape()
    inspect(shell)
    file = directory/'left-g2-trimmed-shell.step'
    writer = STEPControl_Writer()
    assert writer.Transfer(shell, STEPControl_AsIs) == IFSelect_RetDone
    assert writer.Write(str(file)) == IFSelect_RetDone
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(file)) == IFSelect_RetDone and reader.TransferRoots() == 1
    inspect(reader.OneShape())


if __name__ == '__main__':
    main(Path(sys.argv[1]))
