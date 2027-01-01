# Photo reconstruction: browser boundary

The photo panel is responsible for presentation and run lifetime. It does not implement reconstruction, normalize exports, or infer CAD validity itself.

| Module | Responsibility |
| --- | --- |
| `app/photogrammetry/input.ts` | Bounded EXIF hints, immutable photo entries, ownership of thumbnail URLs, atomic batch import, RGB decoding and cancellation |
| `app/photogrammetry/preview.ts` | One result-scoped coordinate transform and cache of render meshes; recovered camera framing; filled in parts of a body as a mesh of another colour; picked points in reconstruction coordinates |
| `app/photogrammetry/picking.ts` | Ray against triangles and ray against cloud points, on the CPU |
| `app/photogrammetry/size.ts` | Typed lengths with a decimal comma, extents, scale from one known length |
| `app/photogrammetry/placement.ts` | The body standing on the table at the origin; length, width and height; the photographed part; whether the cameras go all round |
| `app/photogrammetry/export.ts` | Full PLY export; a separately validated, measured and bounded OpenSCAD copy |
| `app/photogrammetry/modelFiles.ts` | Closed body as STL in millimetres; the textured GLB with its root node scaled to metres |
| `app/photogrammetry/reference.ts` | Binary STL reference up to 64 MiB, text STL through the document reader, units named by the user |
| `app/photogrammetry/messages.ts` | Stages, warnings, doubts about a body and fit results in plain Russian and English |
| `app/photogrammetry/errors.ts` | Known errors of the kernel, of photos and of files in the language of the page |
| `app/photogrammetry/report.ts` | Versioned metadata-only report with size and comparison, and human-readable camera refusal reasons |
| `app/photogrammetry/workerProtocol.ts` | Shared request/event types for the independent worker |
| `composables/photoWorker.ts` | One disposable worker per run or measurement; stopping ends the worker |
| `composables/usePhotoJob.ts` | One job at a time: worker, stage, messages, stop |
| `composables/usePhotoRun.ts` | A reconstruction, its settings and its results |
| `composables/usePhotoSize.ts` | Marked pairs, their distances and the scale found from them |

The panel itself is `features/PhotogrammetryPanel.svt`. `PhotoViewer`, `PhotoSizePanel`, `PhotoComparisonPanel`, `PhotoResultPanel` and `PhotoRunReport` are its parts.

`PhotoCollection` releases an incomplete batch when any read fails. Disposing during a pending read prevents that read from creating or publishing another object URL. `decodePhoto` checks its abort signal after the asynchronous browser decoder returns and always closes its bitmap. Invalid focal edits do not mutate the last accepted input.

`PhotoPreview` is scoped to one result, so switching between points and surface reuses prepared geometry. It computes the coordinate system once for both rendering and source-camera framing. It never modifies the recovered coordinates or the exported arrays. Point materials are created directly: the previous full-cloud topology and BVH were immediately discarded before building the same colored batches.

PLY keeps every point, color and face. The document path checks solid compatibility and finite positive measured width; scaling uses the full observed result's X extent even when the inserted copy is simplified. The source budget is enforced before publishing text to the editor.

## Body, size and comparison

Closing and the texture are off by default and run after the dense surface in the same worker. A refused closing, document copy or texture is a warning in plain words, and earlier results stay. The user guide in [photogrammetry.md](photogrammetry.md) has the thresholds of the doubts and their reasons.

Every change of the marked pairs starts a new scale measurement and ends the previous one. The scale applies to STL, GLB, volume, size, comparison and the document copy. PLY stays in the units of the reconstruction. STL and the document copy stand on Z=0 when a table was found and start at the origin otherwise; PLY and GLB keep the axes of the reconstruction.

A run replaces the shown results with its first sparse result, so a stop, a crash or a refused start keeps them. Marked points survive when the cameras are the same. Messages are kept as functions of the language, not as text.

The view draws surfaces with plain Phong light and a part of their own colour that needs no light. The shared matcap shader switches its frame near the direction of the Y axis and draws a disc there.

Old comparison numbers disappear as soon as the model, scale, reference, its units or the tolerance changes. For the photographed part the whole body is fitted first and the part is measured at that place, because a part alone fits in many places. With a known size the fit is rigid; without one the scale comes from the reference, and the panel says that the overall size error is hidden.

Keyboard: arrows turn the view, plus and minus zoom, and while marking is on Enter marks the point under the cross and Escape ends marking. Starting to mark moves the focus to the view.

## Local performance check

Measured on 9 September 2026 with the existing Node/tsx runtime, identical generated input and code path. This is an adapter microbenchmark, not a browser rendering or photogrammetry speed claim.

Input: 20,000 points, positions `[sin(i*0.1)*10, cos(i*0.13)*12, i*0.002]`, colors `[i%256, (i*17)%256, (i*7)%256]`. Both versions displayed 5,000 points in 52 color batches, 20,000 vertices and 20,000 triangles. Five measured runs followed two warmups.

| Adapter | Samples, ms | Median, ms |
| --- | --- | --- |
| Previous `photoCloudMeshes` | 31.279, 28.555, 28.409, 34.788, 32.467 | 31.279 |
| Direct batches | 6.120, 5.054, 5.637, 4.535, 4.920 | 5.054 |

The measured adapter time decreased by about 6.2 times on this synthetic workload. A cached mode lookup does no geometry work. No general end-to-end speed improvement is inferred.

## Regression coverage

`tests/photoAdapters.test.ts` checks valid and out-of-bounds EXIF metadata, rollback and disposal during reads, invalid focal edits, bitmap cancellation/cleanup, unusable image aspect ratios, full versus simplified export scale, document limits/solid rejection, preview cache/color geometry, display sampling versus full PLY, and diagnostic export after failed reconstruction. Existing photogrammetry and camera-gesture tests remain applicable.

`tests/photoModel.test.ts` checks picking, typed lengths, a closed STL in millimetres read back, the GLB scale, both STL kinds of a reference, doubts, and that the largest document copy parses. `tests/photogrammetryPanel.test.ts` runs the whole panel with a fake worker and renderer: size from marked points, files, the comparison with stop and failure, and results kept after a refused closing, a crash and a stop. `tests/photoPanelFlow.test.ts` covers results kept between runs, contradicting distances, height, units of the reference, inserting once and the change of language. `tests/photoPlacement.test.ts` covers the axes on the table and the photographed part. `tests/photoSolid.test.ts` uses the real kernel on synthetic photos.

These are local unit tests of adapters and resource lifetime. Real camera registration and dense geometry quality require the separate fixed-pixel reconstruction corpus and browser run.

A real browser lifecycle check on the development app loaded six Monstree JPEGs, read the 28 mm EXIF equivalent, rejected a blank focal edit while preserving 28 mm, rolled back a deliberately failed two-file import with its temporary URL revoked, and cancelled while the browser decoder was pending. All six original photos remained; the bitmap closed; no reconstruction worker was launched after cancellation; no JavaScript exceptions occurred. The photo panel itself fit a 390-pixel viewport. The surrounding application toolbar overflowed to 420 pixels and is outside this module's changes.

On 1 January 2027 the development app was driven in Chrome Dev with up to 20 synthetic photos of a painted half ball: closing, texture, marking by mouse and keyboard, a wrong distance that was named, comparison with a 30 mm reference and its stop, all four files, and the body built in the document. Closing and texture also ran after a WebGPU depth sweep with 13 photos. No real photos were used for these steps.
