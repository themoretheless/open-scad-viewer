import { execFile } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { InvalidToolInputError } from '../publicError'

const root = fileURLToPath(new URL('../../../', import.meta.url))
const binary = fileURLToPath(
  new URL(
    '../../../crates/target/debug/osv-cad-kernel' + (process.platform === 'win32' ? '.exe' : ''),
    import.meta.url,
  ),
)
const unavailable = () =>
  new InvalidToolInputError('Local CAD kernel is unavailable.', {
    code: 'capability_unavailable',
    nextAction: 'Run npm run build:cad-kernel in the viewer checkout.',
  })
const cancelled = () => new InvalidToolInputError('CAD operation cancelled.', { code: 'cancelled' })
let active = 0

/** One bounded request per process. Only the trusted handler selects the
 * operation. Model payloads never become paths, command lines or scripts. */
export async function runCadKernel(
  operation: string,
  input: Record<string, unknown>,
  signal?: AbortSignal,
): Promise<unknown> {
  if (signal?.aborted) throw cancelled()
  if (active >= 2) throw new InvalidToolInputError('Two CAD operations are already active.', { code: 'server_busy' })
  // The traced solver also checks the two chart subdivisions and the
  // correspondence of every retained edge. Cancellation remains immediate.
  const timeout = [
    'brep_full_round',
    'brep_direct_edit',
    'brep_direct_history',
    'brep_feature_history',
    'brep_edge_chords',
    'brep_finish_bore',
    'brep_exchange_import',
    'brep_exchange_export',
    'brep_make_primitive',
    'brep_ridge_corner',
    'brep_miter_shell',
    'brep_thicken_surface',
    'nurbs_reduce_revolved_surface',
    'nurbs_ruled_partition',
    'brep_ruled_partition_boolean',
    'brep_ruled_slice',
    'brep_ruled_regions',
    'brep_ruled_slice_regions',
    'nurbs_ruled_stack',
    'brep_make_ruled_solid',
    'brep_ruled_boolean',
    'nurbs_ruled_volume',
    'brep_graph_boolean',
    'brep_graph_snapshot',
    'brep_move_with_clearance',
    'brep_turn_with_clearance',
    'brep_assemble_solids',
    'brep_check_clearance',
    'brep_solid_boolean',
    'brep_intersect_revolution_walls',
    'nurbs_export_step_splines',
    'nurbs_import_step_splines',
    'nurbs_analytic_section',
    'nurbs_quadratic_contacts',
    'nurbs_patches_tessellate',
    'nurbs_surface_self_intersection_audit',
    'nurbs_surface_iso_self_intersection_audit',
  ].includes(operation)
    ? 120000
    : 30000
  const payload = JSON.stringify({ ...input, op: operation })
  if (Buffer.byteLength(payload) > 4 * 1024 * 1024) {
    throw new InvalidToolInputError('CAD request exceeds 4 MiB.', { code: 'artifact_too_large' })
  }
  active++
  try {
    return await new Promise((resolve, reject) => {
      const child = execFile(
        binary,
        [],
        {
          cwd: root,
          shell: false,
          windowsHide: true,
          encoding: 'utf8',
          maxBuffer: 16 * 1024 * 1024,
          timeout,
          killSignal: 'SIGKILL',
          env: { SYSTEMROOT: process.env.SYSTEMROOT ?? '' },
        },
        (err, stdout) => {
          signal?.removeEventListener('abort', abort)
          if (signal?.aborted) return reject(cancelled())
          if (err) {
            if (err.code === 'ENOENT' || err.code === 'EACCES') return reject(unavailable())
            if (err.code === 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER') {
              return reject(new InvalidToolInputError('CAD response exceeds 16 MiB.', { code: 'artifact_too_large' }))
            }
            if (err.killed)
              return reject(
                new InvalidToolInputError(`CAD operation exceeded ${timeout / 1000} seconds.`, {
                  code: 'deadline_exceeded',
                }),
              )
            return reject(new Error('The local CAD process failed.'))
          }
          try {
            const result: unknown = JSON.parse(stdout)
            if (!result || typeof result !== 'object' || !('ok' in result)) throw new Error('Missing CAD envelope')
            if (result.ok === true && 'value' in result) return resolve(result.value)
            if (result.ok === false && 'error' in result) {
              const problem = result.error
              if (
                problem &&
                typeof problem === 'object' &&
                'code' in problem &&
                'message' in problem &&
                typeof problem.code === 'string' &&
                typeof problem.message === 'string'
              ) {
                return reject(
                  new InvalidToolInputError(`${problem.code}: ${problem.message}`, {
                    code: /BUDGET|RESOURCE_LIMIT/.test(problem.code) ? 'quota_exceeded' : 'invalid_geometry',
                  }),
                )
              }
            }
            throw new Error('Invalid CAD envelope')
          } catch {
            reject(new Error('The local CAD process emitted an invalid response.'))
          }
        },
      )
      const abort = () => child.kill('SIGKILL')
      signal?.addEventListener('abort', abort, { once: true })
      if (signal?.aborted) abort()
      child.stdin?.on('error', () => {
        /* The exit callback reports early shutdown. */
      })
      child.stdin?.end(payload)
    })
  } finally {
    active--
  }
}
