"""Sew the saved eight-edge fan into its source bipyramid with planar strip stops."""
import gzip
import json
import math
from pathlib import Path
from OCP.BRep import BRep_Tool
from OCP.BRepBuilderAPI import (BRepBuilderAPI_MakeEdge as Edge, BRepBuilderAPI_MakeFace as Face,
    BRepBuilderAPI_MakeSolid, BRepBuilderAPI_MakeWire as Wire, BRepBuilderAPI_Sewing)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepLib import BRepLib
from OCP.GeomAPI import GeomAPI
from OCP.TopAbs import TopAbs_SHELL
from OCP.gp import gp_Pnt,gp_Pln,gp_Dir
from occt_surface_jets import surface,curve,dot
import runpy

common=runpy.run_path(str(Path(__file__).with_name('check-annular-sector-closure-occt.py')))
folder=Path(__file__).resolve().parents[1]/'docs/qualification/cad-eight-edge-curvature-2026-11-19'
tol=1e-7


def geom(net):
    m,n=len(net),len(net[0])
    return surface(dict(controlPoints=net, weights=[[1]*n for _ in net],degreeU=m-1,degreeV=n-1,
                        knotsU=[0]*m+[1]*m,knotsV=[0]*n+[1]*n))


def polynomial(points):
    n=len(points)
    return curve(dict(controlPoints=points,weights=[1]*n,degree=n-1,knots=[0]*n+[1]*n))


def sub(a,b):return [x-y for x,y in zip(a,b)]


def wire_face(edges,support=None):
    w=Wire()
    for edge in edges:
        w.Add(edge)
        assert w.IsDone()
    maker=Face(support,w.Wire(),True) if support else Face(w.Wire(),True)
    assert maker.IsDone()
    face=maker.Face()
    assert BRepLib.BuildCurves3d_s(face)
    assert BRepCheck_Analyzer(face).IsValid()
    return face


def line(a,b):return Edge(gp_Pnt(*a),gp_Pnt(*b)).Edge()


def main():
    if not __debug__:raise RuntimeError("assertions required")
    with gzip.open(folder/'control-nets.json.gz') as f:d=json.load(f)
    with gzip.open(folder/'outer-supports.json.gz') as f:r=json.load(f)
    sewing=BRepBuilderAPI_Sewing(tol)
    for i,original in enumerate(d['original']):
        sewing.Add(Face(geom(d['replacement'].get(str(i),original)),0.,1.,0.,1.,tol).Face())
    rails=[]
    apex=r[1]['surface'][0][0]
    for i in range(0,16,2):
        net=r[i]['surface']
        sewing.Add(Face(geom(net),0.,1.,0.,1.,tol).Face())
        ends=[row[-1] for row in net]
        axis=sub(net[0][-1],net[0][0])
        offset=dot(sub(ends[0],apex),axis)/dot(axis,axis)
        tip=[a+offset*b for a,b in zip(apex,axis)]
        # Parametrize the planar shoulder from the end section to the source edge.
        cap=geom([[p,tip] for p in ends])
        sewing.Add(Face(cap,0.,1.,0.,1.,tol).Face())
        for row in [net[0],net[-1]]:rails.append((row[0],row[-1],tip))
    xy=gp_Pln(gp_Pnt(),gp_Dir(0,0,1))
    for i in range(1,16,2):
        item=r[i];net=item['surface'];support=geom(net)
        corners=[net[1][0],net[0][1]]
        a,b=[sub(c,apex) for c in corners]
        aa,ab,bb=dot(a,a),dot(a,b),dot(b,b)
        def uv(p):
            ap,bp=dot(a,sub(p,apex)),dot(b,sub(p,apex))
            return [(bb*ap-ab*bp)/(aa*bb-ab*ab),(aa*bp-ab*ap)/(aa*bb-ab*ab)]
        def endpoint_chain(p):
            matches=[entry for entry in rails if math.dist(entry[0],p)<tol]
            assert len(matches)==1
            _,far,tip=matches[0]
            t=uv(tip)
            assert min(abs(x) for x in t)<tol
            return [uv(far),t,[1.,0.] if abs(t[1])<tol else [0.,1.]]
        pc=item['uv']
        assert item['knots']==[0]*len(pc)+[1]*len(pc)
        chain=[pc[-1]]+endpoint_chain(item['curve'][-1])+endpoint_chain(item['curve'][0])[::-1]+[pc[0]]
        edges=[Edge(GeomAPI.To2d_s(polynomial(points),xy),support).Edge()
               for points in [pc]+[[p,q] for p,q in zip(chain,chain[1:])]]
        sewing.Add(wire_face(edges,support))
        bottom=[0.,0.,-10.]
        sewing.Add(wire_face([line(bottom,corners[0]),line(*corners),line(corners[1],bottom)]))
    sewing.Perform()
    assert sewing.NbFreeEdges()==0 and sewing.NbMultipleEdges()==0,(sewing.NbFreeEdges(),sewing.NbMultipleEdges())
    from OCP.TopoDS import TopoDS
    shell=TopoDS.Shell(common['one'](sewing.SewedShape(),TopAbs_SHELL))
    assert BRep_Tool.IsClosed_s(shell)
    solid=BRepBuilderAPI_MakeSolid(shell).Solid()
    oriented=BRepLib.OrientClosedSolid_s(solid)
    audit=BRepCheck_Analyzer(solid)
    assert oriented and audit.IsValid(),oriented
    vol=common['volume'](solid)
    original=8*100*math.sin(math.pi/4)*10/3
    assert 0<vol<original
    print(f"closed shell; volume {vol} mm^3; removed {original-vol} mm^3")
    return solid


if __name__=='__main__':
    import tempfile
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Writer,STEPControl_Reader,STEPControl_AsIs
    from OCP.TopAbs import TopAbs_SOLID
    solid=main()
    with tempfile.TemporaryDirectory() as tmp:
        step=Path(tmp)/'eight-edge.step'
        writer=STEPControl_Writer()
        assert writer.Transfer(solid,STEPControl_AsIs)==IFSelect_RetDone
        assert writer.Write(str(step))==IFSelect_RetDone
        reader=STEPControl_Reader()
        assert reader.ReadFile(str(step))==IFSelect_RetDone and reader.TransferRoots()==1
        imported=common['one'](reader.OneShape(),TopAbs_SOLID)
        assert BRep_Tool.IsClosed_s(common['one'](imported,TopAbs_SHELL))
        assert BRepCheck_Analyzer(imported).IsValid()
        error=abs(common['volume'](solid)-common['volume'](imported))
        assert error<1e-4,error
        (folder/'eight-edge.step.gz').write_bytes(gzip.compress(step.read_bytes(),mtime=0))
        inspect=runpy.run_path(str(Path(__file__).with_name('verify-step-self-intersections-occt.py')))['inspect_shape']
        report=inspect(imported)
        print(report,flush=True)
        (folder/'eight-edge-step-check.json').write_text(json.dumps(dict(
            closedSolids=1,volumeMm3=common['volume'](imported),volumeChangeMm3=error,
            termination='planar shoulders; sharp stops',selfIntersectionCheck=report),indent=2)+'\n')
        assert report['noInterferencesFound'],report

