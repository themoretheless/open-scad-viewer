"""Integrate the trimmed left G2 turn into the qualification solid."""
import hashlib
import io
import json
import sys
from pathlib import Path

from OCP.BOPAlgo import BOPAlgo_Splitter
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.STEPControl import STEPControl_Reader, STEPControl_Writer, STEPControl_AsIs
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE, TopAbs_IN
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt, gp_Dir, gp_Lin


def read(path):
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    return reader.OneShape()


def members(shape, kind):
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield it.Current()
        it.Next()


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-10)
    return props.Mass()


def chord(shape, x, y):
    hit = IntCurvesFace_ShapeIntersector()
    hit.Load(shape, 1e-8)
    hit.Perform(gp_Lin(gp_Pnt(x,y,0), gp_Dir(0,0,1)), -1., 2.)
    assert hit.IsDone() and hit.NbPnt() == 2
    lo, hi = sorted(hit.WParameter(i) for i in (1,2))
    assert hi > lo and BRepClass3d_SolidClassifier(shape,gp_Pnt(x,y,(lo+hi)/2),1e-8).State() == TopAbs_IN
    return hi-lo


def main(directory):
    source = read(directory/'exterior-runout-solid.step')
    turn = read(directory/'left-g2-trimmed-shell.step')
    split = BOPAlgo_Splitter()
    split.SetNonDestructive(True)
    split.AddArgument(source)
    split.AddTool(turn)
    split.Perform()
    assert not split.HasErrors() and not split.HasWarnings()
    pieces = list(members(split.Shape(), TopAbs_SOLID))
    assert len(pieces)==2 and all(BRepCheck_Analyzer(s).IsValid() for s in pieces)
    probe = gp_Pnt(.35,.4,.1)
    kept, = [s for s in pieces if BRepClass3d_SolidClassifier(s,probe,1e-8).State()==TopAbs_IN]
    volumes = sorted(volume(s) for s in pieces)
    assert min(volumes)>0 and abs(sum(volumes)-volume(source)) < 1e-8
    file = directory/'left-g2-turn-solid.step'
    writer = STEPControl_Writer()
    assert writer.Transfer(kept,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(file))==IFSelect_RetDone
    result, = members(read(file), TopAbs_SOLID)
    assert BRepCheck_Analyzer(result).IsValid()
    faces = len(list(members(result,TopAbs_FACE)))
    assert faces==11 and abs(volume(result)-volume(kept))<1e-8
    gauges=[]
    for x,y in [(.05,.5),(.35,.4)]:
        gauges.append(dict(xMm=x,yMm=y,originalMm=chord(source,x,y),retainedMm=chord(result,x,y)))
    assert gauges[0]['retainedMm'] < gauges[0]['originalMm']-1e-4
    assert abs(gauges[1]['retainedMm']-.25)<1e-7
    report=dict(stepSha256=hashlib.sha256(file.read_bytes()).hexdigest(),faces=faces,
                sourceVolumeMm3=volume(source),splitVolumesMm3=volumes,stepVolumeMm3=volume(result),
                verticalMaterialChords=gauges)
    file.with_suffix('.metrics.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report))


if __name__=='__main__':
    main(Path(sys.argv[1]))
