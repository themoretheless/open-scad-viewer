"""Reopen the actual Rush editor assembly. Check XDE sharing, geometry and per-use styles."""
from argparse import ArgumentParser
from collections import Counter
import importlib.metadata
import json
import math
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.GeomAbs import GeomAbs_BSplineCurve
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPCAFControl import STEPCAFControl_Reader
from OCP.StepShape import StepShape_ShapeDefinitionRepresentation
from OCP.StepRepr import StepRepr_NextAssemblyUsageOccurrence
from OCP.StepVisual import StepVisual_StyledItem, StepVisual_PresentationStyleByContext
from OCP.TCollection import TCollection_ExtendedString
from OCP.TDataStd import TDataStd_Name
from OCP.TDF import TDF_Label
from OCP.TDocStd import TDocStd_Document
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopExp import TopExp
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS
from OCP.XCAFDoc import XCAFDoc_DocumentTool
from OCP.collections import Sequence_TDF_Label, IndexedMap_TopoDS_Shape_TopTools_ShapeMapHasher as ShapeMap


def require(condition, detail):
    if not condition:
        raise AssertionError(detail)


def name(label):
    text = TDataStd_Name()
    require(label.FindAttribute(TDataStd_Name.GetID_s(), text), 'Missing XDE product or occurrence name')
    return text.Get().ToExtString()


def occurrence_styles(model):
    assignments = []
    contexts = {}
    for i in range(1, model.NbEntities() + 1):
        obj = model.Value(i)
        if isinstance(obj, StepShape_ShapeDefinitionRepresentation):
            link = obj.Definition().PropertyDefinition()
            if link is not None:
                rel = link.Definition().ProductDefinitionRelationship()
                if isinstance(rel, StepRepr_NextAssemblyUsageOccurrence):
                    contexts[obj.UsedRepresentation()] = rel
        if isinstance(obj, StepVisual_StyledItem):
            assignments.append(obj)
    colours = {}
    for obj in assignments:
        require(obj.NbStyles() == 1 and isinstance(obj.StylesValue(1), StepVisual_PresentationStyleByContext),
                'Lost occurrence-specific colour')
        style = obj.StylesValue(1)
        reference = contexts[style.StyleContext().Representation()]
        key = reference.Id().ToCString()
        surface = style.StylesValue(1).SurfaceStyleUsage().Style()
        fill = surface.StylesValue(1).SurfaceStyleFillArea().FillArea()
        rgb = fill.FillStylesValue(1).FillAreaStyleColour().FillColour()
        require(key not in colours, 'Duplicate occurrence style')
        colours[key] = [rgb.Red(), rgb.Green(), rgb.Blue()]
    return colours


def unique(shape, kind):
    # Use OCCT identity. Python wrappers for two uses of the same edge
    # are distinct objects even after removing orientation.
    values = ShapeMap()
    TopExp.MapShapes_s(shape, kind, values)
    return [values.FindKey(i) for i in range(1, values.Extent() + 1)]


def visit(tool, label, location, parents):
    components = Sequence_TDF_Label()
    require(tool.GetComponents_s(label, components), f'Missing children for {name(label)}')
    for i in range(1, components.Length() + 1):
        item = components.Value(i)
        target = TDF_Label()
        require(tool.GetReferredShape_s(item, target), 'Missing occurrence reference')
        frame = location.Multiplied(tool.GetLocation_s(item))
        if tool.IsAssembly_s(target):
            yield from visit(tool, target, frame, parents + [name(item)])
        else:
            yield name(item), parents, frame, target


def compare_flanks(item, expected):
    """Find each retained flank once and compare every reconstructed 3D pole."""
    saved = []
    for edge in unique(item, TopAbs_EDGE):
        adaptor = BRepAdaptor_Curve(TopoDS.Edge(edge))
        if adaptor.GetType() != GeomAbs_BSplineCurve or adaptor.Degree() != 5:
            continue
        spline = adaptor.BSpline()
        poles = [spline.Pole(i).Coord() for i in range(1, spline.NbPoles() + 1)]
        if all(abs(p[2]) < 1e-7 for p in poles):
            saved.append(poles)
    require(len(saved) == len(expected), ('Wrong bottom flank count', len(saved), len(expected)))
    worst = 0.
    total = 0
    for original in expected:
        choices = []
        for index, poles in enumerate(saved):
            if len(original) != len(poles):
                continue
            for candidate in (poles, list(reversed(poles))):
                if math.dist(original[0], candidate[0]) <= 1e-7:
                    choices.append((max(math.dist(a, b) for a, b in zip(original, candidate)), index))
        require(choices, ('Missing bottom flank', original[0]))
        delta, index = min(choices)
        saved.pop(index)
        require(delta <= 1e-7, ('Flank changed during exchange', delta))
        worst = max(worst, delta)
        total += len(original)
    return dict(bottomFlanks=len(expected), poles=total, maxPoleErrorMm=worst)


def compare_vertices(points, expected):
    """Match a multiset. A nearest-point check alone could reuse a vertex."""
    remaining = list(points)
    worst = 0.
    for p in expected:
        require(remaining, 'XDE has fewer vertices than the editor')
        distance, index = min((math.dist(p, q), i) for i, q in enumerate(remaining))
        remaining.pop(index)
        worst = max(worst, distance)
    return worst


def check_scene(folder):
    entries = json.loads((folder / 'bodies.json').read_text())
    manifest = {row['name']: row for row in entries}
    require(len(manifest) == len(entries) == 20, 'Expected sun, ring and 18 named planets')
    reader = STEPCAFControl_Reader()
    reader.SetNameMode(True)
    reader.SetColorMode(True)
    require(reader.ReadFile(str(folder / 'spinner.step')) == IFSelect_RetDone, 'Cannot read spinner STEP')
    doc = TDocStd_Document(TCollection_ExtendedString('MDTV-XCAF'))
    require(reader.Transfer(doc), 'Cannot transfer spinner to XDE')
    tool = XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())
    roots = Sequence_TDF_Label()
    tool.GetFreeShapes(roots)
    require(roots.Length() == 1, 'Expected a single assembly')
    colours = occurrence_styles(reader.Reader().StepModel())
    require(set(colours) == {row['id'] for row in entries}, 'Lost occurrence styles or IDs')
    consumed = set()
    definitions = []
    stats = []
    repeats = Counter()
    worst = 0.
    compared = 0
    flanks = {}
    for title, parents, frame, target in visit(tool, roots.Value(1), TopLoc_Location(), []):
        require(title not in consumed, f'Duplicate occurrence {title}')
        consumed.add(title)
        row = manifest[title]
        group = 'Central gears' if row in entries[:2] else 'Planets'
        require(parents == [group], (title, parents))
        expected = [1., 0., 0.] if row['colour'] == 'red' else [0., 0., 1.]
        require(math.dist(colours[row['id']], expected) < 1e-7, (title, colours[row['id']]))
        key = next((i for i, known in enumerate(definitions) if known.IsEqual(target)), len(definitions))
        if key == len(definitions):
            definitions.append(target)
            shape = tool.GetShape_s(target)
            require(BRepCheck_Analyzer(shape).IsValid(), f'Open shell or inconsistent trims on {title}')
            require(len(unique(shape, TopAbs_SOLID)) == 1, 'Expected one solid per gear')
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(shape, props, 1e-11)
            require(props.Mass() > 0., 'Non-positive gear volume')
            stats.append(dict(faces=len(unique(shape, TopAbs_FACE)), edges=len(unique(shape, TopAbs_EDGE)),
                              vertices=len(unique(shape, TopAbs_VERTEX)), volumeMm3=props.Mass()))
        repeats[key] += 1
        item = tool.GetShape_s(target).Moved(frame)
        points = [BRep_Tool.Pnt_s(TopoDS.Vertex(vertex)).Coord() for vertex in unique(item, TopAbs_VERTEX)]
        expected_points = row.get('points', [row['xyz']])
        worst = max(worst, compare_vertices(points, expected_points))
        compared += len(expected_points)
        if row.get('flanks'):
            flanks = compare_flanks(item, row['flanks'])
        if 'topology' in row:
            for k in ('vertices', 'edges', 'faces'):
                require(row['topology'][k] == stats[key][k], (title, k, stats[key], row['topology']))
    require(consumed == set(manifest), 'Missing assembly occurrence')
    require(sorted(repeats.values()) == [1, 1, 18], ('Lost prototype sharing', repeats))
    require(worst < 1e-7, ('Wrong assembly placement', worst))
    return dict(occurrences=len(consumed), colours=len(colours), definitions=stats,
                verticesCompared=compared, maxVertexErrorMm=worst, **flanks, bytes=(folder / 'spinner.step').stat().st_size)


if __name__ == '__main__':
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path, nargs='+')
    paths = parser.parse_args().folder
    cases = {p.name: check_scene(p) for p in paths}
    if 'stock' in cases and 'edited' in cases:
        data = {p.name: json.loads((p / 'bodies.json').read_text()) for p in paths}
        a, b = (data[k][0]['flanks'] for k in ('stock', 'edited'))
        changed = [(i, j) for i, (u, v) in enumerate(zip(a, b)) for j, (x, y) in enumerate(zip(u, v)) if x != y]
        require(changed == [(62, 2)], ('Unexpected edited pole', changed))
        offset = [v - u for u, v in zip(a[62][2], b[62][2])]
        require(math.dist(offset, [.001, -.0005, 0.]) <= 1e-12, ('Wrong edited offset', offset))
        before, after = (cases[k]['definitions'] for k in ('stock', 'edited'))
        require(abs(before[0]['volumeMm3'] - after[0]['volumeMm3']) > 1e-8, 'The saved sun did not change')
        require(before[1:] == after[1:], 'A neighbor changed during tooth editing')
        cases['edited']['sunVolumeChangeMm3'] = after[0]['volumeMm3'] - before[0]['volumeMm3']
    print(json.dumps(dict(version=importlib.metadata.version('cadquery-ocp'), cases=cases), indent=2))
