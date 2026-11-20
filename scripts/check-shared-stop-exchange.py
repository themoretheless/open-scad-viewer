"""Round-trip exact corner carriers and materialize the binary64 STEP exchange model."""
import argparse
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import sys


def materialize(document):
    model = document['retainedModel']
    ids = model['topologyIds']
    for pair in document['replacements']:
        f = ids['faces'].index(pair['stripId'])
        g = ids['faces'].index(pair['stopId'])
        edge = ids['edges'].index(pair['edgeId'])
        strip, stop = model['faces'][f], model['faces'][g]
        co = model['loops'][strip['outer']]['coedges'][2]
        other = model['loops'][stop['outer']]['coedges'][0]
        if co['edge'] != edge or other['edge'] != edge:
            raise ValueError('Changed shared-edge incidence')
        nets = []
        for face, key, width in ((strip,'strip',5),(stop,'stop',2)):
            net = [[[Fraction(x) for x in p] for p in row] for row in pair[key]]
            if len(net) != 6 or any(len(r)!=width or any(len(p)!=3 for p in r) for r in net):
                raise ValueError('Invalid shared-stop net')
            nets.append(net)
            face['surface'].update(controlPoints=[[[float(x) for x in p] for p in row] for row in net],
                                   degreeV=width-1, knotsV=[0.]*width+[1.]*width, weights=[[1.]*width for _ in net])
        if any(row[-1]!=cap[0] for row,cap in zip(*nets,strict=True)):
            raise ValueError('Exact boundaries differ after reload')
        boundary = [r[-1] for r in strip['surface']['controlPoints']]
        model['edges'][edge]['curve']['controlPoints'] = boundary if co['reversed'] else boundary[::-1]
    return model


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source',type=Path)
    parser.add_argument('nets',type=Path)
    parser.add_argument('directory',type=Path)
    parser.add_argument('exporter',type=Path)
    args=parser.parse_args()
    out=args.directory
    out.mkdir(parents=True,exist_ok=False)
    model=json.loads(args.source.read_bytes())
    n,rem=divmod(len(model['faces']),6)
    if rem or n not in (5,6,8):
        raise ValueError('Expected a cyclic qualification model')
    ids=model['topologyIds']
    pairs=[]
    for f in range(2*n,4*n,2):
        co=model['loops'][model['faces'][f]['outer']]['coedges'][2]
        pairs.append(dict(stripId=ids['faces'][f],stopId=ids['faces'][f+1],edgeId=ids['edges'][co['edge']],
                          strip=json.loads((args.nets/f'{f}.json').read_text()),
                          stop=json.loads((args.nets/f'{f+1}.json').read_text())))
    doc=dict(format='exact-shared-stop-qualification/1',retainedModel=model,replacements=pairs)
    snapshot=out/'exact.json'
    snapshot.write_text(json.dumps(doc,separators=(',',':')))
    restored=json.loads(snapshot.read_bytes())
    if restored!=doc:
        raise ValueError('Exact geometry or topology identity changed on disk')
    exchange=materialize(restored)
    if exchange['topologyIds']!=ids:
        raise ValueError('Topology identities changed during exchange')
    path=out/'exchange.json'
    path.write_text(json.dumps(exchange,separators=(',',':')))
    step=out/'exchange.step'
    subprocess.run([args.exporter.resolve(),path,step],check=True)
    verify=Path(__file__).with_name('verify-sewn-corner-step.py')
    run=subprocess.run([sys.executable,verify,step,str(n)],capture_output=True,text=True)
    print(run.stdout,flush=True)
    run.check_returncode()
    report=json.loads(run.stdout[run.stdout.index('{'):])
    report.update(exactSnapshotSha256=hashlib.sha256(snapshot.read_bytes()).hexdigest(),
                  sharedPairs=n, topologyIdsPreserved=True,exactSnapshotRoundTrip=True)
    inspect_stop=runpy.run_path(str(Path(__file__).with_name('verify-corner-stop-curvature.py')))['inspect']
    report['exchangeStops']=[dict(face=i,**inspect_stop(exchange['faces'][i]['surface']))
                             for i in range(2*n+1,4*n,2)]
    report['independentTopologyPassed']=report.pop('passed')
    report['stopCurvatureQualified']=all(r.get('regularOpenFace') and r.get('exactPlanarity')
                                         for r in report['exchangeStops'])
    (out/'report.json').write_text(json.dumps(report,indent=2)+'\n')
    if not report['stopCurvatureQualified']:
        raise SystemExit('STEP topology passed; rounded stop curvature is unqualified')


if __name__=='__main__':
    main()
