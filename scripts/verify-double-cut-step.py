import sys, json, math, hashlib
from pathlib import Path
from OCP.STEPControl import STEPControl_Reader
from OCP.IFSelect import IFSelect_RetDone
from OCP.TopExp import TopExp_Explorer
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopoDS import TopoDS
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
path=Path(sys.argv[1])
r=STEPControl_Reader()
assert r.ReadFile(str(path))==IFSelect_RetDone and r.TransferRoots()==1
shape=r.OneShape()
def unique(kind):
    found=[]
    it=TopExp_Explorer(shape,kind)
    while it.More():
        s=it.Current()
        if not any(s.IsSame(o) for o in found):
            found.append(s)
        it.Next()
    return found
counts=[len(unique(k)) for k in [TopAbs_SOLID,TopAbs_FACE,TopAbs_EDGE,TopAbs_VERTEX]]
assert counts==[1,4,8,6],counts
assert BRepCheck_Analyzer(shape).IsValid()
g=GProp_GProps()
BRepGProp.VolumeProperties_s(shape,g)
assert abs(g.Mass()-1/6)<1e-7,g.Mass()
interior=[]
for edge in unique(TopAbs_EDGE):
    c=BRepAdaptor_Curve(TopoDS.Edge(edge))
    a,b=c.FirstParameter(),c.LastParameter()
    xyz=[c.Value(t).Coord() for t in (a,b)]
    if all(1e-5<p[0]<1-1e-5 for p in xyz):
        interior.append((xyz,c.Value((a+b)/2).Coord(),TopoDS.Edge(edge)))
assert len(interior)==1, interior
xyz,mid,edge=interior[0]
x=sorted(p[0] for p in xyz)
roots=[math.sqrt(1/8),math.sqrt(1/2)]
dx=min(max(abs(a-b) for a,b in zip(x,sorted(v))) for v in (roots,[1-r for r in roots]))
assert dx<=1e-7, (x,dx)
from OCP.BRepAdaptor import BRepAdaptor_Surface, BRepAdaptor_Curve2d
from OCP.gp import gp_Pnt, gp_Vec

faces=[]
for candidate in unique(TopAbs_FACE):
    it=TopExp_Explorer(candidate,TopAbs_EDGE)
    while it.More():
        if it.Current().IsSame(edge):
            faces.append(TopoDS.Face(candidate))
            break
        it.Next()
assert len(faces)==2
stations=[]
for fraction in (0., .5, 1.):
    normals=[]
    physical=[]
    for face in faces:
        pc=BRepAdaptor_Curve2d(edge,face)
        t=pc.FirstParameter()+fraction*(pc.LastParameter()-pc.FirstParameter())
        uv=pc.Value(t)
        point,du,dv=gp_Pnt(),gp_Vec(),gp_Vec()
        BRepAdaptor_Surface(face).D1(uv.X(),uv.Y(),point,du,dv)
        physical.append(point)
        normals.append(du.Crossed(dv).Normalized())
    assert physical[0].Distance(physical[1])<1e-7
    angle=math.acos(min(1.,abs(normals[0].Dot(normals[1]))))
    assert abs(angle-math.pi/2)<1e-7
    stations.append(dict(pointMm=physical[0].Coord(),normalPlaneAngleRad=angle,
                         minimumNormalTurnPathMmAt10PerMm=angle/10))
print(json.dumps(dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(),valid=True,solids=1,faces=4,edges=8,vertices=6,volumeMm3=g.Mass(),middleEdgeEndpointsMm=xyz,middleEdgeMidpointMm=mid,rootXErrorMm=dx,sourceContactStations=stations),indent=2))
