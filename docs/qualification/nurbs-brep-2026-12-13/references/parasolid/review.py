"""Build a local name index from the installed framework. No code is loaded from either target."""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
LIB = 'Contents/Frameworks/Parasolid.framework/Versions/A/Parasolid'
APP = 'Contents/MacOS/Shapr3D'
# Prefix groupings are for navigation, not a model of the implementation.
GROUPS = {
    'K01': ('Построение и преобразование тел', 'BODY', 'crates/brep-core/src/boolean'),
    'K02': ('Правка граней', 'FACE', 'crates/brep-core/src/features/direct_edit'),
    'K03': ('Рёбра и сопряжения', 'EDGE BLENDSF', 'crates/brep-core/src/features/feature_ops'),
    'K04': ('Контуры и ориентированные границы', 'FIN LOOP VERTEX SPCURVE TRCURVE', 'crates/brep-topology/src'),
    'K05': ('Оболочки, области и топология', 'SHELL REGION TOPOL', 'crates/brep-core/src/model'),
    'K06': ('B-сплайны', 'BCURVE BSURF', 'crates/nurbs-core/src/editing'),
    'K07': ('Кривые, поверхности и запросы', 'GEOM CURVE SURF FCURVE FSURF', 'crates/nurbs-intersect/src/queries'),
    'K08': ('Аналитика и преобразования', 'CIRCLE CONE CYL ELLIPSE LINE OFFSET PLANE PLINE POINT SPHERE SPUN SWEPT TORUS TRANSF VECTOR', 'crates/nurbs-core/src/construct'),
    'K09': ('Сетки', 'MESH MFACET MFIN MTOPOL MVERTEX', 'crates/mesh-topology/src'),
    'K10': ('Решётки', 'LATTICE LBALL LROD LTOPOL', 'crates/geometry-bridge/src/cad_lattice.rs'),
    'K11': ('Сборки, детали и обмен', 'ASSEMBLY INSTANCE PART GROUP', 'crates/cad-step/src'),
    'K12': ('Объекты и атрибуты', 'ENTITY CLASS ATTRIB ATTDEF APPITEM', 'crates/brep-topology/src/persistent_naming.rs'),
    'K13': ('Состояние и история', 'PARTITION MARK PMARK DELTA', 'crates/brep-core/src/features/feature_history.rs'),
    'K14': ('Сессия и параллельное выполнение', 'SESSION THREAD MEMORY', 'docs/ROADMAP.md'),
    'K15': ('Отчёты и прочие интерфейсы', 'ERROR DEBUG FUNCTION REPORT FRAME BB OTHER', 'docs/ROADMAP.md'),
}
OWNER = {family: key for key, (_, prefixes, _) in GROUPS.items() for family in prefixes.split()}


def require(ok, context):
    if not ok:
        raise ValueError(context)


def prefix(name):
    part = name.split('_', 2)[1]
    return part if part.isupper() else 'OTHER'


def digest(names):
    return hashlib.sha256(''.join(n + '\n' for n in sorted(names)).encode()).hexdigest()


def command(*args):
    return subprocess.check_output(args, encoding='utf-8')


def observe(library, application, root):
    # Use REA for the arm64 view and distinguish dynamic bindings from nlist.
    rows = library['normalized_result']['exports']
    exports = {x['name'].removeprefix('_') for x in rows['items'] if x.get('name')}
    pk = {n for n in exports if n.startswith('PK_')}
    imports = application['normalized_result']['imports']['items']
    attributed = {x['name'].removeprefix('_') for x in imports if x['source'] == 'Parasolid' and x.get('name')}
    require(attributed <= exports, 'unmatched provider names')
    bound = attributed & pk
    by_arch = {}
    nlist = None
    for arch in ('arm64', 'x86_64'):
        defined = command('nm', '-arch', arch, '-gjU', '--no-dyldinfo', root / LIB)
        refs = command('nm', '-arch', arch, '-mu', '--no-dyldinfo', root / APP)
        nm_refs = set(re.findall(r' _(PK_\w+) \(from Parasolid\)$', refs, re.M))

        def dyld(target, operation):
            raw = command('dyld_info', '-arch', arch, '-' + operation, root / target)
            return set(re.findall(r'\b_(PK_\w+)', raw))

        require(pk == set(re.findall(r'^_(PK_\w+)$', defined, re.M)) == dyld(LIB, 'exports'), arch + ' exports')
        require(bound == dyld(APP, 'imports') == dyld(APP, 'fixups'), arch + ' dyld names')
        require(bound <= nm_refs <= pk, arch + ' import sets')
        require(nlist is None or nlist == nm_refs, 'different nlist sets by architecture')
        nlist = nm_refs
        by_arch[arch] = {'exports_sha256': digest(pk), 'dyld_sha256': digest(bound),
                         'nlist_sha256': digest(nlist)}
    require(set(OWNER) == {prefix(n) for n in pk}, 'changed prefixes')
    sets = {'dyld': bound, 'nlist_only': nlist - bound, 'export_only': pk - nlist}
    by_prefix = {}
    totals = Counter()
    inventory = []
    for state, names in sets.items():
        for name in names:
            family = prefix(name)
            key = OWNER[family]
            record = by_prefix.setdefault(family, [0, 0, 0])
            record[list(sets).index(state)] += 1
            totals[key] += 1
            topic, _, path = GROUPS[key]
            inventory.append((key, topic, family, name, state, path))
    summary = {
        'mode': 'static', 'runtime_cases': 0,
        'library_sha256': library['subject']['digest']['sha256'],
        'application_sha256': application['subject']['digest']['sha256'],
        'exports_seen': len(exports), 'exhaustive': rows['exhaustive'],
        'pk_exports': len(pk), 'pk_result_suffix_r_f': sum(n.endswith('_r_f') for n in pk),
        'non_pk_imports_resolved': len(attributed - bound),
        'architectures': by_arch, 'columns': list(sets),
        'counts': [len(s) for s in sets.values()], 'by_prefix': dict(sorted(by_prefix.items())),
        'groups': {k: {'topic': topic, 'prefixes': labels.split(), 'target': path, 'exports': totals[k]}
                   for k, (topic, labels, path) in GROUPS.items()},
    }
    return summary, sorted(inventory)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', type=Path, default=Path('/Applications/Shapr3D.app'))
    parser.add_argument('--installed', action='store_true')
    parser.add_argument('--csv', type=Path, help='Create a new local index from the installed files')
    args = parser.parse_args()
    receipt = json.loads((HERE / 'matrix.json').read_text(encoding='utf-8'))
    expected = receipt['observed']
    counts = [sum(column) for column in zip(*expected['by_prefix'].values())]
    require(counts == expected['counts'] and sum(counts) == expected['pk_exports'], 'prefix counts')
    require(sum(row['exports'] for row in expected['groups'].values()) == sum(counts), 'group counts')
    require(sum(len(s.split()) for _, s, _ in GROUPS.values()) == len(OWNER), 'ambiguous ownership')
    for key, (topic, labels, path) in GROUPS.items():
        total = sum(sum(expected['by_prefix'][f]) for f in labels.split())
        require(expected['groups'][key] == {'topic': topic, 'prefixes': labels.split(), 'target': path,
                                           'exports': total}, key)
        require((HERE.parents[4] / path).exists(), path)
    require(expected['runtime_cases'] == 0 and expected['mode'] == 'static', 'scope')
    print('Static table OK.', sum(counts), 'names, dyld / nlist only / export only:', counts)
    if not args.installed and args.csv is None:
        return
    require(command('rea', '--version').strip() == receipt['rea'], 'REA version')
    targets = []
    for rel in (LIB, APP):
        targets.append(json.loads(command('rea', 'inspect-macho', args.bundle / rel, '--format', 'json')))
    current, inventory = observe(*targets, args.bundle)
    require(current == expected, 'Different files or observations. Preserve this baseline and review again.')
    print('Both architectures and REA observations match.')
    if args.csv is not None:
        args.csv.parent.mkdir(exist_ok=True, parents=True)
        with args.csv.open('x', encoding='utf-8-sig', newline='') as stream:
            writer = csv.writer(stream)
            writer.writerow(['Группа', 'Назначение', 'Префикс', 'Имя', 'Наблюдение', 'Код проекта'])
            writer.writerows(inventory)
        print(f'{len(inventory)} unique PK names written to {args.csv}')


if __name__ == '__main__':
    main()
