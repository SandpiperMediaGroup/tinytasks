// TinyNotes UI handoff: toast notices, menus and All commands, the sidebar button, row ⋯ and
// Settings opening at a section.
const assert = require('node:assert/strict');

module.exports = async (browser, installMock, url, errors) => {
  const context = await browser.newContext({ viewport: { width: 360, height: 620 } });
  await context.addInitScript(installMock);
  await context.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Win32' }));
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  page.on('pageerror', e => errors.push(e.message));
  try {
    await page.goto(url);
    await page.evaluate(() => localStorage.clear());
    await page.reload();
    await page.locator('.task').first().waitFor();

    // The header is the title bar: no dropdown, a plain title, the app icon menu and window buttons.
    assert.equal(await page.locator('#view, #view-menu').count(), 0);
    assert.equal(await page.locator('body').evaluate(el => el.classList.contains('own-titlebar')), true);
    assert.equal(await page.locator('header').evaluate(el => el.getBoundingClientRect().height), 44);
    assert.equal(await page.locator('#sidebar-button').getAttribute('aria-label'), 'Show sidebar');
    await page.mouse.move(0, 0);
    assert.equal(await page.locator('#app-menu img').isVisible(), true);
    assert.equal(await page.locator('#app-menu svg').isVisible(), false);
    await page.locator('#app-menu').hover();
    assert.equal(await page.locator('#app-menu img').isVisible(), false, 'Hover reveals the hamburger');
    assert.equal(await page.locator('#app-menu svg').isVisible(), true);
    await page.mouse.move(0, 300);
    assert.doesNotMatch(await page.locator('header').innerHTML(), /⌘|Ctrl\+/, 'No shortcut labels in the header');

    // Menus run by id, and the window keeps the native check marks in sync.
    await page.evaluate(() => testState.menu('view:today'));
    assert.equal(await page.locator('#heading').innerText(), 'Today');
    await page.waitForFunction(() => testState.calls.some(c => c.cmd === 'sync_menu' && c.args.view === 'today' && c.args.folder === 'This computer'));
    await page.evaluate(() => testState.menu('settings'));
    await page.evaluate(() => testState.menu('about'));
    await page.evaluate(() => testState.menu('agents'));
    const settingsCalls = await page.evaluate(() => testState.calls.filter(c => c.cmd === 'open_settings').map(c => c.args.section || null));
    assert.deepEqual(settingsCalls, [null, 'about', 'mcp-settings']);

    // All commands: type, arrow, Enter runs the same menu id; Escape closes and restores focus.
    await page.locator('#add').focus();
    await page.evaluate(() => testState.menu('commands'));
    assert.equal(await page.locator('#commands').isVisible(), true);
    assert.equal(await page.evaluate(() => document.activeElement.id), 'commands-input');
    await page.keyboard.type('go to up');
    assert.deepEqual(await page.locator('#commands-list [role="option"]').allTextContents(), ['Go to Upcoming']);
    await page.keyboard.press('Enter');
    assert.equal(await page.locator('#commands').isVisible(), false);
    assert.equal(await page.locator('#heading').innerText(), 'Upcoming');
    await page.locator('#add').focus();
    await page.evaluate(() => testState.menu('commands'));
    await page.keyboard.type('zzz');
    assert.equal(await page.locator('#commands-list .hint').innerText(), 'No matching commands');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('#commands').isVisible(), false);
    assert.equal(await page.evaluate(() => document.activeElement.id), 'add');
    await page.evaluate(() => testState.menu('view:all'));

    // Notices are a toast: nothing in the layout moves, and it closes on click.
    const before = await page.locator('#main').boundingBox();
    await page.evaluate(() => { testState.failSave = true; });
    await page.locator('.task').first().locator('.title-text').click();
    await page.keyboard.press('End'); await page.keyboard.type(' now'); await page.keyboard.press('Enter');
    await page.locator('#notice.show').waitFor(); await page.waitForTimeout(250);
    assert.match(await page.locator('#notice').innerText(), /Couldn't save/);
    assert.deepEqual(await page.locator('#main').boundingBox(), before);
    const toast = await page.locator('#notice').boundingBox();
    assert.ok(toast.y + toast.height <= 620 - 17 && toast.width <= 440, 'The toast floats near the bottom');
    await page.keyboard.press('Escape');
    await page.evaluate(() => { testState.failSave = false; });
    await page.locator('#notice').click();
    await page.waitForFunction(() => document.getElementById('notice').hidden);

    // The sidebar button shows the sidebar (expanding a narrow window) and hides it again.
    await page.locator('#sidebar-button').click();
    await page.waitForFunction(() => testState.calls.some(c => c.cmd === 'ensure_sidebar_visible'));
    assert.equal(await page.locator('#sidebar-button').getAttribute('aria-label'), 'Hide sidebar');
    await page.setViewportSize({ width: 900, height: 620 });
    await page.locator('#sidebar').waitFor();
    const icon = await page.locator('#sidebar-button svg').innerHTML();
    await page.locator('#sidebar-button').click();
    await page.locator('#sidebar').waitFor({ state: 'hidden' });
    assert.equal(await page.locator('#sidebar-button svg').innerHTML(), icon, 'The sidebar icon never redraws');

    // A row's ⋯ takes the time's place on hover; badges and the row stay put.
    const line = page.locator('.task').filter({ has: page.locator('.time:not(:empty)') }).first().locator(':scope > .line');
    const prio = line.locator('.row-status > .prio');
    await page.mouse.move(0, 0);
    const idle = { line: await line.boundingBox(), prio: await prio.boundingBox(), time: await line.locator('.time').boundingBox() };
    await line.hover();
    assert.equal(await line.locator('.time').evaluate(el => getComputedStyle(el).visibility), 'hidden');
    assert.deepEqual(await line.boundingBox(), idle.line);
    assert.deepEqual(await prio.boundingBox(), idle.prio);
    const more = await line.locator('.more').boundingBox();
    assert.ok(more.x >= idle.prio.x + idle.prio.width, '⋯ sits right of the priority badge');
    assert.ok(Math.abs((more.x + more.width / 2) - (idle.time.x + idle.time.width / 2)) <= 4, '⋯ sits over the time');

    // Settings opens at a section from the menus.
    const settings = await context.newPage();
    settings.on('pageerror', e => errors.push(e.message));
    await settings.goto(new URL('settings.html#about', url).href);
    await settings.waitForSelector('#about-page:not([hidden])');
    assert.equal(await settings.getAttribute('.settings-nav [data-section="about"]', 'aria-current'), 'page');
    assert.equal(await settings.isHidden('#appearance-page'), true, 'one section at a time');
    await settings.click('.settings-nav [data-section="agents"]');
    assert.equal(await settings.isVisible('#assistants'), true);
    await settings.focus('.settings-nav [data-section="agents"]');
    await settings.keyboard.press('ArrowDown');
    assert.equal(await settings.isVisible('#about-page'), true, 'arrow keys move through the sections');
    assert.equal(await settings.locator('#win-close').isVisible(), true);
    await settings.close();
    console.log('PASS: TinyNotes handoff: title bar and menus, All commands, toast, sidebar button, row ⋯ over the time, Settings sections.');
  } finally { await context.close(); }
};
