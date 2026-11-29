"""Sew the qualified right connectors and measure their remaining trim boundary."""
import json
import runpy
import sys
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_Sewing
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Writer, STEPControl_AsIs
from OCP.TopAbs import TopAbs_FACE, TopAbs_EDGE, TopAbs_SHELL
from OCP.TopExp import TopExp

helpers = runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
model = helpers['model']
length = helpers['length']
bezier = runpy.run_path(str(Path(__file__).with_name('verify-double-cut-transition-shell.py')))['bezier']


def main(directory):
    body = model['read'](directory/'left-g2-turn-solid.step')
    sew = BRepBuilderAPI_Sewing(1e-7)
    for name in ['right-g2-turn', 'right-g2-side-0-expanded', 'right-g2-side-1',
                 'right-tangent-0', 'right-tangent-1']:
        surface = json.loads((directory/(name+'.surface.json')).read_text())
        sew.Add(BRepBuilderAPI_MakeFace(bezier(surface), 1e-7).Face())
    sew.Perform()
    assert sew.NbMultipleEdges()==0 and sew.NbFreeEdges()==12
    path = directory/'right-tangent-shell.step'
    writer = STEPControl_Writer()
    assert writer.Transfer(sew.SewedShape(),STEPControl_AsIs)==IFSelect_RetDone
    assert writer.Write(str(path))==IFSelect_RetDone
    shell, = model['members'](model['read'](path), TopAbs_SHELL)
    assert BRepCheck_Analyzer(shell).IsValid()
    assert len(list(model['members'](shell, TopAbs_FACE)))==5
    incidence = helpers['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(shell, TopAbs_EDGE, TopAbs_FACE, incidence)
    boundary = []
    for i in range(1,incidence.Extent()+1):
        if incidence.FindFromIndex(i).Size()==2:
            continue
        assert incidence.FindFromIndex(i).Size()==1
        edge = incidence.FindKey(i)
        total = length(edge)
        matches = []
        for j,face in enumerate(model['members'](body,TopAbs_FACE)):
            common = BRepAlgoAPI_Common(edge,face)
            assert common.IsDone()
            overlap = length(common.Shape())
            if overlap>1e-7:
                matches.append(dict(face=j,overlapMm=overlap))
        boundary.append(dict(edge=i,lengthMm=total,contacts=matches,
                             fullContact=any(abs(r['overlapMm']-total)<1e-7 for r in matches)))
    assert len(boundary)==12 and incidence.Extent()==16
    report=dict(faces=5,sharedEdges=4,boundary=boundary)
    (directory/'right-tangent-shell-contacts.json').write_text(json.dumps(report,indent=2)+'\n')
    print('Full contacts:',[r['edge'] for r in boundary if r['fullContact']])


if __name__=='__main__':
    main(Path(sys.argv[1]))
