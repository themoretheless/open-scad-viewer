// A project of two files is saved as a draft and survives a reload. It also prints a lot and
// misspells a color: that is still a valid model, which builds and says so.
import assert from 'node:assert/strict'

const SOURCE = `use <lib.scad>
part();
color("blurple") translate([20, 0, 0]) cube(5);
for (i = [1:40]) echo(i);
echo([for (i = [1:400]) i]);
`

// Longer than the model that uses it: its positions do not exist in the main document.
const LIBRARY = `// ${'a part of the library '.repeat(20)}
module part() cube(10);
`

export async function projectBuildsAndPersists({ browser, origin, errors }) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'ru-RU' })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`project: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    await page.getByRole('button', { name: 'Исходный код', exact: true }).click()
    await page.waitForFunction(() => window.__osvTest.viewport()?.meshCount > 0, null, { timeout: 30000 })
    await page.locator('.project-settings summary').click()
    await page.getByTestId('project-new-path').fill('lib.scad')
    await page.getByTestId('project-add').click()
    await page.getByTestId('project-source').locator('.cm-content').fill(LIBRARY)
    // The library alone was edited; the main source is still the example.
    await page.waitForTimeout(1500)
    assert.equal(await page.getByText('Черновик не сохранён').count(), 0, 'an edit of a project file is saved')
    await page.getByTestId('project-tab-main').click()
    await page.locator('.code-editor .cm-content').fill(SOURCE)

    const messages = page.locator('.message.warning[role=status] > div')
    const built = async () => {
      await messages.filter({ hasText: 'OPENSCAD_MESSAGES_TRUNCATED' }).waitFor({ timeout: 30000 })
      assert.equal(await messages.count(), 32)
      assert.equal(await messages.filter({ hasText: '(OPENSCAD_COLOR_UNKNOWN)' }).count(), 1)
      // Both parts: 10³ from the library file and 5³ next to it.
      assert.match(await page.locator('body').innerText(), /Объём\s+1\s?125(,00)?\s/)
      assert.equal(await page.locator('.message.error').count(), 0)
    }
    await built()

    // The main document is offered the names of the library it includes.
    const main = page.locator('.code-editor .cm-content')
    await main.press('ControlOrMeta+End')
    await main.pressSequentially('\npar')
    const offered = page.locator('.cm-completion li')
    await offered.filter({ hasText: /^part$/ }).waitFor()
    assert.match(await page.locator('.cm-completion-note').innerText(), /part\(\) · lib\.scad/)
    await main.press('Enter')
    assert.match(await main.innerText(), /\npart\s*$/)
    await main.fill(SOURCE)
    assert.equal(await offered.count(), 0, 'the list closes')

    // A mistake in the library is shown there, not in the main document.
    await page.getByTestId('project-tab-lib.scad').click()
    const library = page.getByTestId('project-source').locator('.cm-content')
    await library.fill(LIBRARY.replace('cube(10)', 'cube(size_of(1))'))
    await page.getByTestId('project-tab-main').click()
    const link = page.locator('.diagnostic-link', { hasText: 'lib.scad:2:' })
    await link.click({ timeout: 30000 })
    await library.waitFor()
    await page.waitForFunction(() => getSelection()?.toString().startsWith('size_of'))
    assert.ok((await library.locator('.cm-diagnostic-highlight').count()) > 0, 'the mistake is marked')
    assert.ok((await library.locator('.syntax-function').count()) > 0, 'the library is highlighted')
    if (process.env.PROJECT_SHOT) await page.screenshot({ path: process.env.PROJECT_SHOT })
    await library.fill(LIBRARY)
    await built()

    await page.waitForTimeout(1500)
    assert.equal(await page.getByText('Черновик не сохранён').count(), 0, 'the draft is saved')
    // The code workspace was open, so it opens again by itself.
    await page.reload()
    await page.getByTestId('project-tab-lib.scad').waitFor()
    await built()
    return { messages: await messages.count(), restored: true }
  } finally {
    await context.close()
  }
}
