"""Independent sharp-stop closure control for the three-sector annular fixture."""
import json
import math
import sys
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeWire,
    BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeSolid, BRepBuilderAPI_Sewing)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepLib import BRepLib
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.GProp import GProp_GProps
from OCP.GeomAPI import GeomAPI
from OCP.STEPControl import STEPControl_Reader, STEPControl_Writer, STEPControl_AsIs
from OCP.IFSelect import IFSelect_RetDone
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Ax2, gp_Dir, gp_Pln, gp_Pnt
from occt_surface_jets import surface, curve


def one(shape, kind):
    it = TopExp_Explorer(shape, kind)
    assert it.More()
    result = it.Current()
    it.Next()
    assert not it.More()
    return result


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, True)
    return props.Mass()


def check(path):
    model = json.loads(path.read_text())
    assert len(model['faces']) == 15
    sewing = BRepBuilderAPI_Sewing(model['toleranceMm'])
    plane = gp_Pln(gp_Pnt(0,0,0), gp_Dir(0,0,1))
    for f in model['faces']:
        geom = surface(f['surface'])
        wire = BRepBuilderAPI_MakeWire()
        for coedge in model['loops'][f['outer']]['coedges']:
            uv = GeomAPI.To2d_s(curve(coedge['pcurve']), plane)
            wire.Add(BRepBuilderAPI_MakeEdge(uv,geom).Edge())
        face = BRepBuilderAPI_MakeFace(geom,wire.Wire(),True).Face()
        assert BRepLib.BuildCurves3d_s(face,1e-10)
        sewing.Add(face)
    angles = []
    for indices,side in [([0,2,3,4,1],3),([10,12,13,14,11],1)]:
        wire = BRepBuilderAPI_MakeWire()
        for fi in indices:
            f=model['faces'][fi]
            co=model['loops'][f['outer']]['coedges'][side]
            edge=BRepBuilderAPI_MakeEdge(curve(model['edges'][co['edge']]['curve'])).Edge()
            wire.Add(edge)
            assert wire.IsDone()
        cap=BRepBuilderAPI_MakeFace(wire.Wire(),True)
        assert cap.IsDone()
        sewing.Add(cap.Face())
        p=model['edges'][co['edge']]['curve']['controlPoints'][0]
        angles.append(math.atan2(p[1],p[0]))
    sewing.Perform()
    assert sewing.NbFreeEdges()==0 and sewing.NbMultipleEdges()==0, (sewing.NbFreeEdges(),sewing.NbMultipleEdges(),sewing.NbDegeneratedShapes())
    shell=TopoDS.Shell(one(sewing.SewedShape(),TopAbs_SHELL))
    sector=BRepBuilderAPI_MakeSolid(shell).Solid()
    assert BRepLib.OrientClosedSolid_s(sector) and BRepCheck_Analyzer(sector).IsValid()
    sweep=abs(angles[1]-angles[0])
    assert abs(sweep-1.4)<1e-10
    start=max(angles)
    axis=gp_Ax2(gp_Pnt(0,0,0),gp_Dir(0,0,1),gp_Dir(math.cos(start),math.sin(start),0))
    rest=BRepPrimAPI_MakeCylinder(axis,20.,6.,2*math.pi-sweep).Shape()
    bore=BRepPrimAPI_MakeCylinder(5.,6.).Shape()
    rest=BRepAlgoAPI_Cut(rest,bore).Shape()
    op=BRepAlgoAPI_Fuse(sector,rest)
    assert op.IsDone()
    solid=TopoDS.Solid(one(op.Shape(),TopAbs_SOLID))
    assert BRepCheck_Analyzer(solid).IsValid() and BRep_Tool.IsClosed_s(one(solid,TopAbs_SHELL))
    vol=volume(solid)
    full=math.pi*(20**2-5**2)*6
    assert 0<full-vol<1.4*20*1.25**2
    assert abs(vol-volume(sector)-volume(rest))<1e-4
    step=path.with_suffix('.sharp-stop.step')
    writer=STEPControl_Writer()
    assert writer.Transfer(solid,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(step))==IFSelect_RetDone
    reader=STEPControl_Reader()
    assert reader.ReadFile(str(step))==IFSelect_RetDone and reader.TransferRoots()==1
    reread=one(reader.OneShape(),TopAbs_SOLID)
    assert BRepCheck_Analyzer(reread).IsValid() and BRep_Tool.IsClosed_s(one(reread,TopAbs_SHELL))
    assert abs(volume(reread)-vol)<1e-4
    return dict(occtValid=True, solids=1, closedShells=1, volumeMm3=vol,
                reimportVolumeMm3=volume(reread), removedVolumeMm3=full-vol,
                termination='planar shoulders; G2 at stops unqualified')


for arg in sys.argv[1:]:
    path=Path(arg)
    result=check(path)
    path.with_suffix('.sharp-stop.report').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(result))
