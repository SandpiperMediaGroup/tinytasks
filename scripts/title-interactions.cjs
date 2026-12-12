// Header titles and the My Desk count. All and Completed read "All Tasks" and "All Completed" in the
// header, like TinyNotes' "All Notes". My Desk's count in the sidebar never turns into a "0" when the
// app checks for changes in the background: an empty desk shows no count, like every other view.
const assert = require('node:assert/strict');
module.exports = async (browser, installMock, url, errors) => {
  const context = await browser.newContext({ viewport: { width: 1000, height: 600 } });
  await context.addInitScript(installMock);
  const page = await context.newPage(); page.setDefaultTimeout(8000); page.on('pageerror', e => errors.push(e.message));
  try {
    await page.goto(url);
    await page.evaluate(() => { localStorage.clear(); localStorage.setItem('sidebar', '1'); });
    await page.reload(); await page.locator('.task').first().waitFor();
    const nav = label => page.locator('#primary-nav button').filter({ has: page.locator('.nav-label', { hasText: new RegExp(`^${label}$`) }) });
    const heading = () => page.locator('#heading').textContent();

    await nav('All').click(); await page.waitForFunction(() => document.querySelector('#heading').textContent === 'All Tasks');
    assert.equal(await heading(), 'All Tasks', 'All reads All Tasks in the header');
    await nav('Completed').click(); await page.waitForFunction(() => document.querySelector('#heading').textContent === 'All Completed');
    assert.equal(await heading(), 'All Completed', 'Completed reads All Completed in the header');
    assert.deepEqual(await page.locator('#primary-nav .nav-label').allTextContents(), ['My Desk', 'Today', 'Upcoming', 'All', 'Completed'], 'the sidebar keeps its short names');

    // The desk badge matches the sidebar's count, and goes blank, not "0", when the desk is empty.
    const deskCount = () => nav('My Desk').locator('.n').textContent();
    assert.equal(await deskCount(), '1');
    await page.evaluate(() => { testState.tasks.forEach(t => { t.mydesk = false; }); testState.emit(); });
    await page.waitForFunction(() => document.querySelector('#primary-nav .desk-lamp').parentElement.querySelector('.n').textContent === '');
    // Background checks that find nothing new still refresh the desk badge.
    for (let i = 0; i < 3; i++) { await page.evaluate(() => refresh()); await page.waitForTimeout(60); }
    assert.equal(await deskCount(), '', 'an empty desk shows no count, not 0');
  } finally { await context.close(); }
};
