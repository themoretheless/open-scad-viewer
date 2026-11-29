import assert from 'node:assert/strict'
import path from 'node:path'

export async function checkSolidPublication({
  waitSolidFinished,
  page,
  file,
  solid,
  download,
  entry,
  sha,
  gpuBackend,
  directory,
  openSource,
  source,
  load,
  build,
  toSolid,
  bodyBoundaryMode,
}) {
  await waitSolidFinished()
  assert.equal(
    await page.locator('.message.error').count(),
    0,
    `${file}: ${(await page.locator('.message.error').allTextContents()).join(' ')}`,
  )
  await page.waitForFunction(() => document.querySelector('main.main')?.inert === true, {}, { timeout: 120000 })
  await solid
    .getByRole('status', { name: 'display-refinement', exact: true })
    .waitFor({ state: 'hidden', timeout: 120000 })
  await page.waitForFunction(
    () =>
      Array.from(document.querySelectorAll('button')).some(
        button => button.textContent.trim() === 'STEP сборки · тела и группы' && !button.disabled,
      ),
    {},
    { timeout: 120000 },
  )
  const document = await download('solid')
  assert.equal(document.bodies.length, 1)
  assert.ok(document.bodies[0].brep?.faces.length > 0)
  entry.solid = {
    faces: document.bodies[0].brep.faces.length,
    shells: document.bodies[0].brep.shells.length,
    geometrySha256: sha(JSON.stringify(document.bodies[0].brep)),
  }
  entry.assertions.push({ case: 'solid-publication', status: 'passed' })
  await solid.getByRole('button', { name: 'Вписать', exact: true }).last().click()
  const solidGpu = solid.locator('canvas.gpu-layer').last()
  if (await solidGpu.isVisible()) {
    const canvasBounds = await solidGpu.boundingBox()
    assert.ok(canvasBounds && canvasBounds.width > 0 && canvasBounds.height > 0)
    entry.solid.renderer = 'webgpu'
  } else {
    assert.ok((await solid.locator('svg[aria-label="Холст тел 3D"] polygon').count()) > 0)
    entry.solid.renderer = 'cpu-svg'
  }
  if (gpuBackend !== 'auto')
    assert.equal(entry.solid.renderer, 'webgpu', 'Requested GPU qualification must render the actual Solid with WebGPU')
  await page.screenshot({ path: path.join(directory, 'solid.png'), fullPage: true })
  await page
    .locator('#solid-topbar-slot')
    .getByRole('status', { name: 'Сохранено в браузере', exact: true, includeHidden: true })
    .waitFor({ state: 'attached' })
  await page.reload()
  await solid.waitFor()
  await solid
    .getByRole('status', { name: 'history-restore', exact: true })
    .waitFor({ state: 'hidden', timeout: 120000 })
  const restored = await download('restored')
  assert.equal(restored.bodies.length, 1)
  assert.deepEqual(restored.bodies[0].brep, document.bodies[0].brep)
  entry.assertions.push({ case: 'restore', status: 'passed' })
  await openSource()
  await page.getByRole('checkbox', { name: 'Авто', exact: true }).uncheck()
  if (file === 'miter-moving-frame-guide-affine-hollow-corrected.r') {
    const overBudget = source.replace('max_deviation: 0.6mm', 'max_deviation: 0.45mm')
    assert.notEqual(overBudget, source)
    await load(overBudget)
    await build()
    await page.locator('.message.error').waitFor()
    assert.match(await page.locator('.message.error').innerText(), /complete boundary error exceeds max_deviation/)
    entry.assertions.push({ case: 'full-boundary-budget-build-refusal', status: 'passed' })
    await toSolid()
    await waitSolidFinished()
    await page.locator('.message.error').waitFor()
    const preserved = await download('boundary-budget-refused')
    assert.equal(preserved.bodies.length, 1)
    assert.deepEqual(preserved.bodies[0].brep, document.bodies[0].brep)
    entry.assertions.push({ case: 'full-boundary-budget-solid-refusal', status: 'passed' })
  }
  const invalid = file.includes('rational-straight')
    ? source.replace(/^path\s*=\s*nurbs_curve\(.*$/m, 'path = bezier_curve(points: [[0,0,0],[0,0,0],[0,0,0]])')
    : file === 'corrected-frenet-affine-zero-curvature-hollow-body-boundary.r' ||
        file === 'arc-length-corrected-frenet-affine-zero-curvature-hollow-body-boundary.r' ||
        file === 'corrected-frenet-affine-inflection-hollow-body-boundary.r' ||
        file === 'arc-length-corrected-frenet-affine-inflection-hollow-body-boundary.r' ||
        file === 'corrected-frenet-inflection-hollow-body-boundary.r' ||
        file === 'arc-length-corrected-frenet-inflection-hollow-body-boundary.r' ||
        file === 'arc-length-curved-nonaxial-planar-rmf-body-boundary.r' ||
        file === 'arc-length-curved-authored-body-boundary.r' ||
        file === 'arc-length-curved-fixed-body-boundary.r' ||
        file === 'arc-length-curved-fixed-normal-body-boundary.r' ||
        file === 'arc-length-curved-frenet-body-boundary.r' ||
        file === 'arc-length-curved-guided-body-boundary.r' ||
        file === 'arc-length-curved-contact-body-boundary.r' ||
        file === 'arc-length-curved-planar-rmf-body-boundary.r'
      ? source.replace(
          /^path\s*=\s*bezier_curve\(points:.*$/m,
          'path = bezier_curve(points: [[0,0,0],[0,0,0],[0,0,0]])',
        )
      : bodyBoundaryMode
        ? source
            .replace(
              /^(path\s*=\s*line_curve\(start:\s*)(\[[^\]]+\])(\s*,end:\s*)\[[^\]]+\]/m,
              (_, prefix, first, separator) => `${prefix}${first}${separator}${first}`,
            )
            .replace(
              /^(path\s*=\s*bezier_curve\(points:\s*)\[\[([^\]]+)\],\[[^\]]+\]/m,
              (_, prefix, first) => `${prefix}[[${first}],[${first}]`,
            )
            .replace(/^path\s*=\s*circle_curve\(.*$/m, 'path = line_curve(start: [0,0,0],end: [0,0,0])')
            .replace(/^path\s*=\s*nurbs_curve\(.*$/m, 'path = line_curve(start: [0,0,0],end: [0,0,0])')
        : source.replace(/\bpoints: \[\[([^\]]+)\],\[[^\]]+\]/, (_, first) => `points: [[${first}],[${first}]`)
  assert.notEqual(invalid, source, 'Negative fixture must create a zero-length path edge')
  await load(invalid)
  await build()
  const error = page.locator('.message.error')
  await error.waitFor()
  entry.refusalMessage = await error.innerText()
  assert.match(entry.refusalMessage, /edge|length|degener|point|miter|zero/i)
  entry.assertions.push({ case: 'invalid-path-build-refusal', status: 'passed' })
  await toSolid()
  await waitSolidFinished()
  await error.waitFor()
  const refused = await download('refused')
  assert.equal(refused.bodies.length, 1)
  assert.deepEqual(refused.bodies[0].brep, document.bodies[0].brep)
  entry.assertions.push({ case: 'invalid-path-solid-refusal', status: 'passed', retainedBodyPreserved: true })
  const resourceLimited = bodyBoundaryMode
    ? source.replace(/max_deviation:\s*[0-9.]+mm/, 'max_deviation: 0.000000000000000000000000000001mm')
    : source.includes('cap_correction_max_work:')
      ? source.replace(/cap_correction_max_work:\s*\d+/, 'cap_correction_max_work: 1')
      : source.includes('brep_progressive_miter_sweep')
        ? source
            .replace(/max_steps:\s*\d+/, 'max_steps: 1')
            .replace(/max_deviation:\s*[\d.eE+-]+mm/, 'max_deviation: 0.000000000000000000000000000001mm')
        : null
  if (resourceLimited) {
    assert.notEqual(resourceLimited, source)
    await load(resourceLimited)
    await build()
    await error.waitFor()
    entry.resourceRefusalMessage = await error.innerText()
    assert.match(entry.resourceRefusalMessage, /budget|work|step|deviation|certif|unproved|could not be proved/i)
    await toSolid()
    await waitSolidFinished()
    await error.waitFor()
    const resourceRefused = await download('resource-refused')
    assert.equal(resourceRefused.bodies.length, 1)
    assert.deepEqual(resourceRefused.bodies[0].brep, document.bodies[0].brep)
    entry.assertions.push({ case: 'bounded-work-refusal', status: 'passed', retainedBodyPreserved: true })
  }
}
