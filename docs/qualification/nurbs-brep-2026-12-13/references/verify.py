"""Verify the saved REA counts. --installed additionally reads two local macOS bundles."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import plistlib
import re
import subprocess
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
UI_COMMANDS = """
Intersect IntersectTwoSets Project Pull Split Trim Untrim UntrimHoles UntrimBorder
ShrinkTrimmedSrf Join ShowEdges BooleanUnion BooleanDifference BooleanIntersection
BooleanSplit Match MatchSrf BlendCrv BlendSrf NetworkSrf Loft Sweep1 Sweep2
Patch OffsetSrf Shell FilletEdge FilletSrf VariableFilletSrf WireCut Zebra
GlobalEdgeContinuity Rebuild MatchSubD Knife Overlap Section QuadRemesh
""".split()
IMPORTS = """
PK_BODY_boolean_2 PK_BODY_fix_blends PK_BODY_hollow_2 PK_BODY_make_lofted_body
PK_BODY_sew_bodies PK_BODY_thicken_3 PK_BCURVE_make_bsurf_lofted PK_CURVE_sweep
PK_EDGE_set_blend_chain PK_FACE_delete_blends PK_FACE_identify_blends
PK_FACE_imprint_curve PK_FACE_intersect_face PK_FACE_offset_2
PK_FACE_replace_surfs_3 PK_FACE_replace_with_sheet PK_TOPOL_eval_mass_props
""".split()


def check(condition, label):
    if not condition:
        raise ValueError(label)


def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def rea(op, path, *options):
    # Only parse in memory. Never launch a target or persist native output.
    data = subprocess.check_output(['rea', op, str(path), '--format', 'json', *options])
    return json.loads(data)['normalized_result']


def macho(result, shapr):
    summary = {'arch': result['selected_architecture']['name']}
    for name in ('dependencies', 'imports', 'exports'):
        summary[name] = len(result[name]['items'])
    if shapr:
        p = [row for row in result['imports']['items'] if row['source'] == 'Parasolid']
        names = {(row['name'] or '').lstrip('_') for row in p}
        summary.update(parasolid_rows=len(p), distinct_pk=sum(s.startswith('PK_') for s in names),
                       selected_imports=sorted(names.intersection(IMPORTS)),
                       exhaustive=result['imports']['exhaustive'])
    return summary


def resources(shapr, rhino):
    r = rhino / 'Contents/Frameworks'
    rui = r / 'RhMaterialEditor.framework/Resources/assets/default.rui'
    xml = r / 'RhCore.framework/Resources/RhinoCommon.xml'
    entries = list(ElementTree.parse(rui).iter('script'))
    words = [set(re.findall(r'\b_?([A-Za-z][A-Za-z0-9]*)\b', (e.text or '').lower())) for e in entries]
    rui_hits = {name: sum(name.lower() in w for w in words) for name in UI_COMMANDS}
    prefix = 'F:Rhino.FileIO.FileStpWriteOptions.StepSchema.'
    schemes = [m.get('name')[len(prefix):] for m in ElementTree.parse(xml).iter('member')
               if m.get('name', '').startswith(prefix)]
    rh = {'rui_sha256': sha(rui), 'scripts': len(entries), 'script_mentions': rui_hits,
          'rhino_common_xml_sha256': sha(xml), 'step_schema_fields': sorted(schemes)}
    ui, kernel, hashes = {}, {}, {}
    for lang in ['en', 'ru']:
        base = shapr / 'Contents/Resources' / (lang + '.lproj')
        local = base / 'Localizable.strings'
        keys = base / 'KernelStrings.json'
        ui[lang] = set(json.loads(subprocess.check_output(['plutil', '-convert', 'json', '-o', '-', local])))
        kernel[lang] = set(json.loads(keys.read_text(encoding='utf-8')))
        hashes[lang] = {'ui': sha(local), 'kernel': sha(keys)}

    def counts(d):
        return {'en': len(d['en']), 'ru': len(d['ru']), 'both': len(d['en'] & d['ru'])}

    families = Counter(k.split('.')[2] for k in kernel['en'] if k.startswith('DesignHistory.Step.'))
    ui_prefixes = ['DesignHistory.', 'Overlay.SketchingSubMenu.', 'Overlay.SearchCommands.',
                   'Overlay.OrientationCubeMenu.DisplayModes.surfaceAnalysis.',
                   'AssemblyLoader.', 'SelectionInfos.', 'Drawing.', 'ImportExport.']
    sh = {'sha256': hashes, 'ui_keys': counts(ui), 'kernel_keys': counts(kernel),
          'en_ui_prefixes': {p: sum(k.startswith(p) for k in ui['en']) for p in ui_prefixes},
          'en_history_step_prefixes': dict(sorted(families.items()))}
    return {'rhino': rh, 'shapr3d': sh}


def verify_managed(root, expected):
    assembly = root / expected['path']
    check(sha(assembly) == expected['sha256'], 'RhinoCommon version')
    tokens, counts, names = set(), Counter(), set()
    for group in expected['groups']:
        args = [arg for t in group['types'] for arg in ('--type', t)]
        data = rea('inspect-managed-members', assembly, *args, '--filter-output',
                   'normalized_result.methods,normalized_result.selection')
        rows = data['methods']
        check(data['selection']['unmatched_type_names'] == group['unmatched'], 'unmatched type names')
        check(len(rows) == group['method_rows'], 'method rows in group')
        public = 0
        for row in rows:
            token = row['token']
            check(token not in tokens, 'repeated metadata token')
            tokens.add(token)
            if row['flags'] & 7 == 6:
                public += 1
                t = re.sub(r'^Rhino\.(Geometry|FileIO)\.', '', row['declaring_type'])
                counts[t] += 1
                names.add((t, row['name']))
        check(public == group['public_rows'], 'public method rows in group')
    check(counts == expected['public_by_type'], 'RhinoCommon public rows by type')
    check(len(names) == expected['distinct_public_names'], 'RhinoCommon distinct public names')


def verify_installed(receipt, base):
    check(subprocess.check_output(['rea', '--version'], text=True).strip() == receipt['rea'], 'REA version')
    roots = {}
    for ident, bundle in receipt['directories'].items():
        root = roots[ident] = base / bundle['bundle']
        for info in bundle['plists']:
            p = root / info['path']
            check(sha(p) == info['sha256'], str(p))
            obj = plistlib.loads(p.read_bytes())
            for dest, key in [('id', 'Identifier'), ('executable', 'Executable'),
                              ('version', 'ShortVersionString'), ('build', 'Version')]:
                check(obj.get('CFBundle' + key) == info.get(dest), str(p) + ' ' + key)
    for plugin in receipt['managed_assemblies']:
        check(sha(roots['rhino'] / plugin['path']) == plugin['sha256'], plugin['path'])
    check(resources(roots['shapr3d'], roots['rhino']) == receipt['resources'], 'resource fingerprints or counts')
    verify_managed(roots['rhino'], receipt['rhino_common'])
    for item in receipt['native']:
        p = roots[item['app']] / item['path']
        check(sha(p) == item['sha256'], str(p))
        check(macho(rea('inspect-macho', p), item['app'] == 'shapr3d') == item['observed'], str(p))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--installed', action='store_true')
    parser.add_argument('--applications', type=Path, default=Path('/Applications'))
    args = parser.parse_args()
    data = json.loads((HERE / 'matrix.json').read_text(encoding='utf-8'))
    rc = data['rhino_common']
    selected = sum(len(g['types']) - len(g['unmatched']) for g in rc['groups'])
    check(selected == len(rc['public_by_type']), 'matched type count')
    public = sum(rc['public_by_type'].values())
    check(public == sum(g['public_rows'] for g in rc['groups']), 'public row count')
    check(rc['distinct_public_names'] <= public <= sum(g['method_rows'] for g in rc['groups']), 'method counts')
    obs, = [row['observed'] for row in data['native'] if row['app'] == 'shapr3d']
    check(len(obs['selected_imports']) <= obs['distinct_pk'] <= obs['parasolid_rows'] <= obs['imports'], 'imports')
    check(set(obs['selected_imports']) == set(IMPORTS), 'selected import names')
    check(data['mode'] == 'static' and data['runtime_cases'] == 0, 'scope')
    print(f"Static receipt OK. {selected} types, {public} public rows, {obs['parasolid_rows']} Parasolid imports.")
    if args.installed:
        verify_installed(data, args.applications)
        print('Installed files and REA counts match. No model operations executed.')


if __name__ == '__main__':
    main()
