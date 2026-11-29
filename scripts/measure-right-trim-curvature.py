"""Locate principal-curvature violations in the retained STEP extension faces."""
import hashlib
import json
from pathlib import Path
import runpy
import sys

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.GeomAbs import GeomAbs_BSplineSurface
from OCP.TopAbs import TopAbs_FACE, TopAbs_IN
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt2d

model = runpy.run_path(str(Path(__file__).with_name('verify-double-cut-left-turn-solid.py')))


def measure(path):
    shape = model['read'](path)
    rows = []
    for index, item in enumerate(model['members'](shape, TopAbs_FACE), 1):
        face = TopoDS.Face(item)
        surface = BRepAdaptor_Surface(face)
        if surface.GetType()!=GeomAbs_BSplineSurface or (surface.UDegree(),surface.VDegree())!=(8,3):
            continue
        peak = None
        count = above = undefined = 0
        classifier = BRepClass_FaceClassifier()
        for i in range(64):
            u = surface.FirstUParameter()+(i+.5)*(surface.LastUParameter()-surface.FirstUParameter())/64
            for j in range(64):
                v = surface.FirstVParameter()+(j+.5)*(surface.LastVParameter()-surface.FirstVParameter())/64
                classifier.Perform(face,gp_Pnt2d(u,v),1e-9)
                if classifier.State()!=TopAbs_IN:
                    continue
                props = BRepLProp_SLProps(surface,u,v,2,1e-12)
                count += 1
                if not props.IsCurvatureDefined():
                    undefined += 1
                    continue
                curvature=max(abs(props.MinCurvature()),abs(props.MaxCurvature()))
                above += curvature>10
                if peak is None or curvature>peak['absolutePerMm']:
                    peak=dict(absolutePerMm=curvature,uv=[u,v],pointMm=surface.Value(u,v).Coord())
        assert count and peak
        rows.append(dict(face=index,interiorSamples=count,undefined=undefined,aboveLimit=above,peakSample=peak))
    assert len(rows)==2
    return dict(inputSha256=hashlib.sha256(path.read_bytes()).hexdigest(),gridPerFace=[64,64],faces=rows)


if __name__=='__main__':
    path=Path(sys.argv[1])
    report=measure(path)
    path.with_suffix('.extension-curvature.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report))
