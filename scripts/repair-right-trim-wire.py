"""Remove the collapsed trim loop of the right-transition qualification fixture."""
import json
from pathlib import Path
import runpy
import sys

from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeSolid, BRepBuilderAPI_Sewing
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepLib import BRepLib
from OCP.BRepTools import BRepTools_ReShape
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Writer, STEPControl_AsIs
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID, TopAbs_VERTEX, TopAbs_WIRE
from OCP.TopoDS import TopoDS

helpers = runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
model = helpers['model']
members, length = model['members'], helpers['length']


def repair(source):
    faces = list(members(source, TopAbs_FACE))
    reshape = BRepTools_ReShape()
    collapsed, = [f for f in faces if all(length(e)<1e-8 for e in members(f,TopAbs_EDGE))]
    reshape.Remove(collapsed)
    removed_edges = []
    redundant = []
    for f in faces:
        for w in members(f,TopAbs_WIRE):
            edges = list(members(w,TopAbs_EDGE))
            remaining = []
            for e in edges:
                if length(e)>=1e-8:
                    remaining.append(e)
                    continue
                vertices=list(members(e,TopAbs_VERTEX))
                assert len(vertices)==2 and vertices[0].IsSame(vertices[1])
                if not any(e.IsSame(old) for old in removed_edges):
                    reshape.Remove(e)
                    removed_edges.append(e)
            if len(remaining)==2 and remaining[0].IsSame(remaining[1]) and remaining[0].Orientation()!=remaining[1].Orientation():
                redundant.append(w)
    assert len(redundant)==1 and len(removed_edges)==2
    reshape.Remove(redundant[0])
    sewing=BRepBuilderAPI_Sewing(1e-7)
    for face in members(reshape.Apply(source),TopAbs_FACE):
        sewing.Add(face)
    sewing.Perform()
    assert sewing.NbFreeEdges()==0 and sewing.NbMultipleEdges()==0
    shell,=members(sewing.SewedShape(),TopAbs_SHELL)
    solid=BRepBuilderAPI_MakeSolid(TopoDS.Shell(shell)).Solid()
    assert BRepLib.OrientClosedSolid_s(solid) and BRepCheck_Analyzer(solid).IsValid()
    return solid


if __name__=='__main__':
    directory=Path(sys.argv[1])
    solid=repair(model['read'](directory/'right-extended-trial-solid.step'))
    metrics=[]
    for stage in ['before-export','first-import','second-import']:
        if stage!='before-export':
            path=directory/('right-trim-'+stage+'.step')
            writer=STEPControl_Writer()
            assert writer.Transfer(solid,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(path))==IFSelect_RetDone
            solid,=members(model['read'](path),TopAbs_SOLID)
        assert BRepCheck_Analyzer(solid).IsValid()
        metrics.append(dict(stage=stage,faces=len(list(members(solid,TopAbs_FACE))),volumeMm3=model['volume'](solid),
                            chordMm=model['chord'](solid,.35,.4)))
    print(metrics)
    (directory/'right-trim-history.json').write_text(json.dumps(metrics,indent=2)+'\n')
