"""Compare a third-party STEP corpus with the copies written by the kernel, using OpenCascade.

    cd crates && cargo run --release -p cad-step --example external_corpus -- <corpus> <out>
    python scripts/verify-external-step-corpus.py <corpus> <out> [part of a file name ...]

Both runs are local: nothing is downloaded and corpus files are not committed. The result is
<out>/occt.json. Volume, area and centroid come from a fine mesh: the Gauss integration of
OpenCascade is off by up to 1% on rational spline faces. The exit code is 1 when a written copy differs from its original; a file that
the kernel refuses is listed with the reason and does not fail the run.
"""
import json
import sys
import tempfile
from collections import Counter
from pathlib import Path

import numpy

from OCP.BRep import BRep_Builder
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.StlAPI import StlAPI_Writer
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS_Compound

RELATIVE = 1e-4
CHORD_MM, ANGLE_RAD = 0.01, 0.02
TRIANGLE = numpy.dtype([('normal', '<f4', 3), ('points', '<f4', (3, 3)), ('attribute', '<u2')])


def count(shape, kind):
    explorer, n = TopExp_Explorer(shape, kind), 0
    while explorer.More():
        n += 1
        explorer.Next()
    return n


def only_solids(shape):
    builder, solids = BRep_Builder(), TopoDS_Compound()
    builder.MakeCompound(solids)
    explorer = TopExp_Explorer(shape, TopAbs_SOLID)
    while explorer.More():
        builder.Add(solids, explorer.Current())
        explorer.Next()
    return solids


def mesh_integrals(shape):
    BRepMesh_IncrementalMesh(shape, CHORD_MM, False, ANGLE_RAD, True)
    with tempfile.TemporaryDirectory() as folder:
        writer, stl = StlAPI_Writer(), Path(folder) / 'mesh.stl'
        writer.ASCIIMode = False
        writer.Write(shape, str(stl))
        points = numpy.frombuffer(stl.read_bytes(), TRIANGLE, offset=84)['points'].astype(float)
    a, b, c = points[:, 0], points[:, 1], points[:, 2]
    volumes = numpy.einsum('ij,ij->i', a, numpy.cross(b, c)) / 6
    area = numpy.linalg.norm(numpy.cross(b - a, c - a), axis=1).sum() / 2
    centroid = (volumes[:, None] * (a + b + c) / 4).sum(axis=0) / volumes.sum()
    return dict(volume=float(volumes.sum()), area=float(area), centroid=centroid.tolist())


def measure(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() < 1:
        return None
    shape = reader.OneShape()
    solids = count(shape, TopAbs_SOLID)
    loose = count(shape, TopAbs_FACE)
    if solids:
        # Sheets beside a body mark tolerances and drawings. The import names and leaves out
        # those, and in the integrals below an open sheet would shift the volume of the body.
        shape = only_solids(shape)
        loose -= count(shape, TopAbs_FACE)
    return dict(looseFaces=loose if solids else 0, valid=BRepCheck_Analyzer(shape).IsValid(), solids=solids,
                faces=count(shape, TopAbs_FACE), **mesh_integrals(shape))


def differences(original, copy):
    if original is None or copy is None:
        return ['OpenCascade did not read the ' + ('original' if original is None else 'copy')]
    found = [] if copy['valid'] or not original['valid'] else ['the copy is not valid']
    if original['solids'] != copy['solids']:
        found.append(f"solids {original['solids']} -> {copy['solids']}")
    if original['faces'] != copy['faces']:
        found.append(f"faces {original['faces']} -> {copy['faces']}")
    for key in ('volume', 'area'):
        if abs(original[key] - copy[key]) > RELATIVE * max(abs(original[key]), 1.0):
            found.append(f'{key} {original[key]} -> {copy[key]}')
    size = max(1.0, *map(abs, original['centroid']))
    if max(abs(a - b) for a, b in zip(original['centroid'], copy['centroid'])) > RELATIVE * size:
        found.append(f"centroid {original['centroid']} -> {copy['centroid']}")
    return found


corpus, out, only = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3:]
rows = []
for item in json.loads((out / 'kernel.json').read_text())['files']:
    if only and not any(name in item['file'] for name in only):
        continue
    row = dict(file=item['file'], stage=item['stage'])
    if item['stage'] == 'copied':
        row['original'], row['copy'] = measure(corpus / item['file']), measure(out / item['copy'])
        row['differences'] = differences(row['original'], row['copy'])
    else:
        row['reason'] = item['message']
    rows.append(row)
same = [row for row in rows if row.get('differences') == []]
different = [row for row in rows if row.get('differences')]
reasons = Counter(row['reason'] for row in rows if 'reason' in row)
report = dict(files=len(rows), same=len(same), different=len(different),
              refused=sum(reasons.values()), reasons=dict(reasons.most_common()), rows=rows)
(out / 'occt.json').write_text(json.dumps(report, indent=2) + '\n')
print(json.dumps({key: report[key] for key in ('files', 'same', 'different', 'refused', 'reasons')}, indent=2))
for row in different:
    print(row['file'], *row['differences'], sep='\n  ')
assert rows, 'the corpus is empty'
sys.exit(1 if different else 0)
