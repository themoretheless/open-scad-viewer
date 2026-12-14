"""Cross-check one or more local transfer probes with OCCT. Run from the repo root."""
import argparse
from hashlib import sha256
import json
from math import dist, hypot
from pathlib import Path
from zipfile import ZipFile

import OCP
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPCAFControl import STEPCAFControl_Reader
from OCP.STEPControl import STEPControl_Reader
from OCP.TDF import TDF_Label
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE
from OCP.TopoDS import TopoDS
from OCP.collections import Sequence_TDF_Label
from OCP.gp import gp_Pnt, gp_Vec

from models import document, parts, require


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def references(folder):
    package = folder.with_name(folder.name + '.zip')
    ref = json.loads((folder / 'measurements.json').read_text())
    index = {r['name']: r for r in ref['files']}
    require(len(index) == len(ref['files']) == 15 and ref['units'] == 'mm', 'input set')
    with ZipFile(package) as archive:
        names = set(index) | {'MODELS.md', 'measurements.json'}
        require(sorted(archive.namelist()) == sorted(names), 'package contents')
        for name in names:
            require(Path(name).name == name and archive.read(name) == (folder / name).read_bytes(), name)
    for name, r in index.items():
        require(digest(folder / name) == r['sha256'] and r['occt_valid'], name)
    return index, dict(creator=ref['creator'], archive_sha256=digest(package), files=ref['files'])


def measure_seam(faces):
    # The known cylinders can return as rational patches. Evaluate normal
    # curvature along their circular parameter, independently of surface type.
    ends = []
    for face in faces:
        s = BRepAdaptor_Surface(TopoDS.Face(face))
        ends.append([])
        for u in (s.FirstUParameter(), s.LastUParameter()):
            p, du, dv, duu = gp_Pnt(), gp_Vec(), gp_Vec(), gp_Vec()
            s.D2(u, (s.FirstVParameter() + s.LastVParameter()) / 2, p, du, dv, duu, gp_Vec(), gp_Vec())
            n = du.Crossed(dv).Normalized()
            ends[-1].append((p, n, abs(n.Dot(duu)) / du.SquareMagnitude()))
    gap, angle, jump = min((p.Distance(q), n.Angle(m), abs(a-b))
                           for p, n, a in ends[0] for q, m, b in ends[1])
    return dict(gap_mm=gap, normal_angle_rad=angle, curvature_jump_per_mm=jump)


def radial_sample(faces, x, radius):
    def deviation(face):
        s = BRepAdaptor_Surface(TopoDS.Face(face))
        points = [s.Value(s.FirstUParameter() + i*(s.LastUParameter()-s.FirstUParameter())/32,
                          s.FirstVParameter() + j*(s.LastVParameter()-s.FirstVParameter())/4)
                  for i in range(33) for j in range(5)]
        return max(abs(hypot(p.X()-x, p.Y()-25) - radius) for p in points)
    return min(map(deviation, faces))


def structure(path):
    doc, tool = document()
    reader = STEPCAFControl_Reader()
    require(reader.ReadFile(str(path)) == IFSelect_RetDone and reader.Transfer(doc), path)
    roots, members = Sequence_TDF_Label(), Sequence_TDF_Label()
    tool.GetFreeShapes(roots)
    require(roots.Length() == 1, 'M5 root')
    root = roots.Value(1)
    tool.GetComponents_s(root, members)
    definitions, offsets = [], []
    for i in range(1, members.Length()+1):
        item, label = members.Value(i), TDF_Label()
        require(tool.GetReferredShape_s(item, label), 'unbound component')
        if not any(label.IsEqual(other) for other in definitions):
            definitions.append(label)
        offsets.append(tool.GetLocation_s(item).Transformation().TranslationPart().Coord())
    data = path.read_text()
    return dict(is_assembly=tool.IsAssembly_s(root), components=members.Length(),
                shared_definitions=len(definitions), offsets_mm=sorted(offsets),
                nauo=data.count('NEXT_ASSEMBLY_USAGE_OCCURRENCE('),
                solid_brep=data.count('MANIFOLD_SOLID_BREP('))


def independent_check(path, ref, transfer):
    reader = STEPControl_Reader()
    require(reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots(), path)
    shape = reader.OneShape()
    require(not shape.IsNull(), path)
    faces = list(parts(shape, TopAbs_FACE))
    solids = len(list(parts(shape, TopAbs_SOLID)))
    report = dict(valid=BRepCheck_Analyzer(shape).IsValid(), faces=len(faces), solids=solids)
    checks = dict(valid=report['valid'], counts=(len(faces), solids) == (ref['faces'], ref['solids']))
    name = ref['name']
    if 'analytic_mm3' in ref:
        # A single fixed-order quadrature on rational surfaces can be inaccurate.
        plain, adaptive, gk = (GProp_GProps() for _ in range(3))
        BRepGProp.VolumeProperties_s(shape, plain, True)
        a = BRepGProp.VolumeProperties_s(shape, adaptive, 1e-11, True)
        b = BRepGProp.VolumePropertiesGK_s(shape, gk, 1e-11, True, True, True)
        center = gk.CentreOfMass().Coord()
        report.update(fixed_order_mm3=plain.Mass(), adaptive_mm3=adaptive.Mass(),
                      adaptive_estimate=a, gk_mm3=gk.Mass(), gk_estimate=b,
                      center_mm=center, analytic_error_mm3=abs(gk.Mass()-ref['analytic_mm3']),
                      center_error_mm=dist(center, ref['center_mm']))
        checks.update(volume=a >= 0 and b >= 0 and report['analytic_error_mm3'] < 1e-5 and
                      abs(adaptive.Mass()-ref['analytic_mm3']) < 1e-5,
                      center=report['center_error_mm'] < 1e-6)
        if not name.startswith('M2-'):  # M2 includes an open face.
            mass = transfer.get('mass')
            checks['editor_mass'] = bool(mass and abs(mass['volumeMm3']-ref['analytic_mm3']) < 1e-5 and
                                         dist(mass['centroidMm'], ref['center_mm']) < 1e-6)
    if name.startswith('M1-'):
        radius = 5 if 'after' in name else 4
        report['sample_radial_error_mm'] = radial_sample(faces, 25 if 'X25' in name else 20, radius)
        checks['radial_sample'] = report['sample_radial_error_mm'] < 1e-8
    if name.startswith('M3-') and len(faces) == 2:
        report['seam_midpoint'] = measure_seam(faces)
        checks['seam_sample'] = all(abs(v-ref[k]) < 1e-8 for k, v in report['seam_midpoint'].items())
    if name.startswith('M5-'):
        assembly = structure(path)
        report.update(assembly=assembly, preserved_assembly=assembly['is_assembly'] and
                      assembly['components'] == 2 and assembly['shared_definitions'] == 1 and
                      sorted(map(list, assembly['offsets_mm'])) == ref['translations_mm'])
    report.update(checks=checks, measured_geometry_matches=all(checks.values()))
    return report


def inspect_run(probe, folder, index):
    run = json.loads(probe.read_text())
    names = [r['name'] for r in run['files']]
    require(sorted(names) == sorted(index), 'mismatched inputs')
    require(len(run['controls']) == 5 and all(c['status'] == 'read' for c in run['controls']), 'controls')
    seen = set()
    result = dict(controls_read=5, preflight=0, step_read=0, iges_read=0, m1_edits=0,
                  reopened=0, occt_valid=0, geometry_matches=0, assembly_preserved=None)

    def inspect(transfer, name, expected):
        if 'exported' not in transfer:
            require('error' in transfer or 'exportError' in transfer, name)
            return
        export = transfer['exported']
        path = folder / export['name']
        require(path.name == export['name'] == name + '.returned.step' and path.name not in seen, name)
        require(digest(path) == export['sha256'] and path.stat().st_size == export['bytes'], name)
        seen.add(path.name)
        info = independent_check(path, index[expected], transfer)
        transfer['independent'] = info
        result['occt_valid'] += int(info['valid'])
        result['geometry_matches'] += int(info['measured_geometry_matches'])
        result['reopened'] += int(transfer.get('reopened', {}).get('retained', False))
        if 'preserved_assembly' in info:
            result['assembly_preserved'] = info['preserved_assembly']

    for r in run['files']:
        name = r['name']
        require(r['source'] == 'transfer-models' and r['sha256'] == index[name]['sha256'], name)
        result['preflight'] += int(r['preflight'] == 'admitted')
        if r['status'] != 'read':
            require(r['status'] == 'failed' and 'error' in r, name)
            continue
        result[r['format'] + '_read'] += 1
        if r['format'] != 'step':
            continue
        t = r['transfer']
        inspect(t, name, name)
        if name.startswith('M1-before-'):
            edit = t['edit']
            require(edit.get('request', {}) == dict(kind='offset', scope='strict', face=edit['request']['face'],
                                                     distanceMm=1), name)
            if 'result' in edit:
                result['m1_edits'] += 1
                inspect(edit['result'], name + '.D10', 'M1-after-D10.step')
            else:
                require('error' in edit, name)
    require(seen == {p.name for p in folder.glob('*.step')}, 'unaccounted returns')
    run['summary'] = dict(result, exported=len(seen))
    print(run['geometrySha256'][:12], run['summary'])
    return run


def external_recheck(path, run):
    """Compare the original per-file import records including error text and control results."""
    baseline = Path(__file__).resolve().parents[1] / 'exchange' / 'matrix.json'
    before, after = (json.loads(p.read_text()) for p in [baseline, path])
    require(run['geometrySha256'] == after['geometrySha256'], 'unpaired external probe')
    index = {r['sha256']: r for r in before['files']}
    require(len(index) == len(after['files']) == len({r['sha256'] for r in after['files']}) == 40 and
            all(r['sha256'] in index for r in after['files']), 'external inputs')
    fields = set().union(*(r.keys() for r in after['files']))
    changed = [r['name'] for r in after['files']
               if {k: v for k, v in index[r['sha256']].items() if k in fields} != r]
    return dict(baseline_sha256=digest(baseline), current_probe_sha256=digest(path),
                baseline_module=before['geometrySha256'], current_module=after['geometrySha256'],
                controls_unchanged=before['controls'] == after['controls'], changed=changed,
                files=len(index), opened=sum(r['status'] == 'read' for r in after['files']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('models', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--external', type=Path, help='40-file editor probe for the last build')
    parser.add_argument('--probe', nargs=2, type=Path, action='append', required=True,
                        metavar=('EDITOR_JSON', 'RETURNED_DIRECTORY'))
    args = parser.parse_args()
    index, source = references(args.models)
    source['assembly'] = structure(args.models / 'M5-assembly.step')
    require(source['assembly']['is_assembly'] and source['assembly']['components'] == 2 and
            source['assembly']['shared_definitions'] == 1, 'source assembly')
    runs = [inspect_run(file, folder, index) for file, folder in args.probe]
    require(all(r['controls'] == runs[0]['controls'] and r['languageSha256'] == runs[0]['languageSha256']
                for r in runs), 'unpaired controls or language module')
    report = dict(scope='OCCT fixtures. Counts and sampled geometry exclude assembly semantics and UI.',
                  reader='OCP ' + OCP.__version__, source=source, runs=runs)
    if args.external:
        report['external'] = external_recheck(args.external, runs[-1])
    with args.output.open('x') as stream:
        json.dump(report, stream, indent=2, allow_nan=False)
        stream.write('\n')


if __name__ == '__main__':
    main()
