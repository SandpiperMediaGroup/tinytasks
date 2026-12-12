// Motion (ui/motion.js): rows glide and fade in, views fade, the sidebar slides, themes fade,
// Settings sections rise in, and none of it happens with reduced motion. The other UI checks run
// with reduced motion so their measurements never land mid-glide; this one turns motion on.
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
module.exports = async (browser, installMock, url, errors) => {
  const context = await browser.newContext({ viewport: { width: 1000, height: 700 }, colorScheme: 'dark', reducedMotion: 'no-preference' });
  await context.addInitScript(installMock);
  await context.addInitScript(() => {
    const animate = Element.prototype.animate;
    window.__anims = [];
    Element.prototype.animate = function (frames, options) {
      window.__anims.push({ id: this.id, task: this.dataset?.taskId, chat: this.dataset?.chat, frames: JSON.stringify(frames) });
      return animate.call(this, frames, options);
    };
  });
  const page = await context.newPage(); page.setDefaultTimeout(8000); page.on('pageerror', e => errors.push(e.message));
  const anims = () => page.evaluate(() => window.__anims.splice(0));
  const settle = () => page.waitForFunction(() => document.getAnimations().every(a => a.playState !== 'running' || a.effect?.getComputedTiming().iterations === Infinity));
  try {
    await page.goto(url);
    await page.evaluate(() => { localStorage.clear(); localStorage.setItem('sidebar', '1'); });
    await page.reload(); await page.locator('.task[data-task-id="1"]').waitFor(); await settle(); await anims();

    // A task that arrives fades in.
    await page.evaluate(() => { testState.tasks.push({ id: 3, title: 'Write the launch note', details: '', agent: 'codex', chat: 'Billing launch', priority: 3, due: null, created_at: Date.now() / 1000, done_at: null, mydesk: false, link: '' }); testState.emit(); });
    await page.locator('.task[data-task-id="3"]').waitFor(); await settle();
    let seen = await anims();
    assert.ok(seen.some(a => a.task === '3' && a.frames.includes('opacity')), 'a new task fades in');
    assert.ok(!seen.some(a => a.task === '1' && a.frames.includes('opacity')), 'tasks already there do not fade in again');

    // Completing a task: the rows after it glide up instead of jumping.
    const before = await page.locator('#open .task').evaluateAll(rows => rows.map(r => r.dataset.taskId));
    await page.locator('.task[data-task-id="1"] > .line .check').click();
    await page.waitForFunction(() => !document.querySelector('.task[data-task-id="1"]'));
    seen = await anims();
    const below = before.slice(before.indexOf('1') + 1);
    assert.ok(below.length === 0 || seen.some(a => below.includes(a.task) && a.frames.includes('translateY')), `rows below a finished task glide up: ${JSON.stringify(seen)}`);
    await settle();

    // A list reordered from the keyboard glides to its new place.
    await page.locator('#list-nav .sidebar-list[data-chat="Billing launch"] button:not(.list-icon)').focus();
    await page.keyboard.press('Alt+ArrowDown'); await settle();
    seen = await anims();
    assert.ok(seen.some(a => a.chat === 'Billing launch' && a.frames.includes('translateY')), 'a moved list glides');

    // Choosing another view fades the list in.
    await page.locator('#primary-nav button', { hasText: 'Today' }).click(); await settle();
    seen = await anims();
    assert.ok(seen.some(a => a.id === 'open' && a.frames.includes('opacity')), 'a new view fades in');
    assert.ok(!seen.some(a => a.id === 'main' && a.frames.includes('opacity')), 'only the content fades, never the list background');

    // Hiding and showing the sidebar: the list glides over and the sidebar slides in.
    const shot = async name => { if (process.env.MOTION_SHOTS) { await page.waitForTimeout(80); await page.screenshot({ path: `${process.env.MOTION_SHOTS}/${name}.png` }); } };
    await page.locator('#sidebar-button').click(); await shot('sidebar-hiding'); await page.locator('#sidebar').waitFor({ state: 'hidden' }); await settle();
    seen = await anims();
    assert.ok(seen.some(a => a.id === 'main' && a.frames.includes('translateX')), 'the list glides as the sidebar hides');
    assert.ok(seen.some(a => a.id === 'sidebar' && a.frames.includes('translateX')), 'the sidebar slides out');
    assert.equal(await page.evaluate(() => document.querySelector('#sidebar').getClientRects().length), 0, 'the sidebar is gone once it has slid out');
    await page.locator('#sidebar-button').click(); await shot('sidebar-showing'); await page.locator('#sidebar').waitFor(); await settle();
    seen = await anims();
    assert.ok(seen.some(a => a.id === 'sidebar' && a.frames.includes('translateX')), 'the sidebar slides in');

    // A closed group shows how many tasks it holds; an open one doesn't.
    await page.locator('#primary-nav button', { hasText: 'All' }).click(); await settle();
    {
      const head = page.locator('.group-head').first(), count = head.locator('.group-count');
      assert.equal(await count.isVisible(), false, 'an open group hides its count');
      await head.click(); await settle();
      assert.equal(await count.isVisible(), true, 'a closed group shows its count');
      assert.match(await count.textContent(), /^\d+$/);
      await head.click(); await settle(); await anims();
    }
    // A list row hovers as one piece, icon included, like TinyNotes' topic rows.
    {
      const item = page.locator('#list-nav .sidebar-list[data-chat="Later"]');
      await item.locator('button:not(.list-icon)').hover(); await settle();
      const look = await item.evaluate(el => ({ row: getComputedStyle(el).backgroundColor, button: getComputedStyle(el.querySelector('button:not(.list-icon)')).backgroundColor, hover: (() => { const i = document.createElement('i'); i.style.background = 'var(--bg-hover)'; el.append(i); const c = getComputedStyle(i).backgroundColor; i.remove(); return c; })() }));
      assert.equal(look.row, look.hover, 'the whole list row takes the hover color');
      assert.equal(look.button, 'rgba(0, 0, 0, 0)', 'not just the name');
      await page.mouse.move(0, 0);
    }
    // Pressing a button: it shrinks a touch while the mouse is down.
    {
      const button = page.locator('#group'), box = await button.boundingBox();
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2); await page.mouse.down(); await page.waitForTimeout(120);
      assert.equal(await button.evaluate(el => getComputedStyle(el).scale), '0.92', 'a pressed button shrinks');
      await page.mouse.up(); await page.keyboard.press('Escape'); await page.waitForTimeout(150);
      assert.equal(await button.evaluate(el => getComputedStyle(el).scale), 'none', 'and comes back when let go');
    }
    // Reduced motion: none of it.
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.locator('#primary-nav button', { hasText: 'All' }).click();
    await page.locator('#sidebar-button').click(); await page.locator('#sidebar').waitFor({ state: 'hidden' });
    assert.deepEqual(await anims(), [], 'no motion when the computer asks for reduced motion');

    // Settings: a new section rises in, and a new theme fades its colors in.
    const settings = await context.newPage(); settings.on('pageerror', e => errors.push(e.message));
    await settings.goto(pathToFileURL(path.resolve(__dirname, '../ui/settings.html')).href);
    await settings.locator('.settings-nav [data-section="general"]').click();
    await settings.evaluate(() => window.__anims.splice(0));
    await settings.locator('.settings-nav [data-section="appearance"]').click();
    assert.ok((await settings.evaluate(() => window.__anims.splice(0))).some(a => a.id === 'appearance-page'), 'a Settings section rises in');
    await settings.locator('.theme-card:has(input[value="harbor"])').click();
    assert.equal(await settings.evaluate(() => document.documentElement.classList.contains('theme-fading')), true, 'a new theme fades in');
    assert.equal(await settings.evaluate(() => document.documentElement.dataset.theme), 'harbor', 'the theme changes right away');
    await settings.waitForFunction(() => !document.documentElement.classList.contains('theme-fading'));
    await settings.close();
    console.log('PASS: motion: new rows fade in, finished tasks close their gap, lists glide when moved, views fade, sidebar slides, Settings sections rise, themes fade, reduced motion turns it off.');
  } finally {
    await context.close();
  }
};
