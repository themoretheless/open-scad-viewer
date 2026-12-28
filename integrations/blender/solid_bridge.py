"""Update a dedicated Blender collection from an openscad-viewer mesh snapshot."""
import array
import hashlib
import math
import json
import re
import uuid
from pathlib import Path
from bpy_extras.io_utils import ExportHelper, ImportHelper
from mathutils import Matrix
import bpy

bl_info = {'name': 'Solid Snapshot Bridge', 'author': 'OpenSCAD Viewer',
           'version': (0, 3, 0), 'blender': (4, 0, 0), 'category': 'Import-Export'}

SCHEMA = 'openscad-viewer/blender-1'
PROJECT = 'osv_project_id'
BODY = 'osv_body_id'
MESH = 'osv_source_mesh'
LOCAL = 'osv_local_mesh'
EXACT = 'osv_exact'
RETURN_SCHEMA = 'openscad-viewer/blender-return-1'
# What the application stores in one body.
MAX_POSITIONS = 3 * 750_000
MAX_INDICES = 3 * 250_000
MAX_BYTES = 64_000_000


def validate(payload):
    if not isinstance(payload, dict):
        raise ValueError('Expected a snapshot object')
    if payload.get('schema') != SCHEMA or payload.get('units') != 'mm':
        raise ValueError('Expected an openscad-viewer Blender snapshot in millimetres')
    project = payload.get('projectId')
    if not isinstance(project, str) or not project.strip() or len(project) > 100:
        raise ValueError('Invalid project identity')
    bodies = payload.get('bodies')
    if not isinstance(bodies, list) or len(bodies) > 1200:
        raise ValueError('Invalid body list')
    ids = set()
    for body in bodies:
        if not isinstance(body, dict):
            raise ValueError('Expected a body object')
        identity = body.get('id')
        if not isinstance(identity, str) or not identity or identity in ids:
            raise ValueError('Body IDs must be unique nonempty strings')
        ids.add(identity)
        if not isinstance(body.get('name'), str) or len(body['name']) > 100:
            raise ValueError('Invalid body name')
        material = body.get('material')
        if material is not None:
            if (not isinstance(material, dict) or not isinstance(material.get('name'), str)
                    or not 1 <= len(material['name']) <= 100
                    or not isinstance(material.get('color'), str)
                    or not re.fullmatch(r'#[0-9a-fA-F]{6}', material['color'])):
                raise ValueError('Invalid source material')
            for key in ('metallic', 'roughness'):
                if key in material and (type(material[key]) not in (int, float)
                        or not math.isfinite(material[key]) or not 0 <= material[key] <= 1):
                    raise ValueError('Invalid source material parameter')
        mesh = body.get('mesh')
        if not isinstance(mesh, dict):
            raise ValueError('Expected a mesh object')
        positions, indices = mesh.get('positions'), mesh.get('indices')
        if not isinstance(positions, list) or not 9 <= len(positions) <= MAX_POSITIONS or len(positions) % 3:
            raise ValueError('Invalid positions')
        if any(type(x) not in (int, float) or not math.isfinite(x) or abs(x) > 1e6 for x in positions):
            raise ValueError('Invalid coordinates')
        if not isinstance(indices, list) or not 3 <= len(indices) <= MAX_INDICES or len(indices) % 3:
            raise ValueError('Invalid triangles')
        if any(type(i) is not int or i < 0 or i >= len(positions)//3 for i in indices):
            raise ValueError('Invalid vertex index')
    return project, bodies


def create_source_material(source):
    material = bpy.data.materials.new(source['name'])
    material.use_nodes = True
    shader = next(n for n in material.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
    srgb = [int(source['color'][i:i+2], 16) / 255 for i in (1, 3, 5)]
    linear = [c / 12.92 if c <= .04045 else ((c + .055) / 1.055) ** 2.4 for c in srgb]
    color = (*linear, 1.)
    shader.inputs['Base Color'].default_value = color
    shader.inputs['Metallic'].default_value = source.get('metallic', 0.)
    shader.inputs['Roughness'].default_value = source.get('roughness', .5)
    material.diffuse_color = color
    material.metallic = source.get('metallic', 0.)
    material.roughness = source.get('roughness', .5)
    return material


def own_edits(obj):
    """What of the user's work on this mesh a replacement would lose, or None."""
    if obj.vertex_groups or obj.data.shape_keys:
        return 'Vertex groups and shape keys require an independent copy before updating'
    mesh = obj.data
    if mesh.animation_data:
        return 'Animated mesh data requires an independent copy before updating'
    if mesh.uv_layers or mesh.color_attributes or mesh.get('user_metadata'):
        return 'UVs and mesh metadata require an independent copy before updating'
    allowed = {'position', '.edge_verts', '.corner_vert', '.corner_edge',
               '.select_vert', '.select_edge', '.select_poly', 'sharp_face'}
    if mesh.has_custom_normals or any(p.use_smooth for p in mesh.polygons):
        return 'Custom normals and smooth shading require an independent copy before updating'
    if any(a.name not in allowed for a in mesh.attributes) or len(mesh.materials) > 1 or mesh.keys():
        return 'Mesh attributes and multiple material slots require an independent copy before updating'
    return None


def mesh_digest(mesh):
    return hashlib.sha256(json.dumps([mesh['positions'], mesh['indices']]).encode()).hexdigest()


def local_digest(mesh):
    """Tells whether a mesh was edited here since it came from the application."""
    points = array.array('f', bytes(12 * len(mesh.vertices)))
    corners = array.array('i', bytes(4 * len(mesh.loops)))
    sizes = array.array('i', bytes(4 * len(mesh.polygons)))
    mesh.vertices.foreach_get('co', points)
    mesh.loops.foreach_get('vertex_index', corners)
    mesh.polygons.foreach_get('loop_total', sizes)
    # Adding zero makes both signs of zero the same.
    points = array.array('f', [value + 0. for value in points])
    return hashlib.sha256(points.tobytes() + corners.tobytes() + sizes.tobytes()).hexdigest()


def update_scene(payload, update_materials=False, following=False, scene=None):
    """Replace the geometry of the project's objects.

    While following a file, bodies whose geometry is the same are left alone and an object
    with edits that would be lost keeps its mesh; otherwise such an object refuses the update.
    """
    project, bodies = validate(payload)
    scene = scene or bpy.context.scene
    if bpy.context.mode != 'OBJECT':
        raise ValueError('Switch Blender to Object Mode before updating')
    collections = [c for c in bpy.data.collections if c.get(PROJECT) == project]
    if len(collections) > 1:
        raise ValueError('Duplicate bridge project collections')
    if collections and (collections[0].library or collections[0].override_library):
        raise ValueError('Bridge collection must be local and editable')
    unit_scale = scene.unit_settings.scale_length
    if not math.isfinite(unit_scale) or unit_scale <= 0:
        raise ValueError('Scene unit scale must be positive and finite')
    existing = {}
    for obj in bpy.data.objects:
        if obj.get(PROJECT) != project:
            continue
        identity = obj.get(BODY)
        if not isinstance(identity, str) or not identity:
            raise ValueError('Bridge object is missing its body identity')
        if identity in existing:
            raise ValueError('Duplicate bridge body identity in Blender')
        if obj.type != 'MESH' or obj.library or obj.override_library or obj.data.library or obj.data.override_library:
            raise ValueError('Bridge objects must be local meshes')
        reason = None if following else own_edits(obj)
        if reason:
            raise ValueError(reason)
        existing[identity] = obj
    present = {body['id'] for body in bodies}
    digests = {body['id']: mesh_digest(body['mesh']) for body in bodies}
    kept = {}
    if following:
        changed = []
        for body in bodies:
            obj = existing.get(body['id'])
            if obj is not None and obj.get(MESH) == digests[body['id']]:
                obj[EXACT] = body.get('exact') is True
                obj['osv_source_name'] = body['name']
                obj['osv_missing_from_source'] = False
                continue
            reason = own_edits(obj) if obj is not None else None
            if reason:
                kept[obj.name] = reason
            else:
                changed.append(body)
        bodies = changed
    # Construct and validate all replacement meshes before touching existing objects.
    staged = []
    staged_materials = []
    try:
        for body in bodies:
            mesh = bpy.data.meshes.new(body['name'] + ' · Solid')
            staged.append((body, mesh))
            p, ix = body['mesh']['positions'], body['mesh']['indices']
            mesh.from_pydata([p[i:i+3] for i in range(0, len(p), 3)], [],
                             [ix[i:i+3] for i in range(0, len(ix), 3)])
            if mesh.validate():
                raise ValueError('Blender repaired invalid mesh data; update refused')
            mesh.update()
            if (body['id'] not in existing or update_materials) and body.get('material') is not None:
                material = create_source_material(body['material'])
                staged_materials.append(material)
                mesh.materials.append(material)
    except Exception:
        for _, mesh in staged:
            bpy.data.meshes.remove(mesh)
        for material in staged_materials:
            bpy.data.materials.remove(material)
        raise
    collection = collections[0] if collections else bpy.data.collections.new('Solid · ' + project)
    if not collections:
        collection[PROJECT] = project
        scene.collection.children.link(collection)
    for body, mesh in staged:
        obj = existing.get(body['id'])
        if obj is None:
            obj = bpy.data.objects.new(body['name'], mesh)
            obj[PROJECT], obj[BODY] = project, body['id']
            obj.scale = (0.001 / unit_scale,) * 3
            collection.objects.link(obj)
        else:
            old = obj.data
            # Preserve Blender materials unless source refresh was explicitly selected.
            if not update_materials:
                for material in old.materials:
                    mesh.materials.append(material)
            obj.data = mesh
            if old.users == 0:
                bpy.data.meshes.remove(old)
        obj['osv_source_name'] = body['name']
        obj['osv_missing_from_source'] = False
        obj[MESH] = digests[body['id']]
        obj[LOCAL] = local_digest(mesh)
        obj[EXACT] = body.get('exact') is True
    # Missing bodies are marked, not destroyed: their animation/modifiers may be valuable.
    for identity, obj in existing.items():
        if identity not in present:
            obj['osv_missing_from_source'] = True
    return {'updated': len(staged), 'missing': len(set(existing) - present), 'kept': kept}


def to_millimetres(obj, scene):
    """The object's place as a matrix that takes its mesh to millimetres of the document."""
    unit = scene.unit_settings.scale_length * 1000
    return Matrix.Diagonal((unit, unit, unit, 1.)) @ obj.matrix_world


def keeps_shape(place):
    """A rotation with a uniform scale: the application can move an exact body that way."""
    columns = [place.col[i].to_3d() for i in range(3)]
    size = sum(c.length for c in columns) / 3
    return size > 0 and place.determinant() > 0 and all(
        abs(columns[i].dot(columns[j]) / size ** 2 - (i == j)) < 1e-5 for i in range(3) for j in range(3))


def source_of(material):
    """Name, colour, metallic and roughness of a Principled material."""
    if material is None or not material.node_tree:
        return None
    shader = next((n for n in material.node_tree.nodes if n.type == 'BSDF_PRINCIPLED'), None)
    if shader is None:
        return None
    linear = [min(max(c, 0.), 1.) for c in shader.inputs['Base Color'].default_value[:3]]
    srgb = [c * 12.92 if c <= .0031308 else 1.055 * c ** (1 / 2.4) - .055 for c in linear]
    return {'name': material.name[:100], 'color': '#' + ''.join(f'{round(c * 255):02x}' for c in srgb),
            'metallic': round(min(max(shader.inputs['Metallic'].default_value, 0.), 1.), 6),
            'roughness': round(min(max(shader.inputs['Roughness'].default_value, 0.), 1.), 6)}


def return_objects(objects, scene, write):
    """Send places and meshes of the objects back.

    What was sent becomes the object's own mesh, so that the scene looks the same and the next
    version from the application does not move the object a second time.
    """
    if bpy.context.mode != 'OBJECT':
        raise ValueError('Switch Blender to Object Mode before sending')
    objects = [obj for obj in objects if obj.type == 'MESH']
    if not objects:
        raise ValueError('Select the mesh objects to send')
    projects = {obj[PROJECT] for obj in objects if obj.get(PROJECT)} or {
        c[PROJECT] for c in bpy.data.collections if c.get(PROJECT)}
    if len(projects) != 1:
        raise ValueError('Import a snapshot of the project first' if not projects
                         else 'Select objects of one Solid project')
    project = projects.pop()
    bodies, sent = [], []
    for obj in objects:
        if obj.library or obj.override_library or obj.data.library or obj.data.override_library:
            raise ValueError(f'{obj.name}: only local objects can be sent')
        if obj.modifiers:
            raise ValueError(f'{obj.name}: apply or remove the modifiers first')
        if obj.data.shape_keys:
            raise ValueError(f'{obj.name}: apply the shape keys first')
        if obj.parent or obj.constraints or obj.animation_data:
            raise ValueError(f'{obj.name}: clear its parent, constraints and animation first')
        place = to_millimetres(obj, scene)
        known = obj.get(PROJECT) == project and isinstance(obj.get(BODY), str)
        if known and LOCAL not in obj:
            raise ValueError(f'{obj.name}: update it from Solid once before sending')
        edited = not known or obj[LOCAL] != local_digest(obj.data)
        if not edited and keeps_shape(place):
            moved = max(abs(place[i][j] - (i == j)) for i in range(3) for j in range(3)) > 1e-6
            if not moved and max(abs(place[i][3]) for i in range(3)) <= 1e-6:
                continue
            points = [v.co for v in obj.data.vertices]
            bodies.append({'id': obj[BODY], 'name': obj.name,
                           'from': [pick(p[i] for p in points) for pick in (min, max) for i in range(3)],
                           'place': [list(row) for row in place]})
            sent.append((obj, place, obj[BODY]))
            continue
        mesh = obj.data
        mesh.calc_loop_triangles()
        points = [place @ v.co for v in mesh.vertices]
        flip = place.determinant() < 0
        triangles = [t.vertices[::-1] if flip else t.vertices for t in mesh.loop_triangles]
        if not triangles:
            raise ValueError(f'{obj.name}: it has no faces')
        if 3 * len(points) > MAX_POSITIONS or 3 * len(triangles) > MAX_INDICES:
            raise ValueError(f'{obj.name}: more than 250,000 triangles')
        # An exact body cannot take a mesh: the edited one goes beside it as a new body.
        identity = obj[BODY] if known and not obj.get(EXACT) else str(uuid.uuid4())
        body = {'id': identity, 'name': obj.name,
                'mesh': {'positions': [round(x, 6) for p in points for x in p],
                         'indices': [i for t in triangles for i in t]}}
        material = source_of(mesh.materials[0]) if len(mesh.materials) == 1 else None
        if material:
            body['material'] = material
        bodies.append(body)
        sent.append((obj, place, identity))
    if not bodies:
        raise ValueError('Nothing has changed in the selected objects')
    text = json.dumps({'schema': RETURN_SCHEMA, 'units': 'mm', 'projectId': project, 'bodies': bodies})
    if len(text) > MAX_BYTES:
        raise ValueError('The selected objects exceed 64 MB')
    write(text)
    scale = 0.001 / scene.unit_settings.scale_length
    for obj, place, identity in sent:
        if obj.data.users > 1:
            obj.data = obj.data.copy()
        obj.data.transform(place)
        if place.determinant() < 0:
            obj.data.flip_normals()
        obj.data.update()
        obj.matrix_world = Matrix.Diagonal((scale, scale, scale, 1.))
        if identity != obj.get(BODY):
            obj[EXACT] = False
        obj[PROJECT], obj[BODY] = project, identity
        obj[LOCAL] = local_digest(obj.data)
        if MESH in obj:
            del obj[MESH]
    return {'moved': sum('place' in b for b in bodies), 'meshes': sum('mesh' in b for b in bodies)}


def read_snapshot(path):
    if path.stat().st_size > MAX_BYTES:
        raise ValueError('Snapshot exceeds 64 MB')
    return json.loads(path.read_text(encoding='utf-8'))


class Link:
    """The file being followed. The application replaces it after every change."""
    INTERVAL = 0.25

    def __init__(self):
        self.stop()

    def stop(self):
        self.path = self.scene = self.seen = self.applied = None
        self.status = ''

    def start(self, path, scene):
        self.stop()
        self.path, self.scene = Path(path), scene.name
        self.status = 'Waiting for the file'

    def poll(self):
        """One look at the file; tells whether the scene was changed."""
        if self.path is None:
            return False
        scene = bpy.data.scenes.get(self.scene)
        if scene is None:
            self.stop()
            return False
        try:
            stat = self.path.stat()
        except OSError:
            self.status = 'Waiting for the file'
            return False
        state = (stat.st_mtime_ns, stat.st_size)
        # A file that is still being written differs at the next look.
        settled, self.seen = state == self.seen, state
        if not settled or state == self.applied:
            return False
        if bpy.context.scene != scene:
            self.status = f'Waiting for the scene {scene.name}'
            return False
        if bpy.context.mode != 'OBJECT':
            self.status = 'Waiting for Object Mode'
            return False
        if bpy.app.is_job_running('RENDER'):
            self.status = 'Waiting for the render'
            return False
        self.applied = state
        try:
            result = update_scene(read_snapshot(self.path), following=True, scene=scene)
        except (ValueError, OSError, TypeError, AttributeError) as error:
            self.status = f'Not updated: {error}'
            return False
        self.status = f"Up to date: {result['updated']} changed, {result['missing']} missing"
        for name, reason in result['kept'].items():
            self.status += f'. {name} kept its mesh: {reason}'
        return result['updated'] > 0


link = Link()


def tick():
    if link.path is None:
        return None
    before = link.status
    if link.poll():
        try:
            bpy.ops.ed.undo_push(message='Solid update')
        except RuntimeError:
            pass
    if link.status != before:
        for window in bpy.context.window_manager.windows:
            for area in window.screen.areas:
                if area.type == 'VIEW_3D':
                    area.tag_redraw()
    return Link.INTERVAL


@bpy.app.handlers.persistent
def forget_link(*_):
    """Another file was opened: its scene did not ask for these updates."""
    link.stop()


class SOLID_OT_follow_snapshot(bpy.types.Operator, ImportHelper):
    bl_idname = 'scene.solid_follow'
    bl_label = 'Follow Solid File'
    bl_description = 'Update the objects of this project whenever the application saves the file'
    filename_ext = '.osv-blender.json'
    filter_glob: bpy.props.StringProperty(default='*.osv-blender.json;*.json', options={'HIDDEN'})

    def execute(self, context):
        link.start(self.filepath, context.scene)
        if not bpy.app.timers.is_registered(tick):
            bpy.app.timers.register(tick, first_interval=Link.INTERVAL)
        return {'FINISHED'}


class SOLID_OT_stop_following(bpy.types.Operator):
    bl_idname = 'scene.solid_stop_following'
    bl_label = 'Stop Following'
    bl_description = 'Leave the objects as they are'

    def execute(self, context):
        link.stop()
        return {'FINISHED'}


class SOLID_OT_send_back(bpy.types.Operator, ExportHelper):
    bl_idname = 'export_scene.solid_return'
    bl_label = 'Send Selected to Solid'
    bl_description = 'Save the places and meshes of the selected objects for the application'
    bl_options = {'REGISTER', 'UNDO'}
    filename_ext = '.osv-return.json'
    filter_glob: bpy.props.StringProperty(default='*.osv-return.json', options={'HIDDEN'})

    def execute(self, context):
        try:
            result = return_objects(context.selected_objects, context.scene,
                                    lambda text: Path(self.filepath).write_text(text, encoding='utf-8'))
        except (ValueError, OSError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        self.report({'INFO'}, f"Sent {result['moved']} places and {result['meshes']} meshes. "
                              "In Solid: File, Take changes from Blender")
        return {'FINISHED'}


class SOLID_PT_link(bpy.types.Panel):
    bl_label = 'Solid Link'
    bl_space_type = 'VIEW_3D'
    bl_region_type = 'UI'
    bl_category = 'Solid'

    def draw(self, context):
        layout = self.layout
        if link.path is None:
            layout.operator(SOLID_OT_follow_snapshot.bl_idname, icon='LINKED')
            layout.operator(SOLID_OT_send_back.bl_idname, icon='EXPORT')
            return
        layout.label(text=link.path.name, icon='FILE_REFRESH')
        for line in re.findall(r'.{1,38}(?:\s|$)', link.status):
            layout.label(text=line.strip())
        layout.operator(SOLID_OT_stop_following.bl_idname, icon='UNLINKED')
        layout.operator(SOLID_OT_send_back.bl_idname, icon='EXPORT')


class SOLID_OT_import_snapshot(bpy.types.Operator, ImportHelper):
    bl_idname = 'import_scene.solid_snapshot'
    bl_label = 'Update Solid Snapshot'
    bl_options = {'REGISTER', 'UNDO'}
    update_materials: bpy.props.BoolProperty(
        name='Update materials from Solid', default=False,
        description='Replace material slots on imported objects; clear them when the source has no material. Shared Blender materials remain unchanged')
    filename_ext = '.osv-blender.json'
    filter_glob: bpy.props.StringProperty(default='*.osv-blender.json', options={'HIDDEN'})

    def execute(self, context):
        try:
            result = update_scene(read_snapshot(Path(self.filepath)), self.update_materials)
        except (ValueError, OSError, TypeError, AttributeError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        self.report({'INFO'}, f"Updated {result['updated']} bodies; {result['missing']} missing")
        return {'FINISHED'}


def import_menu(self, context):
    self.layout.operator(SOLID_OT_import_snapshot.bl_idname, text='Solid Snapshot (.osv-blender.json)')


CLASSES = (SOLID_OT_import_snapshot, SOLID_OT_follow_snapshot, SOLID_OT_stop_following, SOLID_OT_send_back,
           SOLID_PT_link)


def register():
    for item in CLASSES:
        bpy.utils.register_class(item)
    bpy.types.TOPBAR_MT_file_import.append(import_menu)
    bpy.app.handlers.load_pre.append(forget_link)


def unregister():
    link.stop()
    if bpy.app.timers.is_registered(tick):
        bpy.app.timers.unregister(tick)
    bpy.app.handlers.load_pre.remove(forget_link)
    bpy.types.TOPBAR_MT_file_import.remove(import_menu)
    for item in reversed(CLASSES):
        bpy.utils.unregister_class(item)


if __name__ == '__main__':
    register()
