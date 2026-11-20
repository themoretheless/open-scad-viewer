#!/usr/bin/env python3
"""Independent gauges for the declared 20-edit bracket, flange and enclosure.
Expected dimensions follow the fixture specification and six edits, not our B-rep.
"""
import hashlib
import json
import math
from pathlib import Path
import sys
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.STEPControl import STEPControl_Reader
from OCP.IFSelect import IFSelect_RetDone
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt, gp_Dir, gp_Lin


def gauges(name):
    corner = 8 - math.sqrt(.75)
    if name == 'bracket':
        rows = [
            ('overall length 46 mm', [-10, 2, 13], [1, 0, 0], [17, 63]),
            ('overall depth 30 mm', [9, -10, 13], [0, 1, 0], [10, 40]),
            ('overall height 26 mm', [27, 2, -10], [0, 0, 1], [10, 36]),
            ('horizontal web 5 mm', [27, -10, 13], [0, 1, 0], [10, 15]),
            ('upright web 5 mm', [-10, 20, 13], [1, 0, 0], [17, 22]),
            ('corner radius 1 mm', [-10, .5, 13], [1, 0, 0], [10 + corner, 63]),
        ]
        # Probe the rounded edge near both ends as well as at mid-height.
        # The R1 section has centre (8, 1) after the last translation.
        for height in (.125, 13, 25.875):
            for y in (.125, .875):
                entry = 18 - math.sqrt(1 - (1 - y)**2)
                rows.append((f'R1 section at y={y}, z={height}', [-10, y, height],
                             [1, 0, 0], [entry, 63]))
        return rows
    if name == 'flange':
        rows = [
            ('bore radius 6.5 mm and outside radius 20 mm', [7, 0, 6], [1, 0, 0], [6.5, 20]),
            ('outer fillet radius 1 mm', [7, 0, 11.5], [1, 0, 0], [6.5, 19 + math.sqrt(.75)]),
        ]
        for degrees in (37, 131, 217, 309):
            angle = math.radians(degrees)
            direction = [math.cos(angle), math.sin(angle), 0]
            for height in (6, 11.25, 11.75, 11.875):
                outer = 20 if height <= 11 else 19 + math.sqrt(1 - (height - 11)**2)
                rows.append((f'bore and rim at {degrees} degrees, z={height}',
                             [7, 0, height], direction, [6.5, outer]))
        rows.append(('flange height 12 mm', [20, 0, -1], [0, 0, 1], [1, 13]))
        return rows
    if name == 'elliptical-flange':
        rows = []
        for height in (6, 11.5, 11.875):
            setback = 0 if height <= 11 else 1 - math.sqrt(1 - (height - 11)**2)
            for axis, inner, outer in ((0, 9.75, 30), (1, 6.5, 20)):
                for sign in (-1, 1):
                    direction = [0, 0, 0]
                    direction[axis] = sign
                    rows.append((f'bore and outer rim axis {axis} sign {sign} z={height}',
                                 [6, 0, height], direction, [inner, outer-setback]))
            # Use the ellipse normal at a non-axial parameter in each quadrant.
            # An affine stretch of a circular fillet fails this section gauge.
            for degrees in (37, 131, 217, 309):
                t = math.radians(degrees)
                x, y = math.cos(t), math.sin(t)
                length = math.hypot(x/30, y/20)
                nx, ny = x/(30*length), y/(20*length)
                origin = [6+30*x-2*nx, 20*y-2*ny, height]
                rows.append((f'normal section {degrees} degrees z={height}',
                             origin, [nx, ny, 0], [2-setback]))
        rows.append(('bottom and top faces', [21, 0, -1], [0, 0, 1], [1, 13]))
        return rows
    if name == 'enclosure':
        # In this section (x,y)=(6+t,-0.9+t). The first hit is on the
        # R1 circle centred at (8,1), followed by both cavity walls and
        # the far outside wall. OCCT reports distance along a unit ray.
        corner_entry = (3.9 - math.sqrt(1.99)) / 2
        return [
            ('opposing walls 1.4 mm', [-10, 15, 13], [1, 0, 0], [17, 18.4, 55.6, 57]),
            ('front and rear walls 2 mm', [27, -10, 13], [0, 1, 0], [10, 12, 38, 40]),
            ('rounded corner to cavity', [6, -.9, 13], [1, 1, 0],
             [math.sqrt(2)*t for t in (corner_entry, 2.9, 28.9, 30.9)]),
            ('bottom thickness 2 mm', [27, 15, -10], [0, 0, 1], [10, 12]),
            ('corner radius 1 mm', [-10, .5, 13], [1, 0, 0], [10 + corner, 57]),
        ]
    raise ValueError('Unsupported acceptance specimen: ' + name)


def main(directory, service=False, current_history=False, browser_history=False):
    if browser_history:
        receipt = json.loads((directory / 'result.json').read_text())
        parts = receipt['stepExports']
        cases = receipt['cases']
        if (receipt['ok'] is not True or receipt['edits'] != 20 or not cases
                or len(set(cases)) != len(cases) or [p['name'] for p in parts] != cases):
            raise ValueError('Expected completed browser history and a STEP export for each case')
    else:
        parts = history_manifest(directory, service, current_history)
    results = []
    for part in parts:
        specimen = part['name']
        if current_history:
            specimen = specimen.split('-current-')[0].split('-', 1)[1]
        elif not browser_history:
            specimen = specimen.split('-mixed20-' if service else '-ui20-')[0]
        results.append(measure_part(directory, part, specimen))
        if browser_history:
            restored = part.get('reloaded')
            if not isinstance(restored, dict):
                raise ValueError('Missing STEP export after browser reload: ' + specimen)
            if restored['file'] == part['file']:
                raise ValueError('Reloaded STEP requires a separate export')
            results.append(measure_part(directory, dict(restored, name=specimen+'-reloaded'), specimen))
    report = dict(schema='cad-current-history-independent-dimensions/1' if current_history else 'cad-mixed-service-independent-dimensions/1' if service else 'cad-mixed-ui-independent-dimensions/1',
                  source='Current WASM re-exports of archived mouse/keyboard final documents' if current_history else '20-edit service exports' if service else '20-edit browser exports',
                  oracle='OpenCascade original STEP faces and exact line intersections',
                  scope='One valid solid with closed shells and specified section dimensions for each declared 20-edit specimen',
                  passed=all(row['passed'] for row in results), parts=results)
    (directory / 'dimension-report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(dict(passed=report['passed'], parts=len(results),
                         gauges=sum(len(row['gauges']) for row in results))))
    return 0 if report['passed'] else 1


def history_manifest(directory, service, current_history):
    if service and current_history:
        raise ValueError("Choose service or archived-history acceptance")
    manifest = json.loads((directory / 'manifest.json').read_text())
    marker = '-mixed20-' if service else '-ui20-'
    expected_names = {name + marker + str(cycle) for name in ['bracket', 'flange', 'enclosure'] for cycle in range(2)}
    if current_history:
        marker = '-current-'
        expected_names = {f'{interaction}-{name}{marker}{cycle}' for interaction in ['mouse', 'keyboard']
                          for name in ['bracket', 'flange', 'enclosure'] for cycle in range(2)}
    if len(manifest['parts']) != len(expected_names) or {part['name'] for part in manifest['parts']} != expected_names:
        raise ValueError('Expected all three declared specimens and both STEP cycles')
    return manifest['parts']


def topology(shape):
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    solid_count = 0
    while solids.More():
        solid_count += 1
        solids.Next()
    shells = TopExp_Explorer(shape, TopAbs_SHELL)
    shell_count = open_shell_count = 0
    while shells.More():
        shell_count += 1
        if not shells.Current().Closed():
            open_shell_count += 1
        shells.Next()
    valid = not shape.IsNull() and BRepCheck_Analyzer(shape).IsValid()
    return dict(valid=valid, solids=solid_count, shells=shell_count, openShells=open_shell_count,
                passed=valid and solid_count == 1 and shell_count > 0 and open_shell_count == 0)


def measure_part(directory, part, specimen):
    file = directory / part['file']
    digest = hashlib.sha256(file.read_bytes()).hexdigest()
    if digest != part['sha256']:
        raise ValueError('STEP hash differs from the accepted browser export')
    reader = STEPControl_Reader()
    if reader.ReadFile(str(file)) != IFSelect_RetDone or reader.TransferRoots() == 0:
        raise ValueError('Independent STEP import failed')
    shape = reader.OneShape()
    topology_result = topology(shape)
    rows = []
    for label, origin, direction, expected in gauges(specimen):
        query = IntCurvesFace_ShapeIntersector()
        query.Load(shape, 1e-8)
        query.Perform(gp_Lin(gp_Pnt(*origin), gp_Dir(*direction)), 0, 100)
        if not query.IsDone():
            raise ValueError('Independent ray intersection did not finish')
        raw = sorted(query.WParameter(i) for i in range(1, query.NbPnt() + 1))
        actual = []
        for value in raw:
            if not math.isfinite(value):
                raise ValueError('Non-finite intersection parameter: ' + label)
            if not actual or abs(value - actual[-1]) > 1e-7:
                actual.append(value)
        error = max((abs(a-b) for a, b in zip(actual, expected)), default=float('inf'))
        passed = len(actual) == len(expected) and error <= 1e-6
        rows.append(dict(gauge=label, origin=origin, direction=direction,
                         expectedParametersMm=expected, actualParametersMm=actual,
                         maxErrorMm=error, passed=passed))
    return dict(name=part['name'], stepSha256=digest, topology=topology_result, gauges=rows,
                passed=topology_result['passed'] and all(row['passed'] for row in rows))


if __name__ == '__main__':
    if len(sys.argv) == 4 and sys.argv[1] == '--elliptical-flange':
        file = Path(sys.argv[2]).resolve()
        part = dict(name='elliptical-flange', file=file.name,
                    sha256=hashlib.sha256(file.read_bytes()).hexdigest())
        report = measure_part(file.parent, part, part['name'])
        Path(sys.argv[3]).write_text(json.dumps(report, indent=2)+'\n')
        sys.exit(0 if report['passed'] else 1)
    modes = [flag in sys.argv[2:] for flag in ('--service', '--current-history', '--browser-history')]
    if sum(modes) > 1:
        sys.exit('Choose one STEP evidence mode')
    sys.exit(main(Path(sys.argv[1]).resolve(), *modes))
