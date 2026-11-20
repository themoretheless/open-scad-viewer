"""Compare the native roof audit to its independent oracle and exercise two defects."""
import argparse
import json
import math
import re
import subprocess
import sys
import tempfile
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
for key in ('binary', 'body', 'reference', 'placement'):
    parser.add_argument(key, type=Path)
parser.add_argument('--from-body', action='store_true', help='Derive the chart from the stored body and verify ownership by the spatial edge')
args = parser.parse_args()
reference = subprocess.check_output([
    sys.executable, Path(__file__).with_name('verify-six-arm-oblique-seams.py'),
    args.body, args.reference, args.placement,
])
oracle = {row['edge']: row for row in json.loads(reference)['seams']}


def audit(path):
    mode = ['--body-roof-chart'] if args.from_body else ['--roof-chart', args.reference, args.placement]
    result = subprocess.run([args.binary, path, *mode],
                            capture_output=True, text=True)
    rows = {}
    for match in re.finditer(r'^edge=(\d+) pass=(true|false) position=(\S+) normal=(\S+) tensor=(\S+)$',
                             result.stdout, re.MULTILINE):
        edge, flag, *values = match.groups()
        assert int(edge) not in rows
        rows[int(edge)] = (flag == 'true', *map(float, values))
    assert rows.keys() == oracle.keys() and len(rows) == 45, result.stderr
    return result.returncode, rows


if not __debug__:
    raise SystemExit('Run with assertions enabled')
code, rows = audit(args.body)
assert code == 0
for edge, (passed, *values) in rows.items():
    assert passed and oracle[edge]['passed']
    if not args.from_body:
        assert all(math.isclose(actual, oracle[edge][key], rel_tol=1e-13)
                          for actual, key in zip(values, ('positionMm', 'normal', 'shapePerMm')))
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / 'perturbed.json'
    defects = ['gap', 'curvature']
    if args.from_body:
        defects.append('spatial-edge')
    for defect in defects:
        model = json.loads(args.body.read_bytes())
        if defect == 'gap':
            for row in model['faces'][0]['surface']['controlPoints']:
                for point in row:
                    point[2] += 0.001
        elif defect == 'spatial-edge':
            model['edges'][8]['curve']['controlPoints'][3][0] += 0.01
        else:
            # The third control row from the U-end affects the second derivative
            # there without changing the boundary curve or its first derivative.
            model['faces'][2]['surface']['controlPoints'][-3][3][2] += 0.001
        path.write_text(json.dumps(model))
        code, rows = audit(path)
        assert code != 0
        if defect == 'gap':
            assert sum(not row[0] for row in rows.values()) == 2
            assert max(row[1] for row in rows.values()) >= 0.00099
        elif defect == 'spatial-edge':
            assert [edge for edge, row in rows.items() if not row[0]] == [8]
            assert rows[8][1] > model['toleranceMm']
        else:
            passed, position, normal, tensor = rows[8]
            assert not passed and position < model['toleranceMm'] and normal < 1e-7 and tensor > 1e-6
print(f'45 seam decisions verified; negative controls rejected: {defects}')
