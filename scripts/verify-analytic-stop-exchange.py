"""Rebuild certified planar corner stops on their shared STEP edges and reimport."""
import argparse
from fractions import Fraction
import json
import runpy
from math import dist, cos, sin, pi
from pathlib import Path
import subprocess
import sys
import tempfile

from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Wire
from OCP.TopoDS import TopoDS_Edge
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
from OCP.BRepTools import BRepTools_ReShape, BRepTools_WireExplorer
from OCP.GeomAbs import GeomAbs_Plane
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader, STEPControl_Writer, STEPControl_AsIs
from OCP.TopAbs import TopAbs_FACE, TopAbs_WIRE, TopAbs_VERTEX, TopAbs_FORWARD
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt, gp_Pln, gp_Vec, gp_Dir, gp_Ax3


def read(path):
    reader=STEPControl_Reader()
    if reader.ReadFile(str(path))!=IFSelect_RetDone or reader.TransferRoots()!=1:
        raise ValueError('Expected one STEP root')
    return reader.OneShape()


def shapes(shape, kind, cast):
    it=TopExp_Explorer(shape,kind)
    while it.More():
        yield cast(it.Current())
        it.Next()


def face_at(shape, corners, tol):
    matches=[]
    for face in shapes(shape,TopAbs_FACE,TopoDS.Face):
        pts=[BRep_Tool.Pnt_s(v).Coord() for v in shapes(face,TopAbs_VERTEX,TopoDS.Vertex)]
        if pts and all(any(dist(p,c)<=tol for c in corners) for p in pts) and all(
                any(dist(c,p)<=tol for p in pts) for c in corners):
            matches.append(face)
    if len(matches)!=1:
        raise ValueError('Stop corner vertices do not identify exactly one face')
    return matches[0]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('snapshot',type=Path)
    parser.add_argument('step',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--rust-writer',type=Path,
                        help='Use the native writer with the input exchange model JSON in place of the source STEP')
    args=parser.parse_args()
    doc=json.loads(args.snapshot.read_text())
    tol=doc['retainedModel']['toleranceMm']
    body=None if args.rust_writer else read(args.step)
    frames=[0]*len(doc['replacements'])
    for attempt in range(16):
        report=exchange(args,doc,tol,body,frames)
        bad=[i for i,r in enumerate(report['reimportedStops'])
             if any(r[k]!='BRepCheck_NoError' for k in ('selfIntersection','closure','orientation'))]
        uv=runpy.run_path(str(Path(__file__).with_name('inspect-planar-stop-wire.py')))['inspect'](
            args.snapshot,args.output,all_pairs=True)
        report['lineRimPairsChecked']=len(uv)
        report['uvCrossings']=[r for r in uv if any(x['interior'] for x in r['intersections'])]
        failed_faces={r['face'] for r in report['uvCrossings']}
        ids=doc['retainedModel']['topologyIds']['faces']
        bad=sorted(set(bad)|{i for i,pair in enumerate(doc['replacements']) if ids.index(pair['stopId']) in failed_faces})
        report['topologyPassed']=report['passed']
        report['passed']=report['passed'] and not bad
        args.output.with_suffix('.audit.json').write_text(json.dumps(report,indent=2)+'\n')
        if report['passed']:
            print(f"{len(frames)} reimported analytic stops")
            return
        if not bad:
            break
        for i in bad:
            frames[i]+=1
    raise ValueError('Analytic stop exchange failed independent shape validation')


def exchange(args,doc,tol,body,frames):
    edit=BRepTools_ReShape()
    targets=[]
    for pair,frame in zip(doc['replacements'],frames,strict=True):
        net=[[[Fraction(x) for x in p] for p in row] for row in pair['stop']]
        a,b,p=net[0][0],net[-1][0],net[0][1]
        left=[x-z for x,z in zip(a,p)]
        right=[y-z for y,z in zip(b,p)]
        normal=[left[(k+1)%3]*right[(k+2)%3]-left[(k+2)%3]*right[(k+1)%3] for k in range(3)]
        if not any(normal) or not all(row[1]==p and sum(n*(x-z) for n,x,z in zip(normal,row[0],p))==0 for row in net):
            raise ValueError('Source stop lacks exact planarity')
        corners=[list(map(float,v)) for v in (a,b,p)]
        targets.append(corners)
        if args.rust_writer:
            continue
        original=face_at(body,corners,tol)
        face=TopoDS.Face(original.Oriented(TopAbs_FORWARD))
        wire,=shapes(face,TopAbs_WIRE,TopoDS.Wire)
        it=BRepTools_WireExplorer(wire,face)
        builder=BRepBuilderAPI_MakeWire()
        count=0
        while it.More():
            edge=it.Current()
            if not BRep_Tool.Degenerated_s(edge):
                builder.Add(edge)
                count+=1
            it.Next()
        if count!=3 or not builder.IsDone():
            raise ValueError('Planar trim requires three existing regular edges')
        axis=gp_Dir(*map(float,normal))
        x=gp_Dir(*map(float,left))
        y=axis.Crossed(x)
        angle=frame*pi/16
        direction=gp_Dir(*(cos(angle)*a+sin(angle)*b for a,b in zip(x.Coord(),y.Coord())))
        plane=gp_Pln(gp_Ax3(gp_Pnt(*corners[2]),axis,direction))
        new=BRepBuilderAPI_MakeFace(plane,builder.Wire(),True)
        if not new.IsDone():
            raise ValueError('Analytic stop trimming failed')
        edit.Replace(face,new.Face())
    if args.rust_writer:
        with tempfile.TemporaryDirectory(dir=args.output.parent) as directory:
            root=Path(directory)
            angles={p['stopId']:index*pi/16 for p,index in zip(doc['replacements'],frames,strict=True)}
            (root/'frames.json').write_text(json.dumps(angles))
            subprocess.run([args.rust_writer.resolve(),args.step,root/'frames.json',root/'native.step'],check=True)
            (root/'native.step').replace(args.output)
    else:
        result=edit.Apply(body)
        writer=STEPControl_Writer()
        if writer.Transfer(result,STEPControl_AsIs)!=IFSelect_RetDone or writer.Write(str(args.output))!=IFSelect_RetDone:
            raise ValueError('STEP exchange failed')
    imported=read(args.output)
    stop_checks=[]
    for pair,corners in zip(doc['replacements'],targets,strict=True):
        face=face_at(imported,corners,tol)
        if BRepAdaptor_Surface(face).GetType()!=GeomAbs_Plane:
            raise ValueError('Reimported carrier is not an analytic plane')
        wire,=shapes(face,TopAbs_WIRE,TopoDS.Wire)
        check=BRepCheck_Wire(wire)
        stop_checks.append(dict(faceId=pair['stopId'],analyticPlane=True,
                                selfIntersection=check.SelfIntersect(face,TopoDS_Edge(),TopoDS_Edge()).name,
                                closure=check.Closed2d(face).name,orientation=check.Orientation(face).name))
    run=subprocess.run([sys.executable,Path(__file__).with_name('verify-sewn-corner-step.py'),args.output,str(len(targets))],capture_output=True,text=True)
    report=json.loads(run.stdout)
    report['reimportedStops']=stop_checks
    report['planeFrameIndices']=list(frames)
    return report

if __name__=='__main__':
    main()
