// The tray preview page (ui/tray-preview.html): rows, times, late, "N more", the empty
// state, and that every layout fits the height src/traypreview.rs gives the window.
// Run: node scripts/tray-preview-smoke.cjs
const { chromium } = require("playwright");
const path = require("path");
const assert = require("assert");

const page_url = "file://" + path.join(__dirname, "..", "ui", "tray-preview.html");
// Keep in step with height() in src/traypreview.rs.
const height = p => 40 + (p.rows.length ? p.rows.length * 28 : 30) + (p.more ? 26 : 0) + 10;
const row = (id, title, extra = {}) => ({ id, title, time: null, late: false, ...extra });

(async () => {
  const browser = await chromium.launch();
  const cases = [
    { view: "desk", name: "My Desk", empty: "Nothing on your desk.", more: 0,
      rows: [row(1, "Approve the PR", { time: "09:30" }), row(2, "A very long title ".repeat(8))] },
    { view: "today", name: "Today", empty: "Nothing due today.", more: 3,
      rows: Array.from({ length: 8 }, (_, i) => row(i + 1, `Task ${i + 1}`, { late: i === 0 })) },
    { view: "today", name: "Today", empty: "Nothing due today.", more: 0, rows: [] },
  ];
  for (const data of cases) {
    for (const theme of ["parchment", "harbor"]) {
      const page = await browser.newPage({ viewport: { width: 280, height: height(data) } });
      await page.addInitScript(t => localStorage.setItem("appearance", JSON.stringify({ theme: t, mode: "auto" })), theme);
      await page.goto(page_url);
      await page.evaluate(d => window.tinyTrayPreview.render(d), data);
      const got = await page.evaluate(() => ({
        overflow: document.documentElement.scrollHeight - innerHeight,
        name: document.getElementById("name").textContent,
        count: document.getElementById("count").textContent,
        rows: [...document.querySelectorAll("li .title")].map(t => t.textContent),
        times: [...document.querySelectorAll("li .time")].map(t => t.textContent),
        late: document.querySelectorAll("li .late").length,
        more: document.querySelector(".more")?.textContent ?? null,
        empty: document.querySelector(".empty")?.textContent ?? null,
        clipped: [...document.querySelectorAll("li .title")].some(t => t.getBoundingClientRect().right > innerWidth),
      }));
      const label = `${theme} ${data.name} ${data.rows.length}`;
      assert.strictEqual(got.overflow, 0, `${label}: content fits the window`);
      assert.strictEqual(got.name, data.name);
      assert.deepStrictEqual(got.rows, data.rows.map(r => r.title));
      assert.strictEqual(got.late, data.rows.filter(r => r.late).length);
      assert.ok(!got.clipped, `${label}: long titles end in an ellipsis`);
      if (data.rows.some(r => r.time)) assert.match(got.times[0], /^9:30\s?AM$/i, `${label}: desk clock`);
      assert.strictEqual(got.more, data.more ? `${data.more} more` : null);
      assert.strictEqual(got.empty, data.rows.length ? null : data.empty);
      assert.strictEqual(got.count, data.rows.length + data.more ? String(data.rows.length + data.more) : "");
      await page.close();
    }
  }
  await browser.close();
  console.log("tray preview smoke: ok");
})().catch(e => { console.error(e); process.exit(1); });
