// First start, theme cards, the 12 themes' contrast (every theme and mode), single-color sticky
// notes and the Snowfall scene. Run with Playwright installed: node scripts/welcome-smoke.cjs
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

function installMock() {
  const now = Date.now() / 1000;
  const tasks = [
    { id: 1, title: 'Plan the launch', details: 'Draft the [brief](https://example.com/brief).\nThen review.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 2, title: 'Write the email', details: 'Short and warm.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 3, title: 'Book the room', details: '', agent: '', chat: '', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 4, title: 'Pick a date', details: '', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: now, mydesk: false, link: '', parent_id: 1, position: 0 },
    { id: 5, title: 'Invite the team', details: '', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: 1, position: 1 },
  ];
  const listeners = {};
  const params = new URLSearchParams(location.search);
  window.testState = { tasks, calls: [], behind: params.get('task') === '1' && params.has('stacked') ? ['2', '3'] : [], openStickies: ['1', '2'],
    fire: (event, payload) => listeners[event]?.({ payload }) };
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => { window.testClipboard = text; } } });
  window.__TAURI__ = {
    webviewWindow: { getCurrentWebviewWindow: () => ({ label: params.get('task') ? `note-${params.get('task')}` : 'main' }) },
    event: { listen: async (event, cb) => { listeners[event] = cb; } },
    core: { invoke: async (cmd, a = {}) => {
      testState.calls.push({ cmd, a: structuredClone(a) });
      switch (cmd) {
        case 'list': return structuredClone(tasks);
        case 'list_note': return structuredClone(tasks.filter(t => t.id === a.id || t.parent_id === a.id));
        case 'list_chats': return ['Launch'];
        case 'get_desk': return { date: '2026-12-11', work_start: '09:00', work_end: '17:00', items: [], proposal: null, proposal_error: null };
        case 'location': return { short: 'This computer' };
        case 'stack_state': return { front: params.get('task'), behind: [...testState.behind], open_height: null };
        case 'open_sticky_notes': return [...testState.openStickies];
        case 'sticky_paths': return ['2', '1'];
        case 'get_task_questions': return { store_uuid: 'x', questions: [] };
        case 'check_for_updates': return { update_available: false };
        case 'app_info': return { version: '0.5.0', mcp: { mcpServers: { tinytasks: { command: '/Applications/TinyTasks.app/Contents/MacOS/tinytasks', args: ['mcp'] } } } };
        case 'ai_access':
          testState.assistants ??= { on: true, apps: [
            { id: 'claude', name: 'Claude', found: true, status: 'off', after: 'Quit and reopen Claude to finish.' },
            { id: 'codex', name: 'Codex', found: true, status: 'on', after: 'New Codex sessions will have it.' },
            { id: 'cursor', name: 'Cursor', found: false, status: 'off', after: '' }] };
          return structuredClone(testState.assistants);
        case 'set_ai_access': testState.assistants.on = a.on; return null;
        case 'set_assistant': if (testState.assistantDelay) await new Promise(r => setTimeout(r, testState.assistantDelay)); if (testState.assistantNoop) return null; testState.assistants.apps.find(x => x.id === a.id).status = a.on ? 'on' : 'off'; return null;
        default: return null;
      }
    } },
  };
}


const ratio = (a, b) => {
  const lum = rgb => { const c = rgb.match(/\d+(\.\d+)?/g).slice(0, 3).map(v => v / 255).map(v => v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * c[0] + .7152 * c[1] + .0722 * c[2]; };
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + .05) / (y + .05);
};
const ui = name => pathToFileURL(path.join(__dirname, '..', 'ui', name)).href;

(async () => {
  const browser = await chromium.launch({ headless: true, executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE });
  const errors = [];
  try {
    const context = await browser.newContext({ viewport: { width: 600, height: 700 } });
    await context.addInitScript(installMock);

    // ---- First start: welcome, look, AI apps; every step after the first can be skipped ----
    const welcome = await context.newPage();
    welcome.on('pageerror', e => errors.push(e.message));
    await welcome.goto(ui('welcome.html'));
    assert.equal(await welcome.textContent('#step-count'), 'Step 1 of 3');
    assert.equal(await welcome.isVisible('#step-hello'), true);
    assert.equal(await welcome.textContent('.maker-note figcaption'), 'A note from Evan');
    assert.match(await welcome.textContent('.maker-note'), /I read every message\./);
    await welcome.click('#send-feedback');
    assert.equal(await welcome.evaluate(() => testState.calls.some(c => c.cmd === 'open_about_link' && c.a.destination === 'feedback')), true, 'feedback opens in the browser');
    assert.equal(await welcome.isVisible('#feedback-error'), false);
    await welcome.click('#hello-next');
    assert.equal(await welcome.textContent('#step-count'), 'Step 2 of 3');
    assert.equal(await welcome.locator('#themes .theme-card').count(), 12);
    assert.equal(await welcome.locator('#themes .theme-card', { hasText: 'Riso' }).count(), 0);
    await welcome.click('#themes .theme-card:has-text("Harbor")');
    assert.equal(await welcome.evaluate(() => tinyThemes.current), 'harbor');
    assert.match(await welcome.getAttribute('.welcome-icon', 'src'), /harbor\.png$/, 'the app icon follows the theme');
    await welcome.click('#look-next');
    await welcome.waitForSelector('#step-ai:not([hidden]) .assistant-row');
    assert.equal(await welcome.textContent('#step-count'), 'Step 3 of 3');
    assert.equal(await welcome.textContent('#step-ai h2'), 'Let AI assistants use your tasks');
    assert.equal(await welcome.locator('.assistant-apps .assistant-row').count(), 2, 'only apps found on this computer');
    assert.equal(await welcome.isChecked('.assistant-master input'), true, 'AI access starts on');
    await welcome.click('.assistant-row:has-text("Claude") .switch');
    await welcome.waitForSelector('#assistants-status:has-text("Claude can now use your tasks")');
    await welcome.click('.assistant-row:has-text("Codex") .switch');
    await welcome.waitForSelector('#assistants-status:has-text("Codex no longer has TinyTasks")');
    await welcome.click('.assistant-master .switch');
    await welcome.waitForSelector('.assistant-apps.off');
    assert.equal(await welcome.isDisabled('.assistant-row:has-text("Claude") input'), true, 'app switches wait for the main switch');
    assert.equal(await welcome.evaluate(() => testState.assistants.on), false);
    await welcome.click('.assistant-master .switch');
    await welcome.waitForSelector('.assistant-apps:not(.off)');
    // While the app's settings change, the words beside the switch say so, and the switch waits.
    await welcome.evaluate(() => { testState.assistantDelay = 400; });
    await welcome.click('.assistant-row:has-text("Claude") .switch');
    await welcome.waitForSelector('.assistant-row:has-text("Claude") .assistant-state:text-is("Turning off…")');
    assert.equal(await welcome.isDisabled('.assistant-row:has-text("Claude") input'), true, 'the switch waits for the answer');
    await welcome.waitForSelector('.assistant-row:has-text("Claude") .assistant-state:text-is("Off")');
    assert.equal(await welcome.isChecked('.assistant-row:has-text("Claude") input'), false);
    // A change that didn't reach the file: the switch goes back to what the file says, with a reason.
    await welcome.evaluate(() => { testState.assistantDelay = 0; testState.assistantNoop = true; });
    await welcome.click('.assistant-row:has-text("Claude") .switch');
    await welcome.waitForSelector('#assistants-status:has-text("couldn\'t add itself to Claude")');
    assert.equal(await welcome.isChecked('.assistant-row:has-text("Claude") input'), false, 'the switch matches the file');
    assert.equal(await welcome.textContent('.assistant-row:has-text("Claude") .assistant-state'), 'Off');
    await welcome.evaluate(() => { testState.assistantNoop = false; });
    await welcome.click('#copy-setup');
    assert.match(await welcome.evaluate(() => window.testClipboard), /"tinytasks"/);
    await welcome.click('#ai-done');
    assert.equal(await welcome.evaluate(() => testState.calls.some(c => c.cmd === 'close_welcome')), true);
    await welcome.evaluate(() => tinyThemes.select('parchment'));
    await welcome.close();

    // ---- Every theme, light and dark: text passes 4.5:1 on what it sits on ----
    const main = await context.newPage();
    main.on('pageerror', e => errors.push(e.message));
    await main.setViewportSize({ width: 900, height: 600 });
    await main.goto(ui('index.html'));
    await main.evaluate(() => localStorage.setItem('sidebar', '1'));
    await main.reload();
    await main.locator('.task').first().waitFor();
    await main.locator('#sidebar').waitFor();
    const note = await context.newPage();
    note.on('pageerror', e => errors.push(e.message));
    await note.goto(`${ui('index.html')}?task=1`);
    await note.locator('.task').first().waitFor();
    const colors = page => page.evaluate(() => {
      const v = name => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
      const probe = (color, bg) => { const el = document.createElement('i'); el.style.color = color; el.style.background = bg; document.body.append(el); const cs = getComputedStyle(el); const r = [cs.color, cs.backgroundColor]; el.remove(); return r; };
      return {
        page: [['ink', probe(v('--ink'), v('--list-bg'))], ['muted', probe(v('--muted'), v('--list-bg'))], ['soft', probe(v('--soft'), v('--list-bg'))],
          ['sidebar ink', probe(v('--side-ink'), v('--side'))], ['sidebar muted', probe(v('--side-muted'), v('--side'))],
          ['sticky ink', probe(v('--ink'), v('--note-bg'))], ['sticky muted', probe(v('--muted'), v('--note-bg'))]],
        main: getComputedStyle(document.querySelector('main')).backgroundColor, listBg: probe('', v('--list-bg'))[1],
        sidebar: getComputedStyle(document.querySelector('#sidebar')).backgroundImage + getComputedStyle(document.querySelector('#sidebar')).backgroundColor,
      };
    });
    const failures = [];
    for (const theme of await main.evaluate(() => tinyThemes.catalog.map(t => t.id))) {
      for (const mode of ['light', 'dark']) {
        await main.evaluate(([t, m]) => { tinyThemes.select(t); tinyThemes.setMode(m); }, [theme, mode]);
        await main.waitForFunction(() => !document.documentElement.classList.contains('theme-fading')); // colors fade in first
        const c = await colors(main);
        for (const [what, [fg, bg]] of c.page) if (ratio(fg, bg) < 4.5) failures.push(`${theme} ${mode} ${what} ${ratio(fg, bg).toFixed(2)}`);
        assert.equal(c.main, c.listBg, `${theme} ${mode}: the task list sits on its own surface`);
        await note.waitForFunction(([t, m]) => document.documentElement.dataset.theme === t && document.documentElement.dataset.scheme === m, [theme, mode]);
        await note.waitForFunction(() => !document.documentElement.classList.contains('theme-fading'));
        const sticky = await note.evaluate(() => ({ strip: getComputedStyle(document.querySelector('#note-handle')).backgroundColor, body: getComputedStyle(document.body).backgroundImage + ' ' + getComputedStyle(document.body).backgroundColor,
          surface: getComputedStyle(document.documentElement).getPropertyValue('--note-surface').trim(),
          want: (() => { const el = document.createElement('i'); el.style.background = 'var(--note-strip)'; document.body.append(el); const c = getComputedStyle(el).backgroundColor; el.remove(); return c; })() }));
        assert.equal(sticky.strip, sticky.want, `${theme} ${mode}: the strip is the note's own color, a step darker or lighter`);
        if (sticky.surface.startsWith('linear-gradient')) assert.match(sticky.body, /gradient/, `${theme} ${mode}: gradient stickies`);
      }
    }
    assert.deepEqual(failures, [], 'contrast');

    // ---- Snowfall: snow over the sidebar, lights across the top; nothing else has a scene ----
    await main.evaluate(() => { tinyThemes.select('snowfall'); tinyThemes.setMode('light'); });
    assert.equal(await main.evaluate(() => document.documentElement.dataset.scene), 'snowfall');
    assert.match(await main.evaluate(() => getComputedStyle(document.querySelector('#sidebar')).animationName), /snowfall/);
    assert.match(await main.evaluate(() => getComputedStyle(document.querySelector('body > header')).backgroundImage), /svg/);
    await main.screenshot({ path: '/tmp/tinytasks-snowfall.png' });
    await main.evaluate(() => { tinyThemes.select('harbor'); });
    await main.screenshot({ path: '/tmp/tinytasks-harbor.png' });
    await main.emulateMedia({ reducedMotion: 'reduce' });
    await main.evaluate(() => { tinyThemes.select('snowfall'); });
    assert.equal(await main.evaluate(() => getComputedStyle(document.querySelector('#sidebar')).animationName), 'none', 'still under reduced motion');
    await main.evaluate(() => tinyThemes.select('parchment'));
    assert.equal(await main.evaluate(() => document.documentElement.dataset.scene), undefined);

    assert.deepEqual(errors, []);
    console.log('PASS: first start (welcome, look, AI apps), 12 themes x light/dark contrast, single-color stickies, Snowfall scene.');
  } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exit(1); });
