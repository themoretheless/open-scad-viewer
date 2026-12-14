"""Generate original CAD comparison inputs. Uses OCP 8.0.1.0. Never launches another CAD package."""
from hashlib import sha256
import json
from math import cos, isclose, pi, radians, sin
from pathlib import Path
import re
import sys
from zipfile import ZIP_DEFLATED, ZipFile

import OCP
from OCP.BRep import BRep_Builder
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakeTorus
from OCP.Geom import Geom_BezierCurve, Geom_CylindricalSurface
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.IGESControl import IGESControl_Controller, IGESControl_Reader, IGESControl_Writer
from OCP.Interface import Interface_Static
from OCP.STEPCAFControl import STEPCAFControl_Reader, STEPCAFControl_Writer
from OCP.STEPControl import STEPControl_Writer, STEPControl_AsIs, STEPControl_Reader
from OCP.StepBasic import StepBasic_Person, StepBasic_Organization
from OCP.TCollection import TCollection_ExtendedString, TCollection_HAsciiString
from OCP.TDF import TDF_Label
from OCP.TDocStd import TDocStd_Document
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE, TopAbs_EDGE
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS_Compound
from OCP.XCAFDoc import XCAFDoc_DocumentTool
from OCP.collections import Sequence_TDF_Label, Array1_gp_Pnt
from OCP.gp import gp_Ax2, gp_Ax3, gp_Circ, gp_Dir, gp_Pln, gp_Pnt, gp_Trsf, gp_Vec


def require(ok, message):
    if not ok:
        raise ValueError(message)


def compound(*parts):
    shape, builder = TopoDS_Compound(), BRep_Builder()
    builder.MakeCompound(shape)
    for part in parts:
        builder.Add(shape, part)
    return shape


def plate(radius, x):
    box = BRepPrimAPI_MakeBox(80, 50, 12).Shape()
    axis = gp_Ax2(gp_Pnt(x, 25, -1), gp_Dir(0, 0, 1))
    tool = BRepPrimAPI_MakeCylinder(axis, radius, 14).Shape()
    return BRepAlgoAPI_Cut(box, tool).Shape()


def torus_section():
    plane = gp_Pln(gp_Ax3(gp_Pnt(), gp_Dir(3, 0, 4), gp_Dir(0, 1, 0)))
    return compound(BRepPrimAPI_MakeTorus(5, 3).Shape(),
                    BRepBuilderAPI_MakeFace(plane, -10, 10, -10, 10).Shape())


def seam(radius=10, gap=0, turn=0):
    # Two independent quarter cylinders meeting at the generator (0,10,z).
    def patch(origin, angle, r, u):
        frame = gp_Ax3(origin, gp_Dir(0, 0, 1), gp_Dir(cos(angle), sin(angle), 0))
        surface = Geom_CylindricalSurface(frame, r)
        return BRepBuilderAPI_MakeFace(surface, u, u + pi/2, 0, 20, 1e-8).Face()
    origin = gp_Pnt(radius * sin(turn), 10 + gap - radius * cos(turn), 0)
    return compound(patch(gp_Pnt(), 0, 10, 0), patch(origin, turn, radius, pi/2))


def elbow():
    def bend(radius, extra):
        entry = gp_Ax2(gp_Pnt(15, -40 - extra, 0), gp_Dir(0, 1, 0))
        exit_axis = gp_Ax2(gp_Pnt(0, 15, 0), gp_Dir(-1, 0, 0))
        left = BRepPrimAPI_MakeCylinder(entry, radius, 40 + extra).Shape()
        arc = BRepPrimAPI_MakeTorus(15, radius, pi/2).Shape()
        right = BRepPrimAPI_MakeCylinder(exit_axis, radius, 30 + extra).Shape()
        return BRepAlgoAPI_Fuse(BRepAlgoAPI_Fuse(left, arc).Shape(), right).Shape()
    return BRepAlgoAPI_Cut(bend(5, 0), bend(4, 1)).Shape()


def profiles():
    edges = []
    for r, z in [(10, 0), (14, 20), (9, 50)]:
        circle = gp_Circ(gp_Ax2(gp_Pnt(0, 0, z), gp_Dir(0, 0, 1)), r)
        edges.append(BRepBuilderAPI_MakeEdge(circle).Edge())
    for sign in (-1, 1):
        poles = Array1_gp_Pnt(1, 3)
        for i, (r, z) in enumerate([(10, 0), (56/3, 25), (9, 50)], 1):
            poles.SetValue(i, gp_Pnt(sign * r, 0, z))
        guide = Geom_BezierCurve(poles)
        require(guide.Value(0.4).Distance(gp_Pnt(sign*14, 0, 20)) < 1e-10, 'M6 guide')
        edges.append(BRepBuilderAPI_MakeEdge(guide).Edge())
    return compound(*edges)


def document():
    doc = TDocStd_Document(TCollection_ExtendedString('BinXCAF'))
    return doc, XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())


def assembly():
    doc, tool = document()
    part = tool.AddShape(plate(5, 20), False)
    root = tool.NewShape()
    for x in (0, 100):
        tr = gp_Trsf()
        tr.SetTranslation(gp_Vec(x, 0, 0))
        tool.AddComponent(root, part, TopLoc_Location(tr))
    tool.UpdateAssemblies()
    return doc


def check_assembly(path):
    doc, tool = document()
    reader = STEPCAFControl_Reader()
    require(reader.ReadFile(str(path)) == IFSelect_RetDone and reader.Transfer(doc), path)
    roots, members = Sequence_TDF_Label(), Sequence_TDF_Label()
    tool.GetFreeShapes(roots)
    require(roots.Length() == 1 and tool.GetComponents_s(roots.Value(1), members), 'M5 root')
    require(members.Length() == 2, 'M5 instances')
    definitions, shifts = [], []
    for i in (1, 2):
        item, label = members.Value(i), TDF_Label()
        require(tool.GetReferredShape_s(item, label), 'M5 reference')
        definitions.append(label)
        shifts.append(tool.GetLocation_s(item).Transformation().TranslationPart().Coord())
    require(definitions[0].IsEqual(definitions[1]), 'M5 duplicated part')
    require(sorted(shifts) == [(0, 0, 0), (100, 0, 0)], 'M5 placement')
    return {'definitions': 1, 'translations_mm': sorted(shifts)}


def parts(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield explorer.Current()
        explorer.Next()


def check_seam(faces, expected):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.TopoDS import TopoDS
    ends = []
    for face in faces:
        surface = BRepAdaptor_Surface(TopoDS.Face(face))
        radius = surface.Cylinder().Radius()
        ends.append([])
        for u in (surface.FirstUParameter(), surface.LastUParameter()):
            p, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
            surface.D1(u, (surface.FirstVParameter() + surface.LastVParameter()) / 2, p, du, dv)
            ends[-1].append((p, du.Crossed(dv), 1/radius))
    distance, angle, jump = min((p.Distance(q), n.Angle(m), abs(a-b))
                                for p, n, a in ends[0] for q, m, b in ends[1])
    for actual, target in zip((distance, angle, jump), expected):
        require(isclose(actual, target, abs_tol=1e-8), (actual, target))
    return dict(gap_mm=distance, normal_angle_rad=angle, curvature_jump_per_mm=jump)


def check_guides(edges):
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.GeomAbs import GeomAbs_Circle
    from OCP.TopoDS import TopoDS
    circles, x_values = [], []
    for edge in edges:
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
        if curve.GetType() == GeomAbs_Circle:
            c = curve.Circle()
            circles.append((c.Location().Z(), c.Radius()))
        else:
            p = curve.Value(0.6 * curve.FirstParameter() + 0.4 * curve.LastParameter())
            require(abs(p.Z()-20) < 1e-8 and abs(p.Y()) < 1e-8, 'M6 guide height')
            x_values.append(p.X())
    require(sorted(circles) == [(0, 10), (20, 14), (50, 9)], 'M6 sections')
    require(len(x_values) == 2 and max(abs(x-y) for x,y in zip(sorted(x_values), [-14,14])) < 1e-8,
            'M6 intersections')
    return {'profile_height_radius_mm': sorted(circles), 'guide_x_at_z20_mm': sorted(x_values)}


def write_step(path, source, schema):
    require(Interface_Static.SetCVal_s('write.step.schema', schema), 'STEP schema')
    if isinstance(source, TDocStd_Document):
        writer = STEPCAFControl_Writer()
        require(writer.Transfer(source, STEPControl_AsIs), path)
    else:
        writer = STEPControl_Writer()
        require(writer.Transfer(source, STEPControl_AsIs) == IFSelect_RetDone, path)
    if schema == 'AP203':
        # Use neutral metadata for this newly generated reference.
        model = writer.Model()
        for i in range(1, model.NbEntities() + 1):
            entity = model.Value(i)
            if isinstance(entity, StepBasic_Person):
                entity.SetId(TCollection_HAsciiString('Reference'))
                entity.SetFirstName(TCollection_HAsciiString('CAD'))
                entity.SetLastName(TCollection_HAsciiString('Reference'))
            elif isinstance(entity, StepBasic_Organization):
                entity.SetId(TCollection_HAsciiString('Reference'))
                entity.SetName(TCollection_HAsciiString('CAD Examples'))
    require(writer.Write(str(path)) == IFSelect_RetDone, path)
    data = path.read_bytes()
    match = re.search(rb"FILE_SCHEMA\s*\(\(\s*'([^']+)'", data)
    if schema == 'AP203':
        require(b"PERSON('Reference','Reference','CAD'" in data, 'STEP neutral author')
    expected = {'AP203': 'CONFIG_CONTROL_DESIGN', 'AP214IS': 'AUTOMOTIVE_DESIGN',
                'AP242DIS': 'AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'}[schema]
    require(match and match[1].decode().startswith(expected), (path, match[1] if match else 'schema missing'))
    return match[1].decode()


def generate(folder):
    folder.mkdir(exist_ok=False, parents=True)
    STEPControl_Writer()  # Initialise the STEP schema registry.
    IGESControl_Controller.Init_s()
    records = []
    def save(name, shape, volume=None, solids=1, faces=None, schema='AP214IS', iges=None, seam_case=None):
        path = folder / (name + ('.igs' if iges is not None else '.step'))
        if iges is not None:
            writer = IGESControl_Writer('MM', iges)
            require(writer.AddShape(shape), path)
            header = writer.Model().GlobalSection()
            header.SetAuthorName(TCollection_HAsciiString('CAD Reference'))
            writer.Model().SetGlobalSection(header)
            require(writer.Write(str(path)), path)
            require(b'13HCAD Reference' in path.read_bytes(), 'IGES neutral author')
            profile, reader = 'IGES mode ' + str(iges), IGESControl_Reader()
        else:
            profile, reader = write_step(path, shape, schema), STEPControl_Reader()
        require(reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots(), path)
        result = reader.OneShape()
        require(not result.IsNull() and BRepCheck_Analyzer(result).IsValid(), path)
        fs = list(parts(result, TopAbs_FACE))
        ns = len(list(parts(result, TopAbs_SOLID)))
        require(ns == solids and (faces is None or len(fs) == faces), (name, ns, len(fs)))
        data = path.read_bytes()
        record = dict(name=path.name, profile=profile, sha256=sha256(data).hexdigest(),
                      bytes=len(data), solids=ns, faces=len(fs), occt_valid=True)
        if volume is not None:
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(result, props, True)
            require(isclose(props.Mass(), volume, rel_tol=1e-8), (name, props.Mass(), volume))
            record.update(analytic_mm3=volume, volume_mm3=props.Mass(), center_mm=props.CentreOfMass().Coord())
            if name.startswith('M1'):
                cut_x = 25 if 'X25' in name else 20
                x = (48000 * 40 - (48000 - volume) * cut_x) / volume
                require(all(isclose(a, b, abs_tol=1e-7) for a, b in zip(record['center_mm'], (x, 25, 6))),
                        'M1 center of mass')
        if name.startswith('M5'):
            record.update(check_assembly(path))
        if name.startswith('M6'):
            record.update(check_guides(list(parts(result, TopAbs_EDGE))))
        if seam_case is not None:
            record.update(check_seam(fs, seam_case))
        records.append(record)

    v8, v10 = 48000-192*pi, 48000-300*pi
    for protocol in ('AP203', 'AP214IS', 'AP242DIS'):
        save('M1-before-' + protocol, plate(4, 20), v8, faces=7, schema=protocol)
    save('M1-after-D10', plate(5, 20), v10, faces=7)
    save('M1-after-D10-X25', plate(5, 25), v10, faces=7)
    save('M1-before-sheets', plate(4, 20), solids=0, faces=7, iges=0)
    save('M1-before-solid', plate(4, 20), v8, faces=7, iges=1)
    save('M2-torus-plane', torus_section(), 90*pi*pi, faces=2)
    save('M3-smooth', seam(), solids=0, faces=2, seam_case=(0, 0, 0))
    save('M3-gap', seam(gap=0.1), solids=0, faces=2, seam_case=(0.1, 0, 0))
    save('M3-angle', seam(turn=radians(3)), solids=0, faces=2, seam_case=(0, radians(3), 0))
    save('M3-curvature', seam(radius=12), solids=0, faces=2, seam_case=(0, 0, 1/60))
    save('M4-elbow', elbow(), 9*pi*(70 + 7.5*pi))
    save('M5-assembly', assembly(), 2*v10, solids=2, faces=14)
    save('M6-sections-guides', profiles(), solids=0, faces=0)
    report = dict(creator='OCCT via OCP ' + OCP.__version__, units='mm', files=records)
    (folder / 'measurements.json').write_text(json.dumps(report, indent=2) + '\n')
    (folder / 'MODELS.md').write_bytes(Path(__file__).with_name('MODELS.md').read_bytes())
    manifest = dict(version=1, sources=[dict(id='transfer-models', origin='self-authored',
                    locator='Original M1-M6 controls via OCCT', localDirectory=str(folder))])
    with folder.with_name(folder.name + '-manifest.json').open('x') as stream:
        json.dump(manifest, stream, indent=2)
    with ZipFile(folder.with_name(folder.name + '.zip'), 'x', ZIP_DEFLATED) as package:
        for path in sorted(folder.iterdir()):
            package.write(path, path.name)
    print(len(records), 'original inputs checked')


if __name__ == '__main__':
    generate(Path(sys.argv[1]).resolve())
