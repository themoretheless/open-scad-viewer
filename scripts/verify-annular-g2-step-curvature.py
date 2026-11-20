"""Sample STEP annular joins and principal curvatures with OpenCascade."""
import argparse
from collections import defaultdict
from hashlib import sha256
import json
from math import isfinite, sqrt
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_IN, TopAbs_ON, TopAbs_REVERSED
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt2d

from occt_surface_jets import jets, norm


def cast(kind, shape):
    return getattr(TopoDS, kind + '_s', getattr(TopoDS, kind, None))(shape)


def entities(shape, kind):
    cursor = TopExp_Explorer(shape, kind)
    while cursor.More():
        yield cursor.Current()
        cursor.Next()


def surface_jet(face, adaptor, uv):
    position, normal, tensor = jets(adaptor, uv.X(), uv.Y())
    sign = -1 if face.Orientation() == TopAbs_REVERSED else 1
    return position, [sign*n for n in normal], [sign*k for row in tensor for k in row]


def principal_max(tensor):
    trace = tensor[0]+tensor[4]+tensor[8]
    discr = sqrt(max(0., 2*sum(x*x for x in tensor)-trace*trace))
    return (abs(trace)+discr)/2


def gap(a, b):
    return norm([x-y for x,y in zip(a,b)])


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('step', type=Path)
parser.add_argument('report', type=Path)
parser.add_argument('--curvature-limit', type=float, default=10.)
args = parser.parse_args()
step = args.step
assert args.curvature_limit > 0
reader = STEPControl_Reader()
assert reader.ReadFile(str(step)) == IFSelect_RetDone
assert reader.TransferRoots() > 0
shape = reader.OneShape()
assert BRepCheck_Analyzer(shape).IsValid()
faces = [cast('Face', f) for f in entities(shape, TopAbs_FACE)]
assert len(faces) == 32
edges = []
adjacency = defaultdict(list)
for index, face in enumerate(faces):
    for item in entities(face, TopAbs_EDGE):
        edge = cast('Edge', item)
        key = next((i for i, old in enumerate(edges) if old.IsSame(edge)), None)
        if key is None:
            key = len(edges)
            edges.append(edge)
        adjacency[key].append((index, edge))

surfaces = [BRepAdaptor_Surface(f) for f in faces]
thresholds = [1e-7, 1e-7, 1e-6]
report = {'stepSha256': sha256(step.read_bytes()).hexdigest(), 'thresholds': thresholds, 'seams': [],
          'scope': 'Sampled STEP G2 and principal curvature; no continuous bound'}
for key, uses in adjacency.items():
    assert len(uses) == 2 and uses[0][0] != uses[1][0], (key, uses)
    pcurves = [BRepAdaptor_Curve2d(edge, faces[face]) for face, edge in uses]
    lo, hi = pcurves[0].FirstParameter(), pcurves[0].LastParameter()
    assert abs(lo-pcurves[1].FirstParameter()) < 1e-10 and abs(hi-pcurves[1].LastParameter()) < 1e-10
    maxima = [0.,0.,0.]
    for i in range(65):
        t=lo+(hi-lo)*i/64
        a,b = [surface_jet(faces[f],surfaces[f],curve.Value(t)) for (f,_),curve in zip(uses,pcurves)]
        maxima = [max(old,gap(x,y)) for old,x,y in zip(maxima,a,b)]
    report['seams'].append({'edge':key+1,'faces':[f+1 for f,_ in uses],'maxErrors':maxima})
report['sampledSeamMaxima'] = [max(s['maxErrors'][i] for s in report['seams']) for i in range(3)]
report['g2SamplesPassed'] = all(x<=y for x,y in zip(report['sampledSeamMaxima'],thresholds))
report['seamSites'] = len(edges)*65
face_peaks = []
site_count = 0
for index,(face,surface) in enumerate(zip(faces,surfaces),1):
    face_peak = None
    for i in range(65):
        u=surface.FirstUParameter()+(surface.LastUParameter()-surface.FirstUParameter())*i/64
        for j in range(65):
            v=surface.FirstVParameter()+(surface.LastVParameter()-surface.FirstVParameter())*j/64
            uv=gp_Pnt2d(u,v)
            if BRepClass_FaceClassifier(face,uv,1e-8).State() not in (TopAbs_IN,TopAbs_ON):
                continue
            p,_,tensor = surface_jet(face,surface,uv)
            k=principal_max(tensor)
            if not isfinite(k):
                raise ValueError(f'Non-finite curvature on face {index} at {(u,v)}')
            if face_peak is None or k > face_peak['curvaturePerMm']:
                face_peak={'face':index,'uv':[u,v],'positionMm':p,'curvaturePerMm':k}
            site_count += 1
    if face_peak is None:
        raise ValueError(f'No surface samples on face {index}')
    face_peaks.append(face_peak)
peak=max(face_peaks,key=lambda row:row['curvaturePerMm'])
report['facePeaks']=face_peaks
report['facesWithSampledExcess']=[row['face'] for row in face_peaks if row['curvaturePerMm']>args.curvature_limit]
report['surfaceSites']=site_count
report['sampledPeak']=peak
report['curvatureLimitPerMm']=args.curvature_limit
report['curvatureLimitViolated']=peak['curvaturePerMm']>args.curvature_limit
args.report.write_text(json.dumps(report,indent=2)+'\n')
print({k:v for k,v in report.items() if k not in ('seams','facePeaks')})
raise SystemExit(0 if report['g2SamplesPassed'] and not report['curvatureLimitViolated'] else 1)
