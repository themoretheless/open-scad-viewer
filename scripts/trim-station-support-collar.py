"""Split both source faces along the UV carriers of the finite-width contact rails."""
from pathlib import Path
import json
import runpy
import sys
import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepFeat import BRepFeat_SplitShape
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepLib import BRepLib
from OCP.Geom2d import Geom2d_Line,Geom2d_TrimmedCurve
from OCP.TopAbs import TopAbs_EDGE,TopAbs_FACE
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt2d,gp_Dir2d


def main(path, sew_fitted=False, contact=None):
    h=runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
    g=h['model'];faces=list(g['members'](g['read'](path),TopAbs_FACE))
    if contact:
        import hashlib
        report=json.loads(contact.with_suffix('.whole-rail-jets.json').read_text())
        assert hashlib.sha256(path.read_bytes()).hexdigest()==report['sourceSha256']
        assert hashlib.sha256(contact.read_bytes()).hexdigest()==report['surfaceSha256']
        charts=report['charts']
        data={key:[chart[field] for chart in charts] for key,field in
              [('faces','face'),('railUvStarts','center'),('railUvDirections','delta')]}
    else:
        data=json.loads(path.with_suffix('.support-9-40.metrics.json').read_text())
    rows=[]
    retained=[]
    for index,center,delta in zip(data['faces'],data['railUvStarts'],data['railUvDirections']):
        face=TopoDS.Face(faces[index-1]);surf=BRep_Tool.Surface_s(face)
        line=Geom2d_Line(gp_Pnt2d(*center),gp_Dir2d(*delta))
        def clip(extent):
            curve=Geom2d_TrimmedCurve(line,-extent,extent)
            edge=BRepBuilderAPI_MakeEdge(curve,surf).Edge()
            assert BRepLib.BuildCurve3d_s(edge,1e-9)
            op=BRepAlgoAPI_Common(edge,face);assert op.IsDone()
            return edge,list(g['members'](op.Shape(),TopAbs_EDGE))
        edge,overlap=clip(np.linalg.norm(delta)/2)
        covered=sum(h['length'](e) for e in overlap)
        assert abs(covered-h['length'](edge))<1e-7
        # Clip within the support's natural UV domain to avoid extrapolation.
        limits=surf.Bounds();center=np.array(center);unit=np.array(delta)/np.linalg.norm(delta)
        ends=[sorted(((lo-c)/v,(hi-c)/v)) for c,v,lo,hi in zip(center,unit,limits[::2],limits[1::2]) if abs(v)>1e-15]
        interval=max(z[0] for z in ends),min(z[1] for z in ends)
        carrier=BRepBuilderAPI_MakeEdge(Geom2d_TrimmedCurve(line,*interval),surf).Edge()
        assert BRepLib.BuildCurve3d_s(carrier,1e-9)
        op=BRepAlgoAPI_Common(carrier,face);assert op.IsDone()
        split=BRepFeat_SplitShape(face)
        for e in g['members'](op.Shape(),TopAbs_EDGE):split.Add(TopoDS.Edge(e),face)
        split.Build();assert split.IsDone()
        parts=list(g['members'](split.Shape(),TopAbs_FACE))
        if sew_fitted:
            from OCP.TopAbs import TopAbs_VERTEX
            def extent(part):
                xs=[BRep_Tool.Pnt_s(TopoDS.Vertex(v)).X() for v in g['members'](part,TopAbs_VERTEX)]
                return min(xs) if index==9 else -max(xs)
            assert len(parts)==2
            if contact:
                from OCP.BRepClass import BRepClass_FaceClassifier
                from OCP.TopAbs import TopAbs_IN
                side=data['faces'].index(index)
                probe=center+(2*side-1)*1e-3*np.array(charts[side]['step'])
                kept,=[part for part in parts if BRepClass_FaceClassifier(
                    TopoDS.Face(part),gp_Pnt2d(*probe),1e-9).State()==TopAbs_IN]
                retained.append(kept)
            else:
                retained.append(min(parts,key=extent))
        rows.append(dict(face=index,contactLengthMm=h['length'](edge),overlapMm=covered,splitFaces=len(parts),valid=all(BRepCheck_Analyzer(f).IsValid() for f in parts)))
    print(rows)
    trim_report=contact.with_suffix('.trim.json') if contact else path.with_suffix('.support-9-40.trim.json')
    trim_report.write_text(json.dumps(rows,indent=2)+'\n')

    if sew_fitted:
        from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace,BRepBuilderAPI_Sewing
        from OCP.TopAbs import TopAbs_SHELL
        from OCP.STEPControl import STEPControl_Writer,STEPControl_AsIs
        from OCP.IFSelect import IFSelect_RetDone
        from OCP.TopExp import TopExp
        build=runpy.run_path(str(Path(__file__).with_name('verify-double-cut-transition-shell.py')))
        surface=json.loads((contact or path.with_suffix('.support-9-40-fitted.surface.json')).read_text())
        sewing=BRepBuilderAPI_Sewing(1e-7)
        for face in [*retained,BRepBuilderAPI_MakeFace(build['bezier'](surface),1e-7).Face()]:
            sewing.Add(face)
        sewing.Perform()
        shell,=g['members'](sewing.SewedShape(),TopAbs_SHELL)
        assert len(list(g['members'](shell,TopAbs_FACE)))==3 and BRepCheck_Analyzer(shell).IsValid()
        target=contact.with_suffix('.sewn.step') if contact else path.with_suffix('.support-9-40-sewn.step')
        writer=STEPControl_Writer()
        assert writer.Transfer(shell,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(target))==IFSelect_RetDone
        recovered,=g['members'](g['read'](target),TopAbs_SHELL)
        incidence=h['EdgeFaces']()
        TopExp.MapShapesAndAncestors_s(recovered,TopAbs_EDGE,TopAbs_FACE,incidence)
        shared=[h['length'](incidence.FindKey(i)) for i in range(1,incidence.Extent()+1) if incidence.FindFromIndex(i).Size()==2]
        assert len(shared)==2 and BRepCheck_Analyzer(recovered).IsValid()
        print('Shared STEP edge lengths',shared)

if __name__=='__main__':
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('path',type=Path)
    parser.add_argument('--sew-fitted',action='store_true')
    parser.add_argument('--contact',type=Path)
    args=parser.parse_args()
    main(args.path,args.sew_fitted,args.contact)
