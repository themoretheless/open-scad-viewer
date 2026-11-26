"""Sew the three measured transition panels and round-trip their open shell through STEP."""
import json
import sys
from pathlib import Path

from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_Sewing
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.Geom import Geom_BezierSurface
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.collections import Array2_gp_Pnt
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL
from OCP.TopExp import TopExp, TopExp_Explorer
from OCP.collections import IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as EdgeFaceMap
from OCP.Geom2d import Geom2d_BezierCurve
from OCP.BRep import BRep_Tool
from OCP.TopoDS import TopoDS, TopoDS_Vertex
from OCP.TopAbs import TopAbs_VERTEX
from OCP.BRepLib import BRepLib
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeWire
from OCP.collections import Array1_gp_Pnt2d
from OCP.gp import gp_Pnt2d, gp_Pnt


def bezier(surface):
    nu, nv = surface['degreeU'] + 1, surface['degreeV'] + 1
    points = Array2_gp_Pnt(1, nu, 1, nv)
    for key, count in [('knotsU', nu), ('knotsV', nv)]:
        knots = surface[key]
        assert knots == [knots[0]] * count + [knots[-1]] * count and knots[0] < knots[-1]
    assert all(w == 1 for row in surface['weights'] for w in row)
    for u, row in enumerate(surface['controlPoints'], 1):
        for v, xyz in enumerate(row, 1):
            points.SetValue(u, v, gp_Pnt(*xyz))
    return Geom_BezierSurface(points)


def trimmed_support(data, side, definition, left=None, right=None):
    pair = definition['shell']['pairs'][6]
    support = bezier(pair['edge']['uses'][side]['surface'])
    proof = data['sourceRailProofs'][side]
    assert proof['sourceUse'] == pair['uses'][side] and proof['retainedRegionQualified']
    wire = BRepBuilderAPI_MakeWire()
    curves = proof['retainedPcurves']
    assert len(curves) == 9
    paths = []
    for curve in curves:
        controls = curve['controlPoints']
        count = curve['degree'] + 1
        knots = curve['knots']
        assert len(controls) == count and curve['weights'] == [1.] * count
        assert knots == [knots[0]] * count + [knots[-1]] * count and knots[0] < knots[-1]
        paths.append(controls)
    if left:
        contact = left['sourceContacts'][side]
        assert contact['sourceUse'] == proof['sourceUse'] and contact['g2WithinTolerance']
        trace = contact['trace']['controlPoints']
        if side == 0:
            assert max(abs(a-b) for a,b in zip(paths[5][-1],trace[0])) < 1e-12
            paths = paths[:6] + [trace, [trace[-1], paths[0][0]]]
        else:
            assert max(abs(a-b) for a,b in zip(paths[2][0],trace[0])) < 1e-12
            paths = [trace[::-1]] + paths[2:8] + [[paths[7][-1], trace[-1]]]
    if right:
        trace = right['sourceContacts'][side]['trace']['controlPoints']
        # Restrict the quintic at the unique crossing of the triangular chart.
        sums = [sum(p) for p in trace]
        assert sums[0] < 1 < sums[-1] and all(a < b for a,b in zip(sums,sums[1:]))
        lo, hi = 0., 1.
        for _ in range(55):
            t = (lo + hi)/2
            level = trace
            prefix = [trace[0]]
            while len(level) > 1:
                level = [[a+(b-a)*t for a,b in zip(p,q)] for p,q in zip(level,level[1:])]
                prefix.append(level[0])
            if sum(prefix[-1]) < 1:
                lo = t
            else:
                hi = t
        if side == 0:
            paths = [[paths[0][0],prefix[-1]],prefix[::-1]] + paths[3:]
        else:
            paths = paths[:4] + [prefix,[prefix[-1],paths[-1][0]],paths[-1]]
    for controls in paths:
        poles = Array1_gp_Pnt2d(1, len(controls))
        for index, uv in enumerate(controls, 1):
            poles.SetValue(index, gp_Pnt2d(*uv))
        edge = BRepBuilderAPI_MakeEdge(Geom2d_BezierCurve(poles), support).Edge()
        assert BRepLib.BuildCurve3d_s(edge, 1e-8)
        wire.Add(edge)
        assert wire.IsDone()
    face = BRepBuilderAPI_MakeFace(support, wire.Wire(), True).Face()
    assert BRepCheck_Analyzer(face).IsValid()
    return face


def exterior_face(left):
    section = bezier(left['surface']).VIso(1.)
    start, end = section.StartPoint(), section.EndPoint()
    assert max(abs(p.X()) for p in (start,end)) < 1e-12
    wire = BRepBuilderAPI_MakeWire()
    wire.Add(BRepBuilderAPI_MakeEdge(section).Edge())
    points = [end, gp_Pnt(0,0,1), gp_Pnt(0,1,0), start]
    for a,b in zip(points,points[1:]):
        wire.Add(BRepBuilderAPI_MakeEdge(a,b).Edge())
    face = BRepBuilderAPI_MakeFace(wire.Wire(), True).Face()
    assert BRepCheck_Analyzer(face).IsValid()
    return face


def other_source_faces(source_step, left):
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(source_step)) == IFSelect_RetDone and reader.TransferRoots() == 1
    faces = TopExp_Explorer(reader.OneShape(), TopAbs_FACE)
    retained = []
    while faces.More():
        face = TopoDS.Face(faces.Current())
        vertices = TopExp_Explorer(face, TopAbs_VERTEX)
        points = []
        while vertices.More():
            points.append(BRep_Tool.Pnt_s(TopoDS.Vertex(vertices.Current())))
            vertices.Next()
        if all(any(p.Distance(w) < 1e-7 for p in points)
               for w in (gp_Pnt(0, 1, 0), gp_Pnt(0, 0, 1))):
            retained.append(exterior_face(left) if left and all(abs(p.X()) < 1e-7 for p in points) else face)
        faces.Next()
    assert len(retained) == 2
    return retained


def inspect_end_loops(mapping, ends):
    loops = []
    for end in ends:
        vertices = []
        incident = []
        owners = []
        for i in range(1, mapping.Extent()+1):
            faces = mapping.FindFromIndex(i)
            if faces.Size() != 1:
                continue
            edge = TopoDS.Edge(mapping.FindKey(i))
            a, b = TopoDS_Vertex(), TopoDS_Vertex()
            TopExp.Vertices_s(edge, a, b)
            if any(abs(BRep_Tool.Pnt_s(v).X()-end['endXmm']) > 1e-7 for v in (a,b)):
                continue
            assert not a.IsSame(b)
            for vertex in (a,b):
                index = next((k for k,v in enumerate(vertices) if v.IsSame(vertex)), None)
                if index is None:
                    vertices.append(vertex)
                    incident.append(1)
                else:
                    incident[index] += 1
            owner = TopoDS.Face(faces.First())
            assert not any(owner.IsSame(prior) for prior in owners)
            owners.append(owner)
        assert incident == [2,2,2] and len(owners) == 3
        degrees = sorted((BRep_Tool.Surface_s(f).UDegree(), BRep_Tool.Surface_s(f).VDegree()) for f in owners)
        assert degrees == [(2,2),(2,2),(5,3)]
        loops.append(dict(stationMm=end['endXmm'], boundaryEdges=3, supportDegrees=degrees))
    return loops


def inspect(shape, trimmed, full, ends):
    shells = TopExp_Explorer(shape, TopAbs_SHELL)
    assert shells.More()
    shell = shells.Current()
    shells.Next()
    assert not shells.More() and BRepCheck_Analyzer(shell).IsValid()
    mapping = EdgeFaceMap()
    TopExp.MapShapesAndAncestors_s(shell, TopAbs_EDGE, TopAbs_FACE, mapping)
    counts = [mapping.FindFromIndex(i).Size() for i in range(1, mapping.Extent()+1)]
    assert sorted(counts) == ([1]*3 + [2]*18 if full and len(ends)==1 else [1]*6 + [2]*15 if full else [1]*10 + [2]*10 if trimmed else [1]*8 + [2]*2)
    faces = TopExp_Explorer(shell, TopAbs_FACE)
    n = 0
    while faces.More():
        n += 1
        faces.Next()
    assert n == (8 if full and len(ends)==1 else 7 if full else 5 if trimmed else 3)
    return dict(endLoops=inspect_end_loops(mapping, ends) if full else [], faces=n, sharedEdges=counts.count(2), freeEdges=counts.count(1))


def main(source, destination, fixture=None, source_step=None, left_path=None):
    data = json.loads(source.read_text())
    left = json.loads(left_path.read_text()) if left_path else None
    ends = data["endPanels"][1:] if left else data["endPanels"]
    sewing = BRepBuilderAPI_Sewing(1e-7)
    for surface in [data['surface'], *(p['surface'] for p in data['endPanels'])]:
        sewing.Add(BRepBuilderAPI_MakeFace(bezier(surface), 1e-7).Face())
    if left:
        assert source_step and fixture
        sewing.Add(BRepBuilderAPI_MakeFace(bezier(left["surface"]), 1e-7).Face())
    if fixture:
        definition = json.loads(fixture.read_text())
        for side in range(2):
            sewing.Add(trimmed_support(data, side, definition, left))
    if source_step:
        assert fixture
        for face in other_source_faces(source_step, left):
            sewing.Add(face)
    sewing.Perform()
    shell = sewing.SewedShape()
    before = inspect(shell, bool(fixture), bool(source_step), ends)
    writer = STEPControl_Writer()
    assert writer.Transfer(shell, STEPControl_AsIs) == IFSelect_RetDone
    assert writer.Write(str(destination)) == IFSelect_RetDone
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(destination)) == IFSelect_RetDone and reader.TransferRoots() == 1
    after = inspect(reader.OneShape(), bool(fixture), bool(source_step), ends)
    assert before == after
    print(json.dumps(after))


if __name__ == '__main__':
    main(*map(Path, sys.argv[1:]))
