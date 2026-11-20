"""Apply the qualified archived Bezier panels to their matching native fixture."""
import argparse
import gzip
import json


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('native_model')
    parser.add_argument('control_nets')
    parser.add_argument('output')
    args = parser.parse_args()
    with open(args.native_model) as source, gzip.open(args.control_nets, 'rt') as archive:
        model = json.load(source)
        nets = json.load(archive)
    if len(nets['original']) != 16 or set(nets['replacement']) != {'1', '5', '7'}:
        raise ValueError('Unexpected eight-edge fixture')
    for i, original in enumerate(nets['original']):
        owners = [f['surface'] for f in model['faces'] if f['surface']['controlPoints'] == original]
        if len(owners) != 1:
            raise ValueError(f'Expected one exact owner for panel {i}')
        surface = owners[0]
        if any(w != 1 for row in surface['weights'] for w in row):
            raise ValueError('Expected polynomial panel')
        for axis in ('U', 'V'):
            count = surface['degree' + axis] + 1
            if surface['periodic' + axis] or surface['knots' + axis] != [0.] * count + [1.] * count:
                raise ValueError('Expected unit clamped Bezier domain')
        if str(i) in nets['replacement']:
            net = nets['replacement'][str(i)]
            for axis, count in [('U', len(net)), ('V', len(net[0]))]:
                surface['degree' + axis] = count - 1
                surface['knots' + axis] = [0.] * count + [1.] * count
            surface['weights'] = [[1.] * len(row) for row in net]
            surface['controlPoints'] = net
    with open(args.output, 'x') as output:
        json.dump(model, output)


if __name__ == '__main__':
    main()
