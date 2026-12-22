# OpenSCAD in Forma Studio

Build the headless renderer first with
`cargo build --manifest-path forma-studio/Cargo.toml --bin openscad-forma-studio`.
Rebuild after changing Rust code. The studio-states command collects view models
while composing example scenes at 1280 × 800. The studio-preview command renders
one such scene as PNG. Neither command connects to a running modeler.

With the adjacent `../forma` checkout, its installed Node dependencies and its built
`public/vector-pkg`, run `node scripts/forma-studio/serve.mjs` from the viewer root.
Open http://127.0.0.1:5194/?project=open-scad-viewer and use the vector renderer.
The optional port is the first argument. Run `node --test scripts/forma-studio/check.mjs`
to test preview compilation in WASM and file synchronization.

Run `STUDIO_NATIVE=1 node --test scripts/forma-studio/check.mjs` to include all
native scenarios, their real view models, and PNG rendering.

Selecting a UI file requests the corresponding region in the web window.
Component crops the actual web frame at its measured bounds. Layout keeps
the editable WASM approximation. Native views open a matching read-only
window scene. Shared controls use a representative parent. Standalone lists
use the visible portion of the dropdown data. Preview-only template overrides
depend on the markup in Workbench.template.html and SolidWorkbench.template.html.
Recheck the affected scenes after changing the structure of those templates.
The adapter targets the module layout of Forma c873c4c2.

Edits to existing source files in forma-studio/project and forma-studio/src,
Cargo.toml and build.rs are saved automatically. The file watcher sends external changes to Studio via Vite. A conflict leaves the local edit in the editor and
the external edit on disk. Copy the local text before reloading to merge it.
Reloading reads disk, ignoring the previous browser snapshot. Create, rename
and delete files on disk and restart the server to rebuild the file list.
