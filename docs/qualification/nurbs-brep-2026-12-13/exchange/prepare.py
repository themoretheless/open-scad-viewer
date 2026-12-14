"""Read the three pinned public test archives, create IGES inputs and run the OCCT comparison.
No network access. Pass a directory containing nist.zip, test7.zip and test8.zip.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
from zipfile import ZipFile

import OCP
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakeSphere
from OCP.IFSelect import IFSelect_RetDone
from OCP.IGESControl import IGESControl_Controller, IGESControl_Reader, IGESControl_Writer
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer

ARCHIVES = [
    ("nist", "https://www.nist.gov/document/nist-pmi-step-files",
     "8fa78429e6d8d9b0d7681d223b6aa9ec98c3772185c55b1a0e3679b21c181911"),
    ("test7", "https://www.mbx-if.org/home/wp-content/uploads/2026/03/PID_Trace_TEST7.zip",
     "1644a1b2756e7815a66d048ee92c149b93846e896accf532fc38abf8bf0af5b9"),
    ("test8", "https://www.mbx-if.org/home/wp-content/uploads/2026/02/PID_trace_TEST8.zip",
     "7b8c12187decd2d1aaa5fb110ab8ac87bceadbb535573a25a066db2c9b425aa1"),
]


def count(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    n = 0
    while explorer.More():
        n += 1
        explorer.Next()
    return n


def read(path):
    reader = IGESControl_Reader() if path.suffix == ".igs" else STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone:
        return {"read": False}
    roots = reader.TransferRoots()
    shape = reader.OneShape() if roots else None
    if shape is None or shape.IsNull():
        return {"read": True, "nonEmpty": False, "transferred": roots}
    return {
        "read": True, "nonEmpty": True, "transferred": roots,
        "valid": BRepCheck_Analyzer(shape).IsValid(),
        "solids": count(shape, TopAbs_SOLID), "faces": count(shape, TopAbs_FACE),
    }


def diagnose(base):
    # An optional diagnostic on copies. These are never counted as original files.
    folder = base / "diagnostic"
    folder.mkdir()
    report = json.loads((base / "editor.json").read_text())
    pattern = (rb"(AP203_CONFIGURATION_CONTROLLED_3D_DESIGN_OF_MECHANICAL_PARTS_AND_ASSEMBLIES_MIM_LF)"
               rb"\s*\{\s*1\s+0\s+10303\s+403\s+(?:2\s+1\s+2|3\s+1\s+4)\s*\}")
    for row in report["files"]:
        if row.get("error") != "STEP schema and application protocol number disagree":
            continue
        name = Path(row["name"]).name
        data = (base / "nist" / name).read_bytes()
        copied, n = re.subn(pattern, rb"\1", data, count=1)
        if (n != 1 or sha256(data).hexdigest() != row["sha256"]
                or data[data.index(b"DATA;"):] != copied[copied.index(b"DATA;"):]):
            raise ValueError("Unexpected AP203 diagnostic input " + name)
        (folder / name).write_bytes(copied)
    source = dict(id="derived-ap203-header", origin="self-authored",
                  locator="Local diagnostic, changed header only", localDirectory=str(folder))
    (base / "diagnostic-manifest.json").write_text(json.dumps(dict(version=1, sources=[source]), indent=2))


def prepare(base):
    # Isolate the run. Never reuse previously extracted or unrelated inputs.
    base.mkdir()
    sources = []
    for name, origin, url in [
        ("nist", "NIST", ARCHIVES[0][1]),
        ("cax-if", "CAX-IF", "https://www.mbx-if.org/home/cax/recpractices/"),
        ("occt-iges", "self-authored", "Generated with IGESControl_Writer"),
    ]:
        (base / name).mkdir()
        sources.append(dict(id=name, origin=origin, locator=url, localDirectory=str(base / name)))
    provenance = []
    paths = {}
    for name, url, digest in ARCHIVES:
        archive = base.parent / (name + ".zip")
        if sha256(archive.read_bytes()).hexdigest() != digest:
            raise ValueError("Different archive SHA-256 for " + name)
        members = []
        with ZipFile(archive) as f:
            for entry in f.infolist():
                filename = Path(entry.filename).name
                if not filename.lower().endswith((".stp", ".step")):
                    continue
                if not re.fullmatch(r"[a-zA-Z0-9._-]+", filename) or not 0 < entry.file_size <= 12 * 2**20:
                    raise ValueError("Unsupported archive entry")
                data = f.read(entry)
                key = sha256(data).hexdigest()
                members.append(dict(member=entry.filename, sha256=key))
                if key not in paths:
                    dest = base / ("nist" if name == "nist" else "cax-if") / filename
                    with dest.open("xb") as output:
                        output.write(data)
                    paths[key] = dest
        provenance.append(dict(id=name, url=url, sha256=digest, files=members))
    IGESControl_Controller.Init_s()
    for name, shape in [
        ("box", BRepPrimAPI_MakeBox(4., 5., 6.).Shape()),
        ("cylinder", BRepPrimAPI_MakeCylinder(3., 8.).Shape()),
        ("sphere", BRepPrimAPI_MakeSphere(5.).Shape()),
    ]:
        for mode in (0, 1):
            path = base / "occt-iges" / f"{name}-{mode}.igs"
            writer = IGESControl_Writer("MM", mode)
            if not writer.AddShape(shape) or not writer.Write(str(path)):
                raise RuntimeError("OCCT writer failed for " + path.name)
            paths[sha256(path.read_bytes()).hexdigest()] = path
    results = []
    for key, path in paths.items():
        row = dict(name=path.name, sha256=key, occt=read(path))
        if path.suffix == ".igs":
            records = [s for s in path.read_text().splitlines() if s[72:73] == "D"]
            row["entityTypes"] = sorted({int(s[:8]) for s in records[::2]})
        results.append(row)
        print(path.name, row["occt"], flush=True)
    report = dict(ocpVersion=OCP.__version__, archives=provenance, files=results)
    (base / "occt.json").write_text(json.dumps(report, indent=2) + "\n")
    (base / "manifest.json").write_text(json.dumps(dict(version=1, sources=sources), indent=2) + "\n")


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve() / "inputs"
    if sys.argv[2:] == ["--diagnose-header"]:
        diagnose(work)
    elif len(sys.argv) == 2:
        prepare(work)
    else:
        raise SystemExit("Expected an archive directory and optional --diagnose-header")
