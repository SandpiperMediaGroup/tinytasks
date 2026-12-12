const { invoke } = window.__TAURI__.core;
const $ = id => document.getElementById(id);
const settings = document.body;
const sidebarInput = $("show-sidebar");
const updateSidebar = () => { try { sidebarInput.checked = localStorage.getItem("sidebar") === "1"; } catch {} };
updateSidebar();
sidebarInput.onchange = () => { try { localStorage.setItem("sidebar", sidebarInput.checked ? "1" : "0"); } catch {} };
window.addEventListener("storage", e => { if (e.key === "sidebar" || e.key == null) updateSidebar(); });
if (/Mac/.test(navigator.platform)) {
  settings.classList.add("mac-titlebar");
  $("show-tray-label").textContent = "Show icon in the menu bar";
  $("show-tray-description").textContent = "Shows how many tasks are open. When it’s off, click TinyTasks in the Dock to bring the window back.";
  $("start-hidden-description").textContent = "Click TinyTasks in the Dock to bring the window back.";
}
const trayInput = $("show-tray");
invoke("get_show_tray").then(on => { trayInput.checked = on; }).catch(() => { trayInput.checked = true; });
trayInput.onchange = async () => {
  try { await invoke("set_show_tray", { on: trayInput.checked }); }
  catch { trayInput.checked = !trayInput.checked; }
};
// Startup: both saved per computer, like the tray icon.
const startHidden = $("start-hidden"), startStickies = $("start-stickies");
invoke("get_startup").then(s => { startHidden.checked = s.hidden; startStickies.checked = s.stickies; })
  .catch(() => { startHidden.checked = false; startStickies.checked = true; });
for (const [input, key] of [[startHidden, "hidden"], [startStickies, "stickies"]]) {
  input.onchange = async () => {
    try { await invoke("set_startup", { [key]: input.checked }); }
    catch { input.checked = !input.checked; }
  };
}
for (const link of settings.querySelectorAll("[data-about-link]")) {
  link.onclick = async e => {
    e.preventDefault();
    const error = $(link.dataset.aboutLink === "agent-setup" ? "mcp-status" : "about-error");
    error.hidden = true;
    try { await invoke("open_about_link", { destination: link.dataset.aboutLink }); }
    catch (err) {
      error.textContent = `Couldn't open the link: ${String(err)}`;
      error.hidden = false;
    }
  };
}
const macKeyboard = /Mac|iPhone|iPad/.test(navigator.platform);
for (const key of settings.querySelectorAll("[data-key]")) {
  const primary = key.dataset.key === "primary";
  key.textContent = primary ? (macKeyboard ? "⌘" : "Ctrl") : (macKeyboard ? "⌥" : "Alt");
  key.setAttribute("aria-label", primary ? (macKeyboard ? "Command" : "Control") : (macKeyboard ? "Option" : "Alt"));
}

tinyThemeCards($("appearance-modes"), $("themes"));
tinyAssistants.render($("assistants"), $("assistants-status"));

let mcpConfiguration = "";
invoke("app_info").then(info => {
  $("installed-version").textContent = `Version ${info.version}`;
  mcpConfiguration = JSON.stringify(info.mcp, null, 2);
  $("mcp-config").textContent = mcpConfiguration;
  $("copy-mcp").disabled = false;
}).catch(() => {
  $("installed-version").textContent = "Version unavailable";
  $("mcp-config").textContent = "Could not load the server configuration. Reopen Settings to try again.";
});
$("copy-mcp").onclick = async () => {
  try {
    if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(mcpConfiguration);
    else {
      const range = document.createRange(); range.selectNodeContents($("mcp-config"));
      const selection = getSelection(); selection.removeAllRanges(); selection.addRange(range);
      if (!document.execCommand("copy")) throw new Error("Clipboard unavailable");
      selection.removeAllRanges(); $("copy-mcp").focus();
    }
    $("mcp-status").textContent = "Configuration copied.";
  } catch { $("mcp-status").textContent = "Could not copy. Select the configuration above and copy it."; }
  $("mcp-status").hidden = false;
};
function showUpdate(status) {
  $("installed-version").textContent = `Version ${status.current_version}`;
  $("settings-download").hidden = !status.update_available;
  $("update-status").textContent = status.update_available ? `Version ${status.latest_version} is available.` : status.latest_version ? "You’re up to date." : "";
  $("update-status").hidden = !$("update-status").textContent;
}
async function checkUpdates(force) {
  $("check-updates").disabled = true;
  if (force) { $("update-status").textContent = "Checking…"; $("update-status").hidden = false; }
  try { showUpdate(await invoke("check_for_updates", { force })); }
  catch (err) { if (force) { $("update-status").textContent = String(err); $("update-status").hidden = false; } }
  finally { $("check-updates").disabled = false; }
}
$("check-updates").onclick = () => checkUpdates(true);
$("settings-download").onclick = async () => {
  try { await invoke("open_about_link", { destination: "releases" }); }
  catch (err) { $("update-status").textContent = `Couldn't open the download: ${String(err)}`; $("update-status").hidden = false; }
};
window.__TAURI__.event.listen("updates-changed", event => showUpdate(event.payload));
checkUpdates(false);

document.addEventListener("keydown", async e => {
  if (e.key === "Escape" || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "w")) {
    e.preventDefault();
    try { await invoke("close_settings"); }
    catch (err) {
      $("about-error").textContent = `Couldn't close Settings: ${String(err)}`;
      $("about-error").hidden = false;
    }
  }
});

// The menus open Settings at a section: About, Check for Updates, Keyboard Shortcuts, Connect Your Agents.
function showSection(section) {
  const page = { updates: "about", "mcp-settings": "agents" }[section] || section;
  settingsNav.show(page);
  if (section === "updates") checkUpdates(true);
}
if (location.hash.length > 1) showSection(location.hash.slice(1));
window.__TAURI__.event.listen("settings-section", e => showSection(String(e.payload)));
