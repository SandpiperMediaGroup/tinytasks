// Copying tasks as rich text, so a sticky note pastes into OneNote, Word, Outlook, Teams and mail
// with its formatting instead of as Markdown symbols. The same idea as TinyNotes' clipboard.js.
//
// The clipboard gets two versions: plain, semantic HTML for apps that take formatting (OneNote
// and Word ignore classes and style sheets, so the few styles are inline), and Markdown for
// plain-text places. A task copies as its title, its details, and its subtasks as ☐ and ☑ items,
// since a pasted checkbox isn't kept.
const TinyClipboard = (() => {
  const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const SAFE = /^(https?:|mailto:)/i;

  /** Details text as HTML: paragraphs, line breaks, Markdown and plain links. */
  function detailsHtml(text) {
    const inline = line => {
      let out = '', at = 0;
      const re = /\[([^\]\n]+)\]\(([^)\s]+)\)|(?:https?:\/\/|mailto:)[^\s<>]+/gi;
      for (let m; (m = re.exec(line));) {
        out += esc(line.slice(at, m.index));
        const label = m[1] ?? m[0].replace(/[.,;!?)]+$/, ''), url = m[2] ?? label;
        out += SAFE.test(url) ? `<a href="${esc(url)}">${esc(label)}</a>` : esc(m[1] ?? m[0]);
        at = m[1] != null ? re.lastIndex : m.index + label.length;
        re.lastIndex = at;
      }
      return out + esc(line.slice(at));
    };
    return String(text || '').trim().split(/\n{2,}/).filter(Boolean).map(block => {
      const lines = block.split('\n');
      const bullets = lines.every(l => /^\s*[-*]\s+/.test(l));
      if (bullets) return `<ul>${lines.map(l => `<li>${inline(l.replace(/^\s*[-*]\s+/, ''))}</li>`).join('')}</ul>`;
      return `<p>${lines.map(inline).join('<br>')}</p>`;
    }).join('');
  }

  const done = t => t.done_at != null;

  /** A whole task (with its subtasks) as HTML and Markdown. */
  function task(t, children = []) {
    const subs = children.map(c => done(c) ? `<li><s>☑ ${esc(c.title)}</s></li>` : `<li>☐ ${esc(c.title)}</li>`).join('');
    const title = done(t) ? `<s>${esc(t.title)}</s>` : esc(t.title);
    const html = `<h2>${title}</h2>${detailsHtml(t.details)}${subs ? `<ul style="list-style:none;padding-left:0">${subs}</ul>` : ''}`;
    const lines = [`## ${done(t) ? '~~' + t.title + '~~' : t.title}`];
    if (t.details?.trim()) lines.push('', t.details.trim());
    if (children.length) lines.push('', ...children.map(c => `- [${done(c) ? 'x' : ' '}] ${c.title}`));
    return { html, text: lines.join('\n') + '\n' };
  }

  /** Several tasks, one after another, each under its own title. */
  function join(items) {
    return { html: items.map(i => i.html).join(''), text: items.map(i => i.text).join('\n') };
  }

  return { task, join, detailsHtml };
})();
