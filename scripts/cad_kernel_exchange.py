"""Independent B-rep exchange checks. Requires cadquery-ocp and exact source models."""
import tempfile
from pathlib import Path

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.IGESControl import IGESControl_Reader
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt


def bodies(shape, kind):
    walker = TopExp_Explorer(shape, kind)
    while walker.More():
        yield walker.Current()
        walker.Next()


def read(file):
    reader = IGESControl_Reader() if file.suffix == '.igs' else STEPControl_Reader()
    if reader.ReadFile(str(file)) != IFSelect_RetDone or reader.TransferRoots() <= 0:
        raise AssertionError(f'{file.name} failed to transfer any root')
    shape = reader.OneShape()
    if shape.IsNull() or not BRepCheck_Analyzer(shape).IsValid():
        raise AssertionError(f'OCCT rejected topology in {file.name}')
    return shape


def measurements(shape):
    result = []
    for solid in bodies(shape, TopAbs_SOLID):
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(solid, props, 1e-11)
        center = props.CentreOfMass()
        result.append((center.X(), center.Y(), center.Z(), props.Mass()))
    return sorted(result)


def compare(check, path, positions, face_count, prefix):
    shape = read(path)
    measured = measurements(shape)
    faces = len(list(bodies(shape, TopAbs_FACE)))
    if faces != face_count or len(measured) != len(positions):
        raise AssertionError(f'{path.name} OCCT found {faces} faces and {len(measured)} solids')
    for (x, y, z, volume), (expected, centroid) in zip(measured, positions):
        check(prefix + 'VolumeMm3', abs(volume - expected), 2e-7)
        check(prefix + 'CentroidMm', gp_Pnt(x, y, z).Distance(gp_Pnt(*centroid)), 2e-8)
    return shape


def exported_solids(request, check):
    options = dict(maxCells=100000)
    box = request('brep_make_box', min=[-25.4, 10, 20], max=[25.4, 12, 24])['model']
    translations = [0., 76.2]
    placements = [dict(definition=0, transform=[
        [1, 0, 0, x], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1],
    ]) for x in translations]
    expected = [(50.8 * 2 * 4, [x, 11, 22]) for x in translations]
    with tempfile.TemporaryDirectory(prefix='cad-exchange-') as folder:
        step_units = ['mm', 'cm', 'm', 'in']
        for unit in step_units + ['ft', 'mi', 'km', 'mil', 'um', 'uin']:
            for fmt, ext in [('step', 'stp'), ('iges', 'igs')]:
                if fmt == 'step' and unit not in step_units:
                    continue
                path = Path(folder) / f'{unit}.{ext}'
                file = request('brep_exchange_export', **options, format=fmt, model=box,
                               units=unit, sharePoints=(fmt == 'step'))
                path.write_text(file['text'], encoding='ascii')
                compare(check, path, expected[:1], 6, fmt)
            if unit not in step_units:
                continue
            file = request('brep_export_step_assembly', definitions=[box],
                           occurrences=placements, units=unit, **options)
            path = Path(folder) / f'assembly-{unit}.stp'
            path.write_text(file['text'], encoding='ascii')
            compare(check, path, expected, 12, 'stepAssembly')


def bounded_sheet(request, check, surface):
    """Measure an independent trim and read the exported ADVANCED_FACE in OCCT."""
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace
    from OCP.TopAbs import TopAbs_WIRE

    def measure(face):
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(face, props, 1e-11)
        return props.Mass(), props.CentreOfMass().Coord()

    fixture = Path(__file__).resolve().parents[1] / 'crates/cad-step/tests/fixtures/bounded-surface-ap242.step'
    sheet = request('brep_exchange_import', format='step', text=fixture.read_text(), maxCells=100000)['model']
    if sheet['bodies'] or len(sheet['loops']) != 2 or len(sheet['edges']) != 8:
        raise AssertionError('Lost bounded surface or opening during import')
    # Use the analytic domain, independent of the reader's treatment of
    # implicit_outer and of any curves the native kernel chose to lift.
    s = surface(dict(degreeU=1, degreeV=1, weights=[[1, 1], [1, 1]], controlPoints=[
        [[0, 0, 0], [0, 3, 0]], [[4, 0, 0], [4, 3, 1]]]))
    a, center = measure(BRepBuilderAPI_MakeFace(s, 0., 1., 0., 1., 1e-10).Face())
    b, hole = measure(BRepBuilderAPI_MakeFace(s, .25, .75, .25, .75, 1e-10).Face())
    target = gp_Pnt(*[(a*x-b*y)/(a-b) for x, y in zip(center, hole)])
    with tempfile.TemporaryDirectory(prefix='cad-bounded-') as folder:
        for unit in ('mm', 'cm', 'm', 'in'):
            path = Path(folder) / f'sheet-{unit}.stp'
            file = request('brep_exchange_export', model=sheet, format='step', units=unit, sharePoints=True, maxCells=100000)
            path.write_text(file['text'], encoding='ascii')
            shape = read(path)
            if [len(list(bodies(shape, kind))) for kind in [TopAbs_FACE, TopAbs_WIRE, TopAbs_SOLID]] != [1, 2, 0]:
                raise AssertionError('Wrong STEP bounded surface topology')
            area, centroid = measure(shape)
            check('boundedSheetAreaMm2', abs(area - (a-b)), 1e-9)
            check('boundedSheetCentroidMm', gp_Pnt(*centroid).Distance(target), 1e-9)


def ap242_replicas(request, check):
    """Check OCCT triangles and normals against independent, oriented millimetre data."""
    from math import dist
    from OCP.BRep import BRep_Tool
    from OCP.TopAbs import TopAbs_FORWARD
    from OCP.TopoDS import TopoDS
    from OCP.TopLoc import TopLoc_Location

    face_cast = getattr(TopoDS, "Face_s", None) or TopoDS.Face
    text = (Path(__file__).resolve().parents[1] /
            'crates/cad-step/tests/fixtures/tessellated-ap242.step').read_text()
    o, x, y, xy, z = (0, 0, 0), (10, 0, 0), (0, 10, 0), (10, 10, 0), (0, 0, 10)
    up, front = (0, 0, 1), (0, -1, 0)
    # Each tuple is a directed triangle with the expected vertex normal
    # on the corresponding planar patch, if explicitly authored.
    by_id = {
        4: [(o, x, y, up), (y, x, xy, up), (o, x, z, front)],
        5: [(o, x, xy, None), (o, xy, y, None)],
        6: [(o, x, y, up), (o, x, z, front)],
        8: [(o, y, x, None), (o, x, z, None), (x, y, z, None), (y, o, z, None)],
    }
    with tempfile.TemporaryDirectory(prefix='ap242-replica-') as folder:
        for key, expected in by_id.items():
            replica = request('brep_nurbs_export_step_lod0', text=text, shellEntityId=key)
            path = Path(folder) / f'replica-{key}.step'
            path.write_text(replica['text'])
            reader = STEPControl_Reader()
            if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() != 1:
                raise AssertionError(f'OCCT failed to transfer display replica {key}')
            seen = 0
            for obj in bodies(reader.OneShape(), TopAbs_FACE):
                loc = TopLoc_Location()
                face = face_cast(obj)
                mesh = BRep_Tool.Triangulation_s(face, loc)
                if mesh is None or face.Orientation() != TopAbs_FORWARD:
                    raise AssertionError(f'OCCT found no oriented triangulation on replica {key}')
                for k in range(1, mesh.NbTriangles() + 1):
                    a, b, c, normal = expected[seen]
                    seen += 1
                    for vertex, target in zip(mesh.Triangle(k).Get(), (a, b, c)):
                        actual = mesh.Node(vertex).Transformed(loc.Transformation()).Coord()
                        check('ap242ReplicaPositionMm', dist(actual, target), 1e-12)
                        if normal is not None:
                            if not mesh.HasNormals():
                                raise AssertionError(f'Missing AP242 normals on replica {key}')
                            direction = mesh.Normal(vertex).Transformed(loc.Transformation()).Coord()
                            check('ap242ReplicaNormal', dist(direction, normal), 1e-7)
            if seen != len(expected):
                raise AssertionError(f'Incomplete AP242 triangulation for replica {key}')


def ap242_pmi(request, check):
    """Ask XDE to resolve tolerances on faces of an external, curved bracket."""
    from OCP.STEPCAFControl import STEPCAFControl_Reader
    from OCP.TCollection import TCollection_ExtendedString
    from OCP.TDocStd import TDocStd_Document
    from OCP.TDF import TDF_AttributeIterator
    from OCP.XCAFDoc import XCAFDoc_DocumentTool, XCAFDoc_GeomTolerance, XCAFDoc_Datum, XCAFDoc_Dimension
    from OCP.XCAFDoc import XCAFDoc_ShapeTool
    try:
        from OCP.collections import Sequence_TDF_Label as Labels
    except ImportError:
        from OCP.TDF import TDF_LabelSequence as Labels

    def attribute(label, cls):
        it = TDF_AttributeIterator(label)
        while it.More():
            candidate = it.Value()
            if isinstance(candidate, cls):
                return candidate.GetObject()
            it.Next()
        raise AssertionError(f'XDE did not resolve {cls.__name__}')

    def check_target(tool, label, z):
        first, second = Labels(), Labels()
        if not tool.GetRefShapeLabel_s(label, first, second) or (first.Length(), second.Length()) != (1, 0):
            raise AssertionError('Ambiguous XDE PMI target')
        face = XCAFDoc_ShapeTool.GetShape_s(first.Value(1))
        if face.ShapeType() != TopAbs_FACE:
            raise AssertionError('XDE PMI is not bound to a face')
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(face, props)
        check('AP242 PMI area (mm2)', abs(props.Mass() - 391), 1e-8)
        check('AP242 PMI plane (mm)', abs(props.CentreOfMass().Z() - z), 1e-8)

    text = (Path(__file__).resolve().parents[1] / 'crates/cad-step/tests/fixtures/curved-bracket-ap242.step').read_text()
    ids = request('brep_step_pmi', action='read', text=text)['report']['faceIds']
    specs = dict(Flatness=.025, Parallelism=.03, Position=.04)
    annotations = [
        dict(name=kind, kind=kind.upper() + '_TOLERANCE', faceId=ids[7], magnitudeMm=value,
             datums=[] if kind == 'Flatness' else [dict(label='A', faceId=ids[6])])
        for kind, value in specs.items()
    ]
    out = request('brep_step_pmi', action='annotate', text=text, tolerances=annotations)
    # The two planes are 26 mm apart: the kernel measures that itself.
    out = request('brep_step_pmi', action='dimension', text=out['text'], dimensions=[
        dict(kind='distance', faceId=ids[6], toFaceId=ids[7], deviations=[-.1, .25])])
    pmi = out['report']['pmi']
    layouts = [
        dict(entity=obj['entity'], anchorMm=[15, 7, 26 if i else 0], frameOriginMm=[33, 6 * i, 26])
        for i, obj in enumerate(pmi['datumFeatures'] + pmi['tolerances'])
    ]
    framed = request('brep_step_pmi', action='presentation', text=out['text'], layouts=layouts, heightMm=1.)
    with tempfile.TemporaryDirectory() as tmp:
        for name, sample in [('semantic', out), ('framed', framed)]:
            path = Path(tmp) / (name + '.step')
            path.write_text(sample['text'])
            doc = TDocStd_Document(TCollection_ExtendedString('pmi'))
            reader = STEPCAFControl_Reader()
            reader.SetGDTMode(True)
            if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.Transfer(doc):
                raise AssertionError(f'XDE refused {name} AP242 PMI')
            tool = XCAFDoc_DocumentTool.DimTolTool_s(doc.Main())
            labels = Labels()
            tool.GetGeomToleranceLabels(labels)
            todo = specs.copy()
            for i in range(1, labels.Length() + 1):
                label = labels.Value(i)
                record = attribute(label, XCAFDoc_GeomTolerance)
                kind = record.GetType().name.rsplit('_', 1)[-1]
                check('AP242 PMI length (mm)', abs(record.GetValue() - todo.pop(kind)), 1e-12)
                check_target(tool, label, 26)
                datums = Labels()
                tool.GetDatumOfTolerLabels_s(label, datums)
                if datums.Length() != (0 if kind == 'Flatness' else 1):
                    raise AssertionError(f'Unexpected number of datums for {kind}')
                if datums.Length():
                    datum = datums.Value(1)
                    if attribute(datum, XCAFDoc_Datum).GetName().ToCString() != 'A':
                        raise AssertionError('Incorrect datum identification')
                    check_target(tool, datum, 0)
            if todo:
                raise AssertionError(f'XDE missed {list(todo)}')
            labels = Labels()
            tool.GetDimensionLabels(labels)
            if labels.Length() != 1:
                raise AssertionError(f'XDE read {labels.Length()} dimensions of {name}, expected one')
            size = attribute(labels.Value(1), XCAFDoc_Dimension)
            check('AP242 dimension (mm)', abs(size.GetValue() - 26), 1e-12)
            # Releases differ in the sign of the lower deviation.
            check('AP242 lower deviation (mm)', abs(abs(size.GetLowerTolValue()) - .1), 1e-12)
            check('AP242 upper deviation (mm)', abs(size.GetUpperTolValue() - .25), 1e-12)
            first, second = Labels(), Labels()
            if not tool.GetRefShapeLabel_s(labels.Value(1), first, second) or (first.Length(), second.Length()) != (1, 1):
                raise AssertionError('The XDE dimension is not bound to two faces')
