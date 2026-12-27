// The bundler may put modules that need each other into chunks that import each other. A value read
// while such a chunk loads is then undefined, and which chunk fails depends on the one asked for first.
import assert from 'node:assert/strict'
import { readdir } from 'node:fs/promises'
import path from 'node:path'

const PAGES = 6
/** Packed kernels hold no code of ours, and workers run in a scope of their own. */
const SKIPPED = /bytes|worker/i

/** Every chunk of the build loads when it is the first one a page asks for. */
export async function everyChunkLoadsFirst(browser, root, origin) {
  const context = await browser.newContext()
  try {
    const empty = `${origin}/__smoke/empty`
    await context.route(empty, route =>
      route.fulfill({ contentType: 'text/html', body: '<!doctype html><div id="app"></div>' }),
    )
    const chunks = (await readdir(path.join(root, 'assets'))).filter(
      name => name.endsWith('.js') && !SKIPPED.test(name),
    )
    const failures = []
    const loadChunks = async () => {
      const page = await context.newPage()
      for (let chunk; (chunk = chunks.pop());) {
        await page.goto(empty)
        const failure = await page.evaluate(
          url =>
            import(url).then(
              () => '',
              error => String(error.stack ?? error),
            ),
          `/assets/${chunk}`,
        )
        if (failure) failures.push(`${chunk}: ${failure}`)
      }
    }
    await Promise.all(Array.from({ length: PAGES }, loadChunks))
    assert.deepEqual(failures, [])
  } finally {
    await context.close()
  }
}
