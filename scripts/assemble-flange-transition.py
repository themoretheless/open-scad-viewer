"""Sew the four qualified elliptical contact strips into the flange fixture."""
import gzip
import json
import sys
from pathlib import Path
from collections import Counter


def line(a,b):
    return dict(degree=1,knots=[0,0,1,1],controlPoints=[a,b],weights=[1,1],periodic=False)


def coedge(edge,rev,a,b):
    return dict(edge=edge,reversed=rev,pcurve=line(a,b))


def assemble(model,groups):
    model.pop('topologyIds',None)
    edges,vertices=model['edges'],model['vertices']
    def append(items,value):
        items.append(value)
        return len(items)-1
    cap=model['faces'][9]
    top=model['loops'][cap['outer']]['coedges']
    assert [c['edge'] for c in top]==[g['edge'] for g in groups]
    stations=[]
    for i,g in enumerate(groups):
        edge=edges[g['edge']]
        v=edge['vertices'][0]
        pt=vertices[v]['point']
        assert pt[2]==12
        for e in edges:
            if v in e['vertices'] and e['curve']['degree']==1:
                e['curve']['controlPoints'][e['vertices'].index(v)][2]=11
        pt[2]=11
        for p in edge['curve']['controlPoints']:
            p[2]=11
        for row in model['faces'][i]['surface']['controlPoints']:
            row[-1][2]=11
        first=g['patches'][0]['surface']
        row=first['controlPoints'][0]
        end=append(vertices,dict(point=row[-1]))
        connector=dict(degree=2,knots=first['knotsV'],controlPoints=row,weights=first['weights'][0],periodic=False)
        stations.append((end,append(edges,dict(vertices=[v,end],curve=connector))))
    top.clear()
    chunks=[]
    for i,g in enumerate(groups):
        pieces=[p['surface'] for p in g['patches']]
        wall=model['faces'][i]
        wire=model['loops'][wall['outer']]['coedges']
        slot,= [k for k,c in enumerate(wire) if c['edge']==g['edge'] and c['reversed']]
        lower_edges=[]
        start,left=stations[i]
        for j in range(0,len(pieces),48):
            patches=pieces[j:j+48]
            first,last=patches[0],patches[-1]
            u,v=first['knotsU'][0],last['knotsU'][-1]
            if j+48>=len(pieces):
                end,right=stations[(i+1)%4]
            else:
                row=last['controlPoints'][-1]
                base=append(vertices,dict(point=row[0]))
                end=append(vertices,dict(point=row[-1]))
                connector=dict(degree=2,knots=last['knotsV'],controlPoints=row,
                               weights=last['weights'][-1],periodic=False)
                right=append(edges,dict(vertices=[base,end],curve=connector))
            chunks.append((patches,start,left,end,right,i,j,u,v))
            start,left=end,right
        wall['_slot']=slot
        wall['_lower']=lower_edges
    for patches,start,left,end,right,i,j,u,v in chunks:
        s=dict(patches[0])
        for key in ('controlPoints','weights'):
            s[key]=list(s[key])
            for p in patches[1:]:
                assert s[key][-1]==p[key][0]
                s[key].extend(p[key][1:])
        s['knotsU']=[u]*6+[u for p in patches[:-1] for u in [p['knotsU'][-1]]*5]+[v]*6
        rail=dict(degree=5,knots=s['knotsU'],periodic=False,
                  controlPoints=[row[-1] for row in s['controlPoints']],weights=[w[-1] for w in s['weights']])
        upper=append(edges,dict(vertices=[start,end],curve=rail))
        uv=[[ (x+24)/60,(y+20)/40] for x,y,z in rail['controlPoints']]
        top.append(dict(edge=upper,reversed=False,pcurve={**rail,'controlPoints':uv}))
        lower_curve={**rail,'controlPoints':[row[0] for row in s['controlPoints']],'weights':[w[0] for w in s['weights']]}
        lower_edge=dict(vertices=[edges[left]['vertices'][0],edges[right]['vertices'][0]],curve=lower_curve)
        if j==0:
            lower=groups[i]['edge']
            edges[lower]=lower_edge
        else:
            lower=append(edges,lower_edge)
        model['faces'][i]['_lower'].append(coedge(lower,True,[v,1],[u,1]))
        loop=append(model['loops'],dict(coedges=[coedge(lower,False,[u,0],[v,0]),
            coedge(right,False,[v,0],[v,1]),coedge(upper,True,[v,1],[u,1]),coedge(left,True,[u,1],[u,0])]))
        face=append(model['faces'],dict(outer=loop,holes=[],surface=s))
        model['shells'][0]['faces'].append(dict(face=face,reversed=False))
    for wall in model['faces'][:4]:
        slot=wall.pop('_slot')
        model['loops'][wall['outer']]['coedges'][slot:slot+1]=wall.pop('_lower')[::-1]
    uses=Counter()
    for ref in model['shells'][0]['faces']:
        face=model['faces'][ref['face']]
        for wire in [face['outer'],*face['holes']]:
            chain=[]
            for c in model['loops'][wire]['coedges']:
                uses[c['edge'],c['reversed']^ref['reversed']]+=1
                pair=edges[c['edge']]['vertices']
                chain.append(pair[::-1] if c['reversed'] else pair)
            assert all(a[1]==b[0] for a,b in zip(chain,chain[1:]+chain[:1]))
    assert all(uses[i,rev]==1 for i in range(len(edges)) for rev in [True,False])
    return model


if __name__=='__main__':
    root=Path(sys.argv[1])
    def load(name):
        with gzip.open(root/name,'rt') as stream:
            return json.load(stream)
    model=assemble(load('elliptical-rim-request.json.gz')['model'],load('elliptical-rim-transition-patches.json.gz'))
    (root/'elliptical-rim-sewn-body.json.gz').write_bytes(gzip.compress(json.dumps(model,separators=(',',':')).encode(),mtime=0))
    print({key:len(model[key]) for key in ('faces','edges','vertices')})
