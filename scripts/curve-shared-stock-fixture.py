"""Apply an exact, unit-Jacobian saddle shear to a shared-stock Boolean request."""
import json
import sys
from fractions import Fraction


def bend(point):
    x, y, z = map(Fraction, point)
    height = z + x * y / 8
    if Fraction(float(height)) != height:
        raise ValueError("Sheared coefficient is not binary-representable")
    point[2] = float(height)


def bend_model(model):
    for face in model["faces"]:
        s = face["surface"]
        net = s["controlPoints"]
        if any(w != 1 for row in s["weights"] for w in row):
            raise ValueError("Expected polynomial source")
        # The product has exact tensor Bernstein coefficients x_i*y_j
        # when the two coordinate functions use separate parameters.
        if not any(all(p[k] == row[0][k] and p[1-k] == net[0][j][1-k]
                       for row in net for j, p in enumerate(row)) for k in (0, 1)):
            raise ValueError("Source chart mixes the two footprint axes")
        for row in net:
            for point in row:
                bend(point)
    for edge in model["edges"]:
        points = edge["curve"]["controlPoints"]
        if not any(all(p[k] == points[0][k] for p in points) for k in (0, 1)):
            raise ValueError("Source edge mixes the two footprint axes")
        for point in points:
            bend(point)
    for vertex in model["vertices"]:
        bend(vertex["point"])


def casteljau(points, t):
    while len(points) > 1:
        points = [[a + t*(b-a) for a,b in zip(left,right)]
                  for left,right in zip(points,points[1:])]
    return points[0]


def verify_pair(reply, carriers):
    assert reply["ok"], reply.get("error")
    value = reply["value"]
    assert value["surfaces"] == carriers
    network, = value["networks"]
    assert network["heightGapIsDiameterLineTimesCircle"]
    vertices = [list(map(Fraction,p)) for p in network["vertices"]]
    degree = [0]*len(vertices)
    assert len(network["edges"]) == 7
    for edge in network["edges"]:
        controls = [list(map(Fraction,p)) for p in edge["homogeneousParameters"]]
        assert all(p[-1] > 0 for p in controls)
        for node, end in zip(edge["vertices"], [controls[0],controls[-1]]):
            assert vertices[node] == [a/end[-1] for a in end[:4]]
            degree[node] += 1
        # The fixtures are polynomial single-span patches. After clearing the
        # arc denominator, this exceeds the degree of the world difference.
        bound = (len(controls)-1)*max(s["degreeU"]+s["degreeV"] for s in carriers)
        for t in range(bound+1):
            point = casteljau(controls, Fraction(t,bound))
            uv = [a/point[-1] for a in point[:4]]
            assert all(0 <= a <= 1 for a in uv)
            worlds = []
            for i,surface in enumerate(carriers):
                assert all(w==1 for row in surface["weights"] for w in row)
                assert surface["knotsU"] == [0]*(surface["degreeU"]+1)+[1]*(surface["degreeU"]+1)
                assert surface["knotsV"] == [0]*(surface["degreeV"]+1)+[1]*(surface["degreeV"]+1)
                rows = [casteljau([list(map(Fraction,p)) for p in row],uv[i*2+1])
                        for row in surface["controlPoints"]]
                worlds.append(casteljau(rows,uv[i*2]))
            assert worlds[0] == worlds[1]
    assert sorted(degree) == [1,1,2,2,4,4]


def verify_trim(reply, request):
    assert reply["ok"],reply.get("error")
    v=reply["value"]
    assert v["targetFace"]==1 and v["opposingFaces"]==[1,7]
    assert len(v["intersectionSectors"])==len(v["projectedSectorWitnesses"])==12
    for raw,keep in zip(v["projectedSectorWitnesses"],v["intersectionSectors"]):
        x,y=map(Fraction,raw)
        inside=False
        for index in v["opposingFaces"]:
            net=request["a"]["faces"][index]["surface"]["controlPoints"]
            u=(x-Fraction(net[0][0][0]))/(Fraction(net[-1][0][0])-Fraction(net[0][0][0]))
            t=(y-Fraction(net[0][0][1]))/(Fraction(net[0][-1][1])-Fraction(net[0][0][1]))
            if 0<u<1 and 0<t<1:
                lo=casteljau([casteljau([list(map(Fraction,p)) for p in row],t) for row in net],u)[2]
                inside |= lo < x*y/8 < lo+10
        assert keep==inside
    sheet=v["sheet"]
    assert len(sheet["faces"])==4 and sum(v["intersectionSectors"])==4
    for edge in sheet["edges"]:
        curve=edge["curve"]
        d=curve["degree"]
        homogeneous=[[Fraction(x)*Fraction(w) for x in p]+[Fraction(w)]
                     for p,w in zip(curve["controlPoints"],curve["weights"])]
        assert len(homogeneous)==d+1
        for i in range(2*d+1):
            x,y,z,w=casteljau(homogeneous,Fraction(i,2*d))
            assert 8*z*w==x*y
    if "opposingSheets" in v:
        def oriented_curves(model):
            for shell in model["shells"]:
                for use in shell["faces"]:
                    face=model["faces"][use["face"]]
                    for loop in [face["outer"],*face["holes"]]:
                        for co in model["loops"][loop]["coedges"]:
                            c=model["edges"][co["edge"]]["curve"]
                            poles=[[Fraction(x)*Fraction(w) for x in p]+[Fraction(w)]
                                   for p,w in zip(c["controlPoints"],c["weights"])]
                            assert len(poles)==c["degree"]+1
                            if co["reversed"] ^ use["reversed"]: poles.reverse()
                            yield poles
        def position(poles,t):
            p=casteljau(poles,t)
            return [x/p[-1] for x in p[:-1]]
        common=list(oriented_curves(sheet))
        hits=set()
        for model in v["opposingSheets"]:
            count=0
            for poles in oriented_curves(model):
                for index,rim in enumerate(common):
                    if position(poles,0)!=position(rim,1) or position(poles,1)!=position(rim,0):
                        continue
                    degree=len(poles)+len(rim)-2
                    if all(position(poles,Fraction(i,degree))==position(rim,Fraction(degree-i,degree))
                           for i in range(degree+1)):
                        assert index not in hits
                        hits.add(index)
                        count+=1
            assert count==7,count
        assert len(hits)==14
        print("Verified opposite boundary traversal on all fourteen shared spatial arcs.")
    if "sewnModel" in v:
        model = v["sewnModel"]
        # On a positive-weight Bezier arc an interior point on a supporting
        # plane requires every pole on the plane. Endpoints are checked separately.
        def support_trace(face_index, direction):
            face = model["faces"][face_index]
            assert not face["holes"]
            spans = []
            for co in model["loops"][face["outer"]]["coedges"]:
                curve = model["edges"][co["edge"]]["curve"]
                poles = curve["controlPoints"]
                assert len(poles) == curve["degree"] + 1
                assert len(set(curve["knots"])) == 2 and min(curve["weights"]) > 0
                assert all(direction * (p[0] - 2) >= 0 for p in poles)
                if all(p[0] == 2 for p in poles):
                    y = [p[1] for p in poles]
                    assert {min(y), max(y)} == {y[0], y[-1]}
                    spans.append((min(y), max(y)))
                else:
                    spans.extend((p[1], p[1]) for p in (poles[0], poles[-1]) if p[0] == 2)
            return spans

        assert model["faces"][0]["surface"] == model["faces"][1]["surface"] == sheet["faces"][0]["surface"]
        contacts = {(max(a,c), min(b,d)) for a,b in support_trace(0, 1)
                    for c,d in support_trace(1, -1) if max(a,c) <= min(b,d)}
        assert contacts == {(3/16, 3/16), (13/16, 13/16)}, contacts
        print("Verified two isolated contacts on the saddle rims at x=2.")
    print("All 12 material decisions and all world edges of the four saddle patches verified.")


if __name__ == "__main__":
    request = json.load(sys.stdin)
    for key in ("a", "b"):
        bend_model(request[key])
    if sys.argv[1:] == ["--rational-cut"]:
        # Change the intersecting input surface while retaining all four rims.
        face = request["a"]["faces"][1]["surface"]
        assert face["degreeU"] == face["degreeV"] == 4 and face["weights"][2][2] == 1
        face["weights"][2][2] = 1.25
        face["controlPoints"][2][2][0] += 1 / 32
        json.dump(request, sys.stdout, allow_nan=False)
    elif len(sys.argv)==3 and sys.argv[1]=="--verify-trim":
        with open(sys.argv[2]) as stream:
            verify_trim(json.load(stream),request)
    elif len(sys.argv)==4 and sys.argv[1]=="--verify":
        for face,path in zip([1,7], sys.argv[2:]):
            with open(path) as stream:
                verify_pair(json.load(stream),[request["a"]["faces"][face]["surface"],
                                               request["b"]["faces"][1]["surface"]])
        print("Both original saddle face pairs passed exact arc and incidence verification.")
    else:
        json.dump(request, sys.stdout, allow_nan=False)
