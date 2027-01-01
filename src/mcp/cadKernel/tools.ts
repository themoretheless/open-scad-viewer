import type { McpServer } from '@modelcontextprotocol/server'
import type { z } from 'zod/v4'
import { brepSourceInputSchema, resolveBrepFromInput } from '../brepInputHelper'
import { toolOutputSchema } from '../createServer/officialToolInputSchema'
import { errorResult, textResult } from '../createServer/persistedFailureStatus'
import { InvalidToolInputError } from '../publicError'
import { parseDocumentQuantity, displayQuantity } from '../../app/documentQuantity'
import { warmGeometryKernel } from '../../kernel/geometry/kernel'
import { runCadKernel } from './runtime'
import { inputs, outputs } from './schemas'

type Name = keyof typeof inputs
const descriptions: Record<Name, [string, string]> = {
  cad_parse_quantity: [
    'Evaluate a dimension in document units',
    'Bare lengths use unit (mm by default). Combine suffixed lengths, constants, arithmetic, functions and named variables. Bounds, variables and returned value use millimetres for lengths and degrees for angles. Scalar fields reject units. Returns display text in document units.',
  ],
  brep_qualify_closed: [
    'Qualify closed material geometry',
    'Checks whole edge lifts, trim regions, embedded faces, intersections, shell nesting, ownership and orientation. Inspect report.proven. An unresolved stage is not a certificate of a defect.',
  ],
  brep_rebuild_material: [
    'Build material bodies from closed shells',
    'Establishes even-odd ownership for nested shells. Reverses face uses when justified, preserves source geometry and sewing evidence, then independently audits the resulting solid. Refuses unresolved or open boundaries.',
  ],
  brep_classify_point: [
    'Locate a point in a closed material model',
    'Classifies a millimetre point by ray parity after a fresh solid proof. Optional directions are nonzero ray vectors, in order of preference. An ambiguous boundary point can return unresolved.',
  ],
  brep_ray_material: [
    'Measure material intercepted by a ray',
    'Returns entry and exit parameter bounds along the entire forward ray origin + t*direction and the physical material length interval in mm clipped to 0 <= t <= endParameter. Includes cavities and non-unit directions. Requires a freshly proven solid.',
  ],
  brep_sheet_compound: [
    'Combine independent sheet models',
    'Collect open shells in input order before sewing. Duplicate topology IDs get a deterministic remap recorded per definition. Validates with the strictest source tolerance and leaves all vertices separate.',
  ],
  brep_free_edges: [
    'List free edges and their parameter ranges',
    'Validates continuous agreement and lists non-degenerate single-use edges with zero-based indices, stable IDs, endpoint vertices and natural parameter domains.',
  ],
  brep_split_edge: [
    'Split a B-rep edge at a natural parameter',
    'Update all face uses, including supported trim windows and periodic seams. The parameter must be strictly interior to the stored spatial curve. Returns child indices and IDs, the new vertex and fresh validation.',
  ],
  brep_sew_free_edges: [
    'Join open shells along proven matching curves',
    'Set userCapMm for the maximum spatial change and cumulativeCapMm for the sum of endpoint displacements. Supply a chain of source edge indices in dropped-curve direction, or omit chain to search. Accepts pairs and T-junctions up to 16 links. Ambiguities and residual boundaries are reported. requireClosed refuses partial results. Closed shells remain shells until material is classified.',
  ],
  brep_close_gaps: [
    'Close gaps wider than the tolerance between open shells',
    'Continues or trims the faces on both sides of a gap to their common curve, whole corners at once, then joins the edges with the proofs of free edge sewing. maxGapMm is the widest gap, maxMoveMm the longest way of a corner. A neighbour ending beside the middle of an edge divides that edge. Of two faces that continue each other one edge stays. Gaps with several possible neighbours, and faces that do not meet nearby, stay open and are listed in skipped with the reason. Geometry changes: inspect movedMm and validation. A single closed shell that passes the audit of a solid becomes a body, turned outwards; notSolid gives the reason otherwise.',
  ],
  brep_fill_holes: [
    'Close holes of open shells with one face each',
    'Gives every closed outline of free edges one new face, whatever the number of its sides. join best goes on smoothly from the neighbours where all of them allow it and leaves sharp edges otherwise; smooth or sharp ask for one of both. edges picks free edges by index; the outer edge of a sheet is closed only when picked. The tolerance of the model may grow to 1e-4 mm. Outlines that cannot be closed are listed with the reason.',
  ],
  brep_verify_sewn_chain: [
    'Recheck a sewn chain against the source model',
    'Use first for the original model and second for the sewn candidate. Supply dropped, links and cuts for one operation. Rechecks original and retained spatial curves, vertex merges, pcurves, orientations, tolerances and shell incidence.',
  ],
  subdivision_to_brep: [
    'Build a smooth solid from a control cage',
    'The body follows the corners of the cage as a Catmull-Clark limit surface in bicubic faces; a closed cage gives a solid, an open one a sheet. Face corners run counter-clockwise seen from outside. Edges in sharpEdges, or whose faces turn by more than sharpDegrees, stay sharp; 180 keeps none. The surface is exact except beside vertices where other than four faces meet; accuracy reports the measured distance in mm and the turn at joints in degrees, and can stay above maxDeviationMm.',
  ],
  brep_check_faces: [
    'Find faces of a solid that go through each other',
    'Looks at every two faces of each body that come near each other. meetings lists pairs that go through or lie on each other away from their common edges, each with a point in mm; at most 32 are named. undecided lists pairs for which work, the number of cells looked at for one pair, was not enough or whose surfaces are not supported. audit is the objection of the audit of a solid, null when there is none. Faces are zero-based indices. An empty list is a numerical check at the tolerance of the model, not a proof.',
  ],
  brep_inspect_defects: [
    'Inspect gaps, boundary agreement and incidence',
    'Supply raw B-rep data, including damaged geometry. Reads edge endpoint gaps in mm, pcurve disagreement, collapsed edges, orientation, non-manifold incidence and local tolerance differences. The report lists unchecked categories even when the interval checks finish.',
  ],
  brep_sew: [
    'Repair endpoint gaps under explicit movement limits',
    'For a closed shell with known incidence, snap vertices only to unique existing curve endpoints. Supply a per-vertex cap and a cumulative cap in mm weighted by the affected entities. Reports include displacements, sewn edges, input and output hashes and tolerances. Refuses ambiguous edits or returns the original on rollback. Does not match free edges.',
  ],
  brep_support_contact: [
    'Distinguish supporting contact from separation',
    'Tests complete positive rational control hulls on both sides of a common plane. Omit normal to try Cartesian axes and corner normals. Contact on single-span carriers returns retained points or curves and transverse orders. The reported direction uses maximum absolute component one. gapLowerMm is a conservative bound. Unsupported clipping or ambiguous geometry returns an error.',
  ],
  brep_make_graph_solid: [
    'Construct a solid under a NURBS roof',
    'Provide a qualified rectangular XY roof and a horizontal floor in mm. Returns the closed B-rep with its original roof, base and four walls.',
  ],
  brep_graph_snapshot: [
    'Capture or replay a Boolean on NURBS graph columns',
    'Capture takes first, second and operation. Store the returned snapshot with both original B-reps. Restore takes only snapshot and repeats graph qualification and construction. Changed output geometry or topology IDs fail the replay.',
  ],
  brep_graph_boolean: [
    'Combine or subtract two graph solids',
    'Supply closed graph columns or roof and floor definitions in mm. Rectangular XY footprints and floor heights may differ. Ordered layers and rational line cuts support through cuts, recesses and enclosed cavities. Common footprints also support closed ellipses and transverse open conics with rational rim points. Difference removes the second from the first. XOR retains both disjoint differences. The result can be empty or contain disconnected components.',
  ],
  nurbs_graph_clearance: [
    'Prove vertical separation of two polynomial graphs',
    'Specify the required positive clearance in mm. Checks the entire lower footprint and containment in the upper projection. Refuses a partial proof or exhausted budget.',
  ],
  nurbs_normal_margin: [
    'Bound the surface Jacobian on every knot span',
    'Supply a positive 3D NURBS surface of degrees 1 to 5. Returns an outward lower bound for the norm of Su cross Sv in authored parameters. The reduced bound divides out linear factors of local span coordinates at constant U-min, U-max, V-min, V-max boundaries. Unresolved bounds are null and do not imply a singularity. This spanwise test does not establish global injectivity or smoothness across joins.',
  ],
  nurbs_surface_self_intersection_audit: [
    'Audit a NURBS surface for self-intersections',
    'Check injectivity of the complete original rational surface. Present includes distinct normalized UV witnesses or certified crossing boxes. Only absenceProven excludes all self-contacts. An incomplete search stays unresolved.',
  ],
  nurbs_surface_iso_self_intersection_audit: [
    'Inspect one isoparametric curve for self-intersections',
    'Axis 0 varies U at fixed normalized V. Axis 1 varies V at fixed normalized U. Parameter must lie strictly between zero and one. A simple isocurve only excludes crossings on that curve.',
  ],
  nurbs_reduce_revolved_surface: [
    'Reduce the axial degree and knots of a cylinder or cone',
    'Pass a positive rational XYZ patch. Keep both native parameter domains and the angular clock, including a periodic angle. Returns a linear ruling, a bound on same-UV displacement, and a separate analytic residual from the carrier recognizer. Only clamped axial ends are admitted. Use brep_direct_edit with snap or simplify to update a solid and check its trims.',
  ],
  nurbs_recognize_surface: [
    'Identify or check the analytic carrier of a NURBS surface',
    'Omit carrier to recognize a plane, sphere, cylinder, one-sided cone or ring torus. Supply carrier to bound the deviation from a particular surface in mm. Axes are normalized, planes use normal dot point = offset and cones use halfAngleRad. A missing bound or a bound above tolerance is inconclusive. This coefficient check alone cannot authorize a topology change.',
  ],
  nurbs_analytic_section: [
    'Intersect analytic surfaces and evaluate each reported branch',
    'Lengths are in mm. A plane uses normal dot point = offset. Cylinder heights are distances along the unit axis relative to origin. Cone radius is at the base. End disks are separate. Accepts either operand order. Sphere and plane cuts support all four curved primitives. Cone pairs, cylinder pairs and mixed walls use the available axis and height charts. Supply normalized [fraction, station] pairs. The second coordinate applies to common surfaces. For two planes both coordinates are signed distances in mm from the reported origin. A line uses only the first. Each row of points follows the matching report component. Check coverage before use.',
  ],
  nurbs_quadratic_contacts: [
    'Isolate contacts on a rational sheet or two sheets with a common projection',
    'Supply surface and exactly one plane or second surface. A plane uses normal dot point = offset. Use nonperiodic sheets of degrees 1 to 12. The solver checks a common injective projection even for unequal knot grids, reversed axes and oblique directions. It isolates linear and quadratic equations, repeated linear factors through order 12 and whole knot lines. Regular higher degree sections require a proven nonzero partial derivative per rectangle. Arcs can split at knots and subdivision edges. An axis of mixed means that the dependent parameter is specified on each arc. Shared lines use the lowest one-sided order. Returns isolated UV points and rational arcs with multiplicities, shared fraction [0,1] and whole-arc error bounds including isolation, fitting and storage. Nonrational branches use bounded B-splines and split at turns. Point samples are numerical. Unresolved results omit both arrays. Only a resolved pair of empty arrays establishes separation. No topology changes.',
  ],
  nurbs_intersect: [
    'Intersect retained curves, finite surfaces or analytic B-reps',
    'Supply one query and optional numerical limits. A surface pair can return matching first and second UV traces. Use a rectangular sheet first for plane_cone, plane_cylinder, plane_sphere or plane_torus. A support point has multiplicity 2. For sphere_sphere its relation reports external, first_inside_second or second_inside_first. For a collapsed patch edge every parameter from uv to endUv maps to that point. A double torus parallel carries both incident charts. A tangent generator carries multiplicity 2 and may have two side lifts at a seam. An isolated cone apex has four collapsed edges. Oblique conic side lifts use rational quartics in the world parameter. A null side lift means the interval checks did not finish successfully within the limits. Use revolution_walls for transverse side contacts of tilted cylinders, cones or frusta whose caps stay clear. The result includes the world curves and lifts on both sets of patches. Inspect coverage, unresolved boxes and contact multiplicity. Results do not authorize topology edits.',
  ],
  nurbs_section_trace: [
    'Evaluate or convert an intersection trace',
    'Reuse the exact trace object from nurbs_intersect. For evaluate supply fraction in [0,1]. Use curve or curve_segments for rational geometry.',
  ],
  nurbs_extend_curve: [
    'Continue a clamped NURBS curve',
    'Specify either lengthMm (estimated arc length) or targetParameter outside the domain. Check stable and extrapolationGrowth before use.',
  ],
  nurbs_extend_surface: [
    'Continue a NURBS surface to a common knot boundary',
    'Specify either targetParameter beyond the chosen end or lengthMm measured on the middle isocurve. Keeps the source UV clock. Check stable before use.',
  ],
  nurbs_graph_section: [
    'Classify a complete quadratic graph intersection',
    'For two height graphs over the same affine XY rectangle. Open conics require rational rim events and support oppositely oriented charts. Returns zero-based branch and vertex incidence, singularities, multiplicities, rational world curves, both UV curves and continuous error bounds. Unsupported graphs fail without a partial census.',
  ],
  nurbs_restrict_surface: [
    'Crop a clamped NURBS surface on its original UV clock',
    'Specify domain as [uMin, uMax, vMin, vMax]. Rational refinement bounds the maximum 3D deviation over the complete rectangle. Use toleranceMm zero to require exact storage.',
  ],
  nurbs_lift_pcurve: [
    'Compose a 2D NURBS trim with its 3D surface',
    'Exact mode returns ordered rational segments on the original pcurve clock. Set allowTolerance to accept a single continuously verified curve mapped by normalized fraction if exact composition fails. Unproven returns no geometry.',
  ],
  nurbs_verify_edge: [
    'Check an entire 3D edge against a UV trim',
    'Compares the spatial curve with the surface image of the pcurve over its full or restricted sourceInterval. reversed flips the spatial traversal. A mismatch can include a fraction witness and an enclosed distance in millimetres.',
  ],
  nurbs_partition_surface: [
    'Partition a NURBS patch by a plane',
    'Returns isolated isocurve parameters, contact orders, physical error bounds and sign bands for factored plane residuals. Multiply the U and V band signs by pivotSign to classify each rectangle. Refuses unproved partitions.',
  ],
  nurbs_compare_surfaces: [
    'Prove a common NURBS parameterization',
    'Tests the full tensor maps under normalized UV scaling, reversal and axis exchange, including distinct degrees and knot grids. Transfers firstPoints to the second chart and secondPoints to the first. Unproven leaves both outputs empty and does not imply disjoint surfaces.',
  ],
  nurbs_affine_chart: [
    'Verify an affine chart and project points',
    'Checks the complete control net, returns the plane and projects optional XYZ points into original UV coordinates. Reports onPlane and inside independently.',
  ],
  brep_exchange_export: [
    'Write one B-rep as STEP or IGES text',
    'Supply a B-rep or solid primitive including a gear. Validates the model in millimetres before export. STEP supports mm, cm, m and in with optional shared point records. IGES also supports ft, mi, km, mil, um and uin. UV parameters stay unchanged. Returns the identity report.',
  ],
  brep_exchange_import: [
    'Read STEP or IGES text into a B-rep',
    'Reads exact solids, shells and curve-bounded surface sheets. STEP returns report.protocol. AP203 and AP214 retain geometry only. AP242 supports product metadata. Converts physical geometry to millimetres, checks all edge lifts continuously and reports preserved identities, periodic seam repairs and split pole crossings in trimRepairs and ignored metadata. Use brep_import_step_assembly for reusable occurrences.',
  ],
  nurbs_patches_tessellate: [
    'Tessellate rational patches with separate UV coordinates at shared edges',
    'Pass patches with one faceId per surface, in definition order. Use 1..16 uniform segments, a pair [U,V] in 1..128 or auto for a shared angular grid on closed skins. The mesh welds coincident positions. Each chart retains its local indices, UV pairs in the original domain, requested grid and welded seam flags. Concatenating the chart corners follows the global index order, even with repeated face IDs. C0 knots may add lines. With a pair or auto, a connected closed shell can be reoriented, with changed charts marked flippedForClosure. A scalar retains the authored winding. Up to 20000 triangles. The sampled mesh does not certify a solid or a deviation bound.',
  ],
  nurbs_extract_bezier: [
    'Extract rational Bézier spans and assembly matrices',
    'Supply a 2D or 3D curve, or a tensor surface. Returns clamped elements in the original parameters including one period for wrapped axes. Multiply the homogeneous poles starting at first by each matrix. Shape gives U and V counts, V varies fastest. Pass next as offset until null. Up to 256 elements per page. Three-dimensional results can go directly to nurbs_export_step_splines.',
  ],
  nurbs_derivatives: [
    'Evaluate one-sided NURBS derivatives and normals',
    'Choose left or right at repeated knots. Auto uses the right span except at the upper bound. Curve results use values[sample][order]. Surface results use values[sample][du][dv] through total order 16, up to 8192 vectors per request. Normals use Su × Sv and return null on a singular chart. Only periodic axes admit outward limits at endpoints.',
  ],
  nurbs_export_step_splines: [
    'Write a set of free NURBS curves or patches to STEP AP242',
    'Supply 1 to 256 3D curves or full-domain tensor product surfaces in mm, up to 60000 poles. Preserves the knots and positive weights in a wireframe or a bounded surface set. No topology is added. Choose mm, cm, m or in for file coordinates.',
  ],
  nurbs_import_step_splines: [
    'Read a bounded STEP spline set',
    'Returns 3D NURBS curves or rectangular patches in mm. Applies partial and reversed trims by knot insertion and axis reversal. The basisWindows array retains the directed U and V limits. Use brep_exchange_import for solids.',
  ],
  brep_step_pmi: [
    'Read or add AP242 tolerances, dimensions, datum references and vector frames',
    'Use read with STEP text for faceIds, semantic tolerances, ordered datums and diagnostics in mm. With annotate supply tolerances for a single part. With dimension supply sizes of faces. The nominal value is measured on the body, deviations are optional, and toFaceId is the other end of a distance or an angle. With presentation supply heightMm and one layout per tolerance and datum feature entity. These return new STEP text after checking geometry and bindings. Does not measure compliance.',
  ],
  brep_nurbs_import_step_lod0: [
    'Read display triangles from STEP AP242',
    'Returns millimetre meshes, per-face ranges and normals, exact topology links and diagnostics for shells, solids and surface sets. Indices start at zero. Exact geometry remains authoritative.',
  ],
  brep_nurbs_export_step_lod0: [
    'Export one AP242 display replica',
    'Pass STEP text and the shellEntityId returned by brep_nurbs_import_step_lod0. Writes an independent triangle representation in millimetres. Refuses replicas with external exact geometry links.',
  ],
  brep_nurbs_step_lod0_hausdorff_estimate: [
    'Compare an AP242 display mesh with a reference mesh',
    'Both meshes need flat XYZ positions and zero-based triangle indices in the same units. The method samples both meshes at vertices, edge midpoints and triangle centres. The result is an estimate with no certified upper bound.',
  ],
  brep_export_step_assembly: [
    'Write shared STEP parts and their placements',
    'Supply closed part definitions in millimetres and 1 to 256 occurrences. Each occurrence uses a zero-based definition index and a row-major 4 by 4 transform with orthogonal axes and translation in millimetres. Every definition must be placed. To write a hierarchy, give groups and one nullable zero-based group index per occurrence in parents. Optional colours then holds one null or named [0,1] RGB value per occurrence.',
  ],
  brep_import_step_assembly: [
    'Read shared STEP definitions and placements',
    'Returns a validated model once per definition. Occurrences reference zero-based indices and row-major transforms. Translations and geometry are in millimetres.',
  ],
  nurbs_trimmed_moments: [
    'Enclose integrals over curved UV boundaries',
    'Closed chains of clamped 2D NURBS, outer counterclockwise and holes clockwise. Returns signed flux about origin, counted by winding. The four maximum widths apply to area, volume flux, first and second moments. Second moments are xx, yy, zz, xy, xz, yz. A single open patch does not define a volume.',
  ],
  brep_extract_body: [
    'Select a closed component by zero-based body index',
    'Keeps its cavity shells, topology identifiers, local tolerances and sewn edges. Useful for inspecting an individual component of a multi-body Boolean result.',
  ],
  brep_mass_bounds: [
    'Enclose volume, area, centroid and central inertia',
    'Uses the oriented rational boundary and its full UV curves. The width target is relativeWidth multiplied by scaleMm to the power for each physical dimension. Check withinTolerance and audit.selfIntersectionComplete independently. A numerical enclosure alone does not authorize a topology change.',
  ],
  brep_make_primitive: [
    'Construct a closed NURBS solid',
    'Create a sphere, cylinder, cone, ring torus, gear, frustum or hollow tube with retained trims. Gear angles use degrees and bore denotes diameter. Use millimetres. The axis is a direction. Cylinder heights are signed distances from the origin. Frusta and tubes start at the origin. For a sphere, poleCharts selects the eight polar patches.',
  ],
  brep_direct_edit: [
    'Edit B-rep faces or find and remove features',
    'Use zero-based face, edge or vertex indices or their persistent IDs. merge-grid takes 2 to 64 faceIds forming complete rectangular groups. It preserves the tensor surfaces and records seam and knot checks. reface takes 1 to 64 faceIds of a body away and puts one face in each hole that they leave, whatever the number of its sides; join is best, smooth or sharp and report.filled names the new faces. resize-round gives rounds that the body has already another radius: name a face of each round, radiusMm 0 leaves sharp edges, connected (default true) also changes rounds joined through balls in corners; report.roundedEdges and report.keptEdges count the edges. tooth moves one interior control of a retained gear flank by offsetMm in the base XY plane. Pass the complete gear recipe and zero-based sector, flank (0 or 1) and pole in wire order. preserveTangents protects both endpoint jets. The changed profile is checked for intersections and nesting, without certifying involute accuracy or meshing. lighten cuts complete cells in prismatic stock along the given axis. Set both end skins to zero for through holes, one for blind pockets and both for closed cavities. Returns retained cap IDs, counts, cut depth, volume and area changes. split-face takes two vertices for every straight cut, on the outer wire or on holes, no vertex twice; together the cuts must divide the face. Untouched holes are preserved. join-faces takes a shared edge and removes the whole common boundary. split-edge uses the native curve parameter. join-edges removes a degree-two vertex and one incident edge. For a convex prism, blend takes parallel edges. Supply 1..8 positive Bernstein coefficients from first to last stored vertex. For round use radiiMm. For chamfer, g2 or g3 specify an incident face, firstMm on it and otherMm on the other face. Plane moves project the displacement onto the normal. Carrier moves and offsets edit the entire analytic support including its quadrant seams. Local offset preserves concentric wall thickness, strict refuses automatic expansion. Replace accepts a bounded surface or an analytic profile. A registered cylindrical or conical wall can change UV ranges, swap axes and reverse either axis without moving the world curves. Use rechart on any supported solid face with uRange, vRange and optional transpose. Endpoint pairs refer to output axes and may descend. Surface knots must map exactly. Set requireExactUv to false to admit rounded pcurve poles after continuous validation. Check roundedUvPoles and correspondences. Use canonicalize for an atomic repair with toleranceMm, areaDeltaCapMm2 per trimmed face, maxCandidates and maxAgreementCells. The healing report records conversions, model hashes and unchanged analytic carriers. For holes, pockets and rounds, recognize first, then remove the exact faceIds or use defeature with dryRun. Snap a selected face to a plane, cylinder or cone. Use simplify for a batch with planes, cylinders and cones switches, toleranceMm, maxRelativeVolumeDelta and maxReplacements (0..64). Steps carry stable face IDs. Replay on the original stock with a smaller limit to restore an earlier state.',
  ],
  brep_feature_history: [
    'Edit and verify a bore or ridge feature history',
    'Use create with kind (bore or ridge), stock and plan. Pass document and optionally the current B-rep to reject stale edits. Use replay for the selected revision, verify for all revisions, checkout with a zero-based cursor, undo, redo or revise with a new plan. Place takes a row-major 4 × 4 affine matrix and applies it to all revisions. The model is in world coordinates. The report and dimensions use local stock coordinates. Up to 32 revisions are supported.',
  ],
  brep_direct_history: [
    'Rebuild and edit the direct feature history of a solid',
    'Create with model. For commit, pass the previous document and a change. Append with a unique id, an edit and optional dependsOn. Revise uses stable IDs. Reorder uses a zero-based index. Suppression also skips dependent steps. Remove deletes a step from the tree. Undo, redo, replay and checkout use a document, with cursor for checkout. Pass current to reject a stale body. Place takes a row-major affine 4 by 4 matrix applied to every revision, preserving redo and local edit dimensions. The returned model is in world coordinates. Step inputs and reports remain local. The limit is 64 changes or 6 MiB.',
  ],
  brep_edge_chords: [
    'Bound the deviation of each B-rep edge from its polyline',
    'Use a positive edgeToleranceMm. Returns stable edge IDs, measured upper bounds and division counts in source order. To match opposite sides, pair zero-based edge indices in parallelPairs. Request includePoints for ordered samples and parameter values (up to 100000 points). Face interiors remain unverified.',
  ],
  brep_finish_bore: [
    'Round, chamfer or counterbore the ends of a through opening',
    'Use an affine-capped part on the Z axis from z=0. With cutHeightMm, first subtract a cylinder of boreRadiusMm. Otherwise the cylindrical wall must already match that radius. Specify bottom and top ends in order. An optional enclosed annular channel leaves a variable wall beneath the teeth. Read radialClearanceLowerMm and the ideal removal volumes. A step request returns the file instead of a model.',
  ],
  brep_ridge_corner: [
    'Blend 3 to 16 ridges at a convex vertex',
    'Use stock to make a roof over a strictly convex counterclockwise XY rim, round with a plan, or verify with the plan and saved model. An optional source for round and verify must match the stock. Give one normal-section radius per rim vertex and two increasing vertical drops from the apex, all in mm. trimToWalls permits clipped transitions. Smooth edges exclude wall stops. The volume is for the exact polynomial design.',
  ],
  brep_miter_shell: [
    'Hollow a solid with sharp wall junctions',
    'Use zero-based source B-rep face indices for openings. An empty list forms a closed cavity. Supports orthogonal arrangements, admitted convex planar bodies and recognized solids of revolution with planar cap openings. Inspect audit.selfIntersectionComplete separately.',
  ],
  brep_ruled_regions: [
    'Build and combine material between freeform surfaces',
    'Use 2..16 clamped positive surfaces on a common projection and 1..64 rules. Each rule uses zero-based first and second indices. between, betweenAbove and betweenBelow refer to two surfaces and optionally select a side of the first native normal. clipAbove and clipBelow refer to an earlier rule and a cutting surface. trim keeps an earlier result (first) inside a footprint (second). Supply footprints as {surface, outer, holes?} or {surface, center, axisU, axisV} for an ellipse in the native UV domain of a surface by index. Use simple polygons with disjoint strictly interior holes, at most 16 footprints and 128 vertices in total. union, difference, intersection and xor refer to two earlier rules. Only the last result is built. Reuse results to compose cuts without intersecting rounded intermediates.',
  ],
  brep_ruled_slice_regions: [
    'Section a composite body and keep both sides and both sheet regions',
    'Use the rules of brep_ruled_regions with 2..15 stock surfaces plus a separate cutting surface. The cutter is last in the reported maps and pcurves and cannot be referenced as an input to the material rules. Returns the same four models, region labels and unique common curves as brep_ruled_slice.',
  ],
  brep_ruled_slice: [
    'Slice a freeform solid and trim the cutting surface in one operation',
    'Pass a model of 1..7 complete ruled cells and a finite clamped positive NURBS cutter on the same projection, allowing independent knots, weights, orientation and domains. Below and above follow the native cutter normal Su cross Sv. Inside is the clipped sheet including coincident panels, outside its regularized complement. Returns the shared curves once and classifies each panel. An empty side is a valid result.',
  ],
  nurbs_ruled_partition: [
    'Divide a common NURBS footprint along rational intersection curves',
    'Use 2..16 clamped positive rational sections with a common projection. The kernel overlays independent knot grids and reports native pcurves and normalized chart maps. Resolves multiple rational graphs, crossings, tangencies, disjoint or nested interior ellipses, clipped conics, partial coincidences and rational or quadratic strip events. Supply optional footprints as {surface, outer, holes?} or {surface, center, axisU, axisV} in native UV on the indexed surface. Ellipses use center + axisU cos(t) + axisV sin(t). The output lists the footprint indices containing each panel. Returns counterclockwise outer loops, clockwise holes, adjacent panels, 3D lifts, sheet ranks on each edge and level groups in each panel. The axis is the solved coordinate. These rounded traces need independent lift and topology checks before solid editing.',
  ],
  brep_ruled_partition_boolean: [
    'Cut freeform solids meeting along curved seams',
    'Use complete outputs of brep_make_ruled_solid with a shared tolerance. Handles crossing graphs, shared patches and contacts on a common projection. Up to eight input bodies. Union, intersection, odd-occupancy XOR or subtraction of all later operands from the first. Keeps original cap surfaces, trims them, sews walls and checks continuous edge agreement. Intervals are local to each panel.',
  ],
  nurbs_ruled_stack: [
    'Prove the order of nested NURBS sections on common rulings',
    'Pass 2..32 clamped positive rational surfaces on the same knot and weight basis. Proves an embedded outer volume and exact alignment of every section, including nonconstant fractions along varying directions. Each level lists zero-based input indices. Identical caps share a level. Clearance is along each ruling at matched parameters. Refuses crossings, unresolved gaps and inconclusive embedding.',
  ],
  brep_make_ruled_solid: [
    'Make a solid between two freeform NURBS caps',
    'Pass surface and cap on the same continuous clamped positive rational basis, in mm. Retains both arbitrary knot domains, adds four exact ruled walls and checks the complete volume and edge lifts. The caps can be in either order. A constant normal distance is not assumed.',
  ],
  brep_ruled_boolean: [
    'Combine freeform solids on common rulings',
    'Use 2..16 outputs of brep_make_ruled_solid or previous nonempty ruled operations, up to 16 bodies with one tolerance. Rechecks every wall and both caps. The stack indexes consecutive cap pairs in operand and body order. Difference removes all later operands from the first. XOR keeps odd occupancy. Intervals use stack level indices. Coincident cap contact is regularized. Refuses transverse crossings.',
  ],
  nurbs_ruled_volume: [
    'Check whether the ruled volume between two NURBS surfaces is embedded',
    'Pass two clamped continuous 3D surfaces with the same positive rational basis. A signed orientation proves full rank and global injectivity including the boundary. A null orientation leaves the volume unresolved. Inspect unresolvedCell in the original UV coordinates. No distance or sewing claim is implied.',
  ],
  brep_thicken_surface: [
    'Close a rational Bézier patch with a displaced cap and ruled sides',
    'Use signed thickness in mm along the surface normal. The default requires a continuous normal displacement bound. Supply a cap with the original basis, or leave it null to generate one. Set requireSolid to true for a proven embedded solid. An inconclusive proof returns diagnostics and no model. With requireSolid omitted, a null normalToleranceMm requests sampled construction. Check stop, model and solidGeometryCertified.',
  ],
  brep_full_round: [
    'Construct and edit a rational Full Round body',
    'Use create with source and three ordered source face indices. Pass the returned document as history for restore, undo, redo, branch, rebase-source with source, reselect with three persistent faceIds, or regenerate-selection with revision and faceIds. Place takes a row-major 4 × 4 similarity matrix and rebuilds all revisions. Exchange returns a binary64 B-rep for brep_exchange_export after full trim validation. supportErrorUpperMm bounds the 3D curves and surfaces at corresponding normalized parameters. Keep the rational history for editing.',
  ],
  brep_move_with_clearance: [
    'Translate a solid along a path with continuous clearance checks',
    'Supply moving and fixed solids, a trajectory of 2..256 XYZ points or a clamped positive 3D NURBS curve of degree 1..12, and positive minimumMm. The displacement is C(t) minus its start, without rotation. Only clear returns the placed B-rep. Otherwise read certifiedUntil and the final unresolved interval. vertexParameter can identify a close pair at a specific parameter, never a guessed time of first contact.',
  ],
  brep_turn_with_clearance: [
    'Turn a solid about an axis with continuous clearance checks',
    'Supply moving and fixed solids, originMm and axis of the turn, a signed angleDeg of at most 3600, positive minimumMm and, for a screw motion, shiftMm: the shift by the end, growing in proportion to the angle. Only clear returns the turned B-rep, and then the gap holds at every angle on the way. Otherwise read certifiedUntilDeg and the final unresolved interval. Each interval was checked at its middle for the gap plus reachMm, the longest way of a point of the body to its ends.',
  ],
  brep_assemble_solids: [
    'Assemble placed solids with a verified minimum gap',
    'Supply 2..32 parts, each a placed single-body model or primitive. Preserve distinct bodies, part order and topology names, with remaps for collisions. Give positive minimumMm. All pairs share maxWork. Only clear returns a model. Otherwise inspect the zero-based blockingPair and the last entry in pairs. lowerMm is a bound for the complete assembly only. Input self-intersection coverage is separate.',
  ],
  brep_check_clearance: [
    'Check a minimum clearance between retained solids',
    'Give closed first and second models or primitives and a positive minimumMm. Only clear proves the required separation. A certified projection works for nonconvex solids. A toroidal envelope can also separate linked rings or a shaft from a ring. A radial envelope handles shafts in trimmed sleeves, including eccentric shafts. vertexBelowMinimum identifies a pair closer than requested. Inconclusive or workLimit leaves the gap open. The reported lower bound and sampled vertex upper bound need not coincide. Read inputSelfIntersectionComplete separately.',
  ],
  brep_solid_boolean: [
    'Combine retained solids with regularized Boolean operations',
    'Supply two closed B-reps or analytic primitive definitions. Difference retains the first solid outside the second. Separated linked rings can form one model with two bodies. For compound solids, independently interacting member pairs can be processed together. A verified radial gap also separates pins from trimmed sleeves. At a proven sphere contact, intersection and difference discard isolated points. An operation that would pinch the result at the contact returns BREP_NONMANIFOLD_CONTACT. The optional maxToleranceMm rejects a result whose entity tolerance exceeds the requested limit. A missing intersection or material proof returns an error.',
  ],
  brep_make_box: [
    'Construct a closed NURBS box',
    'Builds a retained six-face solid from opposite XYZ corners in millimetres. Use the returned model in sheet operations or continuous validation.',
  ],
  brep_make_uv_sheet: [
    'Build a trimmed NURBS sheet',
    'Supply UV regions with counterclockwise outer polygons and clockwise holes. Straight UV edges are lifted to rational 3D curves on the carrier.',
  ],
  brep_sample_loop: [
    'Sample both representations of a B-rep loop',
    'Select a face and optional loop by zero-based indices. Defaults to the outer boundary. Returns the original UV path, its lift and the 3D edge in face order with 1 to 64 intervals per use. The largest observed gap is a sample statistic. Use brep_validate_continuous for admission.',
  ],
  brep_route_face_pairs: [
    'Classify pairs of overlapping face bounds',
    'Use two retained models with up to 4096 face pairs. Returns candidates for common carrier work, tolerance arbitration and surface intersection. This diagnostic does not authorize a merge.',
  ],
  brep_partition_face: [
    'Split a polygonal UV face without changing its material',
    'Select a zero-based face index and 2 to 64 regions in its UV chart. Use counterclockwise outer loops and clockwise holes. The signed boundaries must cover the original face exactly once. Returns persistent parent and child identities.',
  ],
  brep_merge_faces: [
    'Remove internal seams between faces on a shared carrier',
    'Select 2 to 64 distinct zero-based face indices. Exact mode requires equivalent charts and complete, opposed seam curves. It preserves disconnected groups and their separate ancestry. Grid mode joins rectangular groups of adjacent tensor patches with matching first-order seams. It preserves holes, seam cuts and pole edges, returning each layout in U-fast order and the exact insertion count. Set maxWork up to 1000000 for grid mode. Bounded mode checks one connected group against the model tolerance, then replays the certificate at the specified atlas depth from 0 to 3.',
  ],
  brep_sheet_boolean: [
    'Trim a solid or split and combine finite sheets',
    'Use sheet then solid for splitSheetBySolid, trimSheetBySolid or subtractSheetBySolid. trimSolidBySheet keeps the negative side of the oriented sheet normal and requires full cap coverage. Use a convex planar stock, a box with a spanning height graph, or a sheet with straight UV boundaries and optional holes on the same projection as a ruled solid. The latter requires sheet tolerance at most the stock tolerance. Open sheet splits respect finite boundaries. Solid trimming rejects a cut missing any interior section. Sheet union, intersection and difference accept shared carriers or distinct co-oriented planar charts.',
  ],
  brep_repair_surface_seams: [
    'Repair missing surface domain at edge seams',
    'Extends clamped carriers to the existing pcurves. The physical extension cap must not exceed sewing tolerance. Edges, UV curves and topology identities are preserved. Returns the staged model only after continuous validation.',
  ],
  brep_validate_continuous: [
    'Check B-rep boundary agreement over full parameter intervals',
    'Validates topology and each edge against its surface lift. Optionally integrate area, volume, centroid and inertia for a closed solid. This boundary check alone does not prove the absence of self-intersections.',
  ],
}

async function resolveOperands(args: Record<string, unknown>) {
  for (const key of ['definitions', 'operands']) {
    const group = args[key]
    if (!Array.isArray(group)) continue
    const resolved = [...group]
    for (const [index, item] of group.entries()) {
      const parsed = brepSourceInputSchema.safeParse(item)
      if (parsed.success) resolved[index] = await resolveBrepFromInput(parsed.data)
    }
    args[key] = resolved
  }
  for (const key of ['model', 'first', 'second', 'source']) {
    const parsed = brepSourceInputSchema.safeParse(args[key])
    if (parsed.success) args[key] = await resolveBrepFromInput(parsed.data)
  }
}

async function invoke(name: Name, input: Record<string, unknown>, signal?: AbortSignal): Promise<object> {
  let operation: string = name
  let args = { ...input }
  if (name === 'cad_parse_quantity') {
    const field = input as z.infer<typeof inputs.cad_parse_quantity>
    await warmGeometryKernel()
    const result = parseDocumentQuantity(field.text, field)
    if (!result.valid) throw new InvalidToolInputError('Invalid CAD quantity (' + result.reason + ').')
    const { kind } = field
    const unit = kind === 'length' ? 'mm' : kind === 'angle' ? 'deg' : null
    return outputs.cad_parse_quantity.parse({
      value: result.value,
      kind,
      unit,
      displayValue: displayQuantity(result.value, kind, field.unit),
      displayUnit: kind === 'length' ? field.unit : unit,
    })
  }
  if (name === 'nurbs_intersect') {
    const { kind, ...query } = input.query as z.infer<typeof inputs.nurbs_intersect>['query']
    operation = 'brep_intersect_' + kind
    args = { ...query, options: input.options }
  } else if (name === 'nurbs_section_trace') {
    const { action, fraction, trace } = input as z.infer<typeof inputs.nurbs_section_trace>
    if ((action === 'evaluate') !== (fraction !== undefined)) {
      throw new InvalidToolInputError('Only evaluate requires a fraction.')
    }
    operation = 'brep_intersection_trace_' + action
    args = { fraction, trace }
  }
  if (name === 'brep_full_round' && args.action === 'exchange') args.maxCells ??= 100000
  await resolveOperands(args)
  const value = await runCadKernel(operation, args, signal)
  const schema: z.ZodType<object> = outputs[name]
  return schema.parse(name === 'nurbs_section_trace' ? { value } : value)
}

export function registerCadKernelTools(server: McpServer): void {
  for (const name of Object.keys(inputs) as Name[]) {
    const [title, description] = descriptions[name]
    const inputSchema: z.ZodObject = inputs[name]
    const outputSchema: z.ZodType<object> = outputs[name]
    server.registerTool(
      name,
      {
        title,
        description,
        inputSchema,
        outputSchema: toolOutputSchema(outputSchema),
        annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
      },
      async (input, context) => {
        try {
          return textResult(await invoke(name, input, context.mcpReq.signal))
        } catch (error) {
          return errorResult(error)
        }
      },
    )
  }
}
