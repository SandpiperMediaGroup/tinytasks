// The first-start guide, in its own window: a short welcome and a note from Evan, pick a look, and let AI apps use
// the tasks. It shows once per computer, and never to someone who already had a task list
// when they updated (src/app.rs, first_start). Every step can be skipped.
const { invoke } = window.__TAURI__.core;
const $ = id => document.getElementById(id);
if (/Mac/.test(navigator.platform)) document.body.classList.add("mac-titlebar");

const steps = ["hello", "look", "ai"];
function step(name) {
  for (const s of steps) $(`step-${s}`).hidden = s !== name;
  $("step-count").textContent = `Step ${steps.indexOf(name) + 1} of 3`;
  if (name === "ai") tinyAssistants.render($("assistants"), $("assistants-status"));
  $(`step-${name}`).querySelector("button.primary")?.focus({ preventScroll: true });
}
const close = () => invoke("close_welcome").catch(() => {});
tinyThemeCards($("appearance-modes"), $("themes"));
$("hello-next").onclick = () => step("look");
$("look-next").onclick = () => step("ai");
$("look-skip").onclick = () => step("ai");
$("ai-done").onclick = close;
$("send-feedback").onclick = async e => {
  e.preventDefault();
  $("feedback-error").hidden = true;
  try { await invoke("open_about_link", { destination: "feedback" }); }
  catch (err) { $("feedback-error").textContent = `Couldn't open the link: ${String(err)}`; $("feedback-error").hidden = false; }
};
$("copy-setup").onclick = async () => {
  try {
    const info = await invoke("app_info");
    await navigator.clipboard.writeText(JSON.stringify(info.mcp, null, 2));
    $("assistants-status").textContent = "Copied. Paste it into your app's MCP settings.";
  } catch { $("assistants-status").textContent = "Couldn't copy. Settings shows the setup to copy by hand."; }
  $("assistants-status").hidden = false;
};
document.addEventListener("keydown", e => {
  if (e.key === "Escape" || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "w")) { e.preventDefault(); close(); }
});
step("hello");
