import assert from 'node:assert/strict'
import { checkSurfaceUiEvidence } from './sweep-browser-surface-evidence.mjs'

export async function checkSweepViewport({
  gpuBackend,
  surfaceMode,
  page,
  entry,
  bodyBoundaryMode,
  source,
  load,
  build,
  assertBuilt,
  evidenceOnly,
  file,
  viewport,
}) {
  if (gpuBackend !== 'auto' && !surfaceMode) {
    await page.locator('.no-gpu').waitFor({ state: 'hidden', timeout: 30000 })
    await page.locator('canvas.gpu-canvas').waitFor({ state: 'visible' })
    entry.assertions.push({ case: 'viewport-renderer-ready', status: 'passed' })
  }
  if (bodyBoundaryMode) {
    const evidence = page.getByTestId('sweep-body-final-evidence')
    await evidence.waitFor({ state: 'visible' })
    assert.match(await evidence.innerText(), /Непрерывная ошибка границы sweep-тела:\s*доказана/)
    const presented = (await evidence.innerText()).match(/оценка\s*≈\s*([0-9.,eE+-]+)\s*mm/)
    assert.ok(presented, 'Body boundary upper estimate must be visible')
    const presentedUpper = Number(presented[1].replace(',', '.'))
    const bodyBudget = Number(source.match(/max_deviation:\s*([0-9.]+)mm/)[1])
    assert.ok(
      presentedUpper > 0 && presentedUpper <= bodyBudget,
      'A positive upper estimate must fit the original source budget',
    )
    entry.assertions.push({ case: 'nonzero-small-bound-presentation', status: 'passed' })
    entry.assertions.push({ case: 'constructor-owned-complete-body-boundary-presentation', status: 'passed' })
    const strict = source.replace(/max_deviation:\s*[0-9.]+mm/, 'max_deviation: 0.000000000000000000000000000001mm')
    assert.notEqual(strict, source)
    await load(strict)
    await build()
    assert.match(
      await page.locator('.message.error').innerText(),
      /continuous retained-patch error|refinement.*budget/i,
    )
    assert.equal(await evidence.count(), 0, 'Refused source must clear body-boundary proof')
    await load(source)
    await build()
    await assertBuilt()
    await evidence.waitFor({ state: 'visible' })
    entry.assertions.push({ case: 'body-boundary-strict-refusal-and-restoration', status: 'passed' })
  }
  if (surfaceMode) {
    await checkSurfaceUiEvidence({ evidenceOnly, entry, page, file, source, load, build, assertBuilt })
  }
  entry.viewportEvidence = await page.getByTestId('sweep-final-evidence').allTextContents()
  if (!surfaceMode && !bodyBoundaryMode) {
    assert.ok(
      entry.viewportEvidence.some(
        text =>
          /G1 \/ G2 стыков профиля:\s*[✓?]\s*\/\s*[✓?]\s*\(\d+\)/.test(text) &&
          /Стыки вдоль пути:\s*(C0|G1|G2)/.test(text),
      ),
      'Profile smoothness must remain scoped and retain path C0',
    )
    entry.assertions.push({ case: 'scoped-profile-smoothness-presentation', status: 'passed' })
    if (file === 'sharp-profile-nonuniform-station-g2-miter.r') {
      assert.ok(
        entry.viewportEvidence.some(
          text => /G1 \/ G2 стыков профиля:\s*\?\s*\/\s*\?/.test(text) && /Стыки вдоль пути:\s*G2/.test(text),
        ),
        'Sharp profile refusal must preserve independent nonuniform station G2 in the viewport',
      )
      entry.assertions.push({ case: 'sharp-profile-refusal-preserves-station-G2', status: 'passed' })
    }
    if (file === 'closed-rational-frame-guide-affine-hollow-placed.r') {
      assert.ok(
        entry.viewportEvidence.some(
          text => /G1 \/ G2 стыков профиля:\s*✓\s*\//.test(text) && /Стыки вдоль пути:\s*C0/.test(text),
        ),
        'Closed rational profile G1 and sharp path C0 must reach viewport',
      )
      entry.assertions.push({ case: 'closed-rational-profile-G1-sharp-path-C0', status: 'passed' })
    }
    if (file === 'progressive-miter-reconstructed-rational-profile.r') {
      assert.ok(
        entry.viewportEvidence.some(
          text => /G1 \/ G2 стыков профиля:\s*✓\s*\//.test(text) && /Стыки вдоль пути:\s*G2/.test(text),
        ),
        'Rational profile G1 and station G2 must reach viewport presentation',
      )
      entry.assertions.push({ case: 'rational-profile-G1-and-station-G2', status: 'passed' })
    }
    if (
      file.startsWith('progressive-miter-reconstructed-conic-') ||
      file === 'closed-miter-frame-guide-affine-hollow.r' ||
      file === 'closed-miter-frame-guide-affine-hollow-corrected.r' ||
      file === 'closed-progressive-miter-reconstructed-frame-guide-affine-hollow.r' ||
      file === 'progressive-miter-circle-corrected-hollow.r' ||
      file === 'progressive-miter-spatial-circle-corrected-hollow.r' ||
      file === 'progressive-miter-affine-circle-corrected-hollow.r' ||
      file === 'progressive-miter-oblique-circle-corrected-hollow.r' ||
      file === 'miter-rational-curved-guide-frame-affine-hollow.r'
    ) {
      assert.ok(
        entry.viewportEvidence.some(text => /G1 \/ G2 стыков профиля:\s*✓\s*\/\s*✓/.test(text)),
        'Every profile seam in this mode must certify G2',
      )
      entry.assertions.push({ case: 'profile-G2', status: 'passed' })
    }
    if (
      file.startsWith('progressive-miter-reconstructed-conic-') ||
      file === 'progressive-miter-station-g2-hollow.r' ||
      file === 'nonuniform-station-g2-hollow-miter.r' ||
      file === 'progressive-miter-reconstructed-stations.r' ||
      file === 'progressive-miter-reconstructed-guide-frame-affine-hollow.r' ||
      file === 'progressive-miter-reconstructed-moving-frame-guide-affine-hollow.r'
    ) {
      assert.ok(
        entry.viewportEvidence.some(text => /Стыки вдоль пути:\s*G2/.test(text)),
        'Actual station G2 must reach viewport',
      )
      entry.assertions.push({ case: 'station-G2', status: 'passed' })
    }
    if (file === 'progressive-miter-reconstructed-sharp.r') {
      assert.ok(
        entry.viewportEvidence.some(text => /Стыки вдоль пути:\s*C0/.test(text)),
        'Original sharp miter must remain C0',
      )
      entry.assertions.push({ case: 'original-sharp-station-C0', status: 'passed' })
    }
    if (file === 'miter-g1-profile-frame-guide-affine.r') {
      assert.ok(
        entry.viewportEvidence.some(text => /G1 \/ G2 стыков профиля:\s*✓\s*\/\s*\?/.test(text)),
        'Independent G1 must survive unproved G2',
      )
      entry.assertions.push({ case: 'independent-G1-with-unproved-G2', status: 'passed' })
    }
    if (
      file !== 'miter-hollow-body.r' &&
      file !== 'miter-hollow-corrected.r' &&
      file !== 'closed-miter-hollow-body.r'
    ) {
      assert.ok(
        entry.viewportEvidence.some(text => /Непрерывная ошибка границы:\s*доказана/.test(text)),
        'Complete progressive boundary proof must reach the viewport',
      )
      assert.ok(
        entry.viewportEvidence.some(text => text.includes('в допуске')),
        'Complete boundary proof must remain within its source budget',
      )
      entry.assertions.push({ case: 'continuous-boundary-presentation', status: 'passed' })
    }
    if (file === 'progressive-miter-reconstructed-stations.r') {
      for (const [label, bad, reason] of [
        [
          'reconstruction-work-refusal',
          source.replace('quantum: 0.125mm, max_work: 10000', 'quantum: 0.125mm, max_work: 1'),
          /work-limit/,
        ],
        [
          'complete-bound-refusal',
          source.replace('max_deviation: 2mm', 'max_deviation: 0.1mm'),
          /complete boundary error/,
        ],
      ]) {
        assert.notEqual(bad, source, 'Refusal fixture must change its source')
        await load(bad)
        await build()
        assert.match(await page.locator('.message.error').innerText(), reason)
        assert.equal(
          await page.getByTestId('sweep-final-evidence').count(),
          0,
          'Refusal must clear final certificate presentation',
        )
        entry.assertions.push({ case: label, status: 'passed' })
        await load(source)
        await build()
        await assertBuilt()
      }
    }
  }
  if (surfaceMode || bodyBoundaryMode) {
    const closeDock = page.getByRole('button', { name: 'Закрыть боковую панель', exact: true })
    if (await closeDock.isVisible()) await closeDock.click()
    const materialMenu = page.locator('.viewport-material-menu')
    assert.equal(await materialMenu.evaluate(e => e.open), false, 'Material controls must start collapsed')
    await materialMenu.locator('summary').click()
    await materialMenu.getByRole('combobox', { name: 'Модель затенения', exact: true }).waitFor({ state: 'visible' })
    const materialBounds = await materialMenu.locator('.material-controls').boundingBox()
    assert.ok(
      materialBounds && materialBounds.x >= 0 && materialBounds.x + materialBounds.width <= viewport.width,
      'Opened material controls must fit the viewport',
    )
    await materialMenu.locator('summary').click()
    await materialMenu.getByRole('combobox', { name: 'Модель затенения', exact: true }).waitFor({ state: 'hidden' })
    entry.assertions.push({ case: 'material-panel-open-close', status: 'passed' })
    await page.locator('.canvas-panel').getByRole('button', { name: 'Вписать', exact: true }).click()
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    entry.assertions.push({ case: 'viewport-fit-through-UI', status: 'passed' })
  }
}
