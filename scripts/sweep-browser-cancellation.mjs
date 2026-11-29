import assert from 'node:assert/strict'
import { createNativeCancelProbe } from './sweep-native-cancel-probe.mjs'

export async function checkSweepCancellation({
  nativeCancel,
  surfaceMode,
  browser,
  wasm,
  bodyBoundaryMode,
  file,
  source,
  fillSource,
  nativeRunningCancel,
  page,
  entry,
  sha,
  load,
  build,
  assertBuilt,
  toSolid,
  waitSolidFinished,
  download,
}) {
  if (nativeCancel) {
    assert.ok(!surfaceMode, 'Native cancellation probe requires a retained body source')
    const probe = await createNativeCancelProbe(browser, wasm)
    try {
      await probe.attachExisting()
      // Preserve the fixture's valid station and body face budgets. Increasing
      // initial sections can exceed the body ceiling even below the arc-length
      // ceiling, turning the probe into a request that would never build.
      // These authored fixtures finish tiny-budget requests too quickly.
      // Their independently qualified 65-station requests retain the valid
      // error budget and produce certified 256/258-face Solids.
      const busySource = bodyBoundaryMode
        ? file === 'closed-contact-hollow-body-boundary.r' ||
          file === 'closed-arc-length-contact-hollow-body-boundary.r' ||
          file === 'closed-arc-length-rational-phase-contact-hollow-body-boundary.r'
          ? source.replace('initial_sections: 17', 'initial_sections: 65')
          : file === 'authored-multispan-body-boundary.r'
            ? source.replace('initial_sections: 5,max_sections: 17', 'initial_sections: 65,max_sections: 65')
            : file === 'closed-authored-tube-body-boundary.r'
              ? source.replace('initial_sections: 17', 'initial_sections: 65')
              : file === 'progressive-hollow-boundary.r' || file === 'progressive-unsegmented-hollow-boundary.r'
                ? source.replace('initial_sections: 3,max_sections: 3', 'initial_sections: 65,max_sections: 65')
                : source.replace(/max_deviation:\s*[0-9.]+mm/, 'max_deviation: 0.0000001mm')
        : source + '\n// Native cancellation observes the original miter geometry in a new revision.\n'
      assert.notEqual(busySource, source)
      await fillSource(busySource)
      if (nativeRunningCancel) {
        await probe.armRunningGeometry()
        await page.evaluate(() => {
          const button = [...document.querySelectorAll('button')].find(b => b.textContent.trim() === 'Собрать')
          if (!button || button.disabled) throw Error('Native build action is unavailable')
          button.click()
        })
      } else await page.getByRole('button', { name: 'Собрать', exact: true }).click()
      const nativeStack = await (nativeRunningCancel ? probe.observeRunningGeometry() : probe.pauseGeometryRequest())
      const cancelStartedAt = Date.now()
      const observationToCancelInitiationMs = nativeRunningCancel
        ? cancelStartedAt - nativeStack.observedAtEpochMs
        : null
      if (nativeRunningCancel)
        await page.evaluate(() => {
          const button = [...document.querySelectorAll('button')].find(b => b.textContent.trim() === 'Отменить сборку')
          if (!button) throw Error('Native build already completed before cancellation')
          button.click()
        })
      else await page.getByRole('button', { name: 'Отменить сборку', exact: true }).click()
      await probe.assertDestroyed()
      const workerDestroyedAfterMs = Date.now() - cancelStartedAt
      const terminateCall = await page.evaluate(
        start => window.sweepTerminateCalls.find(call => call.mode === 'build' && call.atEpochMs >= start),
        cancelStartedAt,
      )
      assert.ok(terminateCall, 'Cancellation must call Worker.terminate on the active build')
      const terminateCalledAfterMs = terminateCall.atEpochMs - cancelStartedAt
      await page.waitForFunction(() => !document.body.innerText.includes('Отменить сборку'))
      assert.equal(await page.getByTestId('sweep-body-final-evidence').count(), 0)
      assert.equal(await page.getByTestId('sweep-final-evidence').count(), 0)
      entry.assertions.push({
        case: 'native-build-cancellation',
        status: 'passed',
        sourceSha256: sha(busySource),
        nativeStack,
        observationToCancelInitiationMs,
        terminateCalledAfterMs,
        workerDestroyedAfterMs,
        scope: nativeRunningCancel
          ? 'Authenticated running native CPU tail; unpaused Worker termination, UI scheduling included'
          : 'Actual geometry abi_request paused by Debugger; Worker destruction, not unconstrained latency',
      })
    } finally {
      await probe.close()
    }
    await load(source)
    await build()
    await assertBuilt()
    entry.assertions.push({ case: 'native-build-cancel-restoration', status: 'passed' })
    for (const action of ['cancel', 'source-change']) {
      const exactProbe = await createNativeCancelProbe(browser, wasm)
      try {
        const beforeTargets = await exactProbe.targetIds()
        await toSolid()
        await exactProbe.attachNew(beforeTargets)
        const nativeStack = await (nativeRunningCancel
          ? exactProbe.observeRunningGeometry()
          : exactProbe.pauseGeometryRequest())
        const cancelStartedAt = Date.now()
        const observationToCancelInitiationMs = nativeRunningCancel
          ? cancelStartedAt - nativeStack.observedAtEpochMs
          : null
        if (action === 'cancel') await page.getByRole('button', { name: 'Отмена', exact: true }).click()
        else await fillSource(source + '\n// Supersede an active Rust exact-solid request.\n')
        await exactProbe.assertDestroyed()
        const workerDestroyedAfterMs = Date.now() - cancelStartedAt
        const terminateCall = await page.evaluate(
          start => window.sweepTerminateCalls.find(call => call.mode === 'exact' && call.atEpochMs >= start),
          cancelStartedAt,
        )
        assert.ok(terminateCall, 'Cancellation must call Worker.terminate on the active Solid')
        const terminateCalledAfterMs = terminateCall.atEpochMs - cancelStartedAt
        await waitSolidFinished()
        assert.equal((await download('native-exact-' + action)).bodies.length, 0)
        entry.assertions.push({
          case: 'native-solid-' + action,
          status: 'passed',
          nativeStack,
          observationToCancelInitiationMs,
          terminateCalledAfterMs,
          workerDestroyedAfterMs,
          scope: nativeRunningCancel
            ? 'Authenticated running native CPU tail; unpaused termination prevents stale Solid'
            : 'Actual geometry abi_request paused by Debugger; terminated Worker cannot publish stale Solid',
        })
      } finally {
        await exactProbe.close()
      }
      await load(source)
      await build()
      await assertBuilt()
      entry.assertions.push({ case: 'native-solid-' + action + '-restoration', status: 'passed' })
    }
  }
  await fillSource(source + '\n// New source revision whose build will be cancelled.\n')
  await page.evaluate(() => (window.sweepHoldBuild = true))
  await page.getByRole('button', { name: 'Собрать', exact: true }).click()
  await page.waitForFunction(() => window.sweepHeld.includes('build'))
  await page.getByRole('button', { name: 'Отменить сборку', exact: true }).click()
  await page.waitForFunction(() => !document.body.innerText.includes('Отменить сборку'))
  assert.equal(
    await page.getByTestId('sweep-final-evidence').count(),
    0,
    'Cancelled build must not retain final certificate presentation',
  )
  if (surfaceMode)
    assert.equal(
      await page.getByTestId('sweep-patch-final-evidence').count(),
      0,
      'Cancelled source must clear patch certificate presentation',
    )
  if (bodyBoundaryMode)
    assert.equal(
      await page.getByTestId('sweep-body-final-evidence').count(),
      0,
      'Cancelled source must clear body certificate presentation',
    )
  entry.assertions.push({ case: 'build-cancellation', status: 'passed', fault: 'held worker dispatch' })
  await page.evaluate(() => (window.sweepHoldBuild = false))
  await build()
  await assertBuilt()
  await page.evaluate(() => (window.sweepHoldExact = true))
  await toSolid()
  await page.waitForFunction(() => window.sweepHeld.includes('exact'))
  await page.getByRole('button', { name: 'Отмена', exact: true }).click()
  await page.waitForFunction(() => window.sweepTerminated.includes('exact'))
  await waitSolidFinished()
  assert.equal((await download('cancelled')).bodies.length, 0)
  entry.assertions.push({ case: 'solid-cancellation', status: 'passed', fault: 'held worker dispatch' })
  const before = await page.evaluate(() => window.sweepTerminated.length)
  await toSolid()
  await page.waitForFunction(() => window.sweepHeld.filter(x => x === 'exact').length === 2)
  await fillSource(source + '\n// Source supersedes the held Solid request.\n')
  await page.waitForFunction(n => window.sweepTerminated.length > n, before)
  await waitSolidFinished()
  assert.equal((await download('superseded')).bodies.length, 0)
  entry.assertions.push({ case: 'source-change', status: 'passed', fault: 'held worker dispatch' })
  await page.evaluate(() => (window.sweepHoldExact = false))
}
