// Reads the project's release notes straight from GitHub. Nothing is copied into the site.
{
const REPO = 'pedroluizmossi/agent-vision';
const API = `https://api.github.com/repos/${REPO}/releases?per_page=100`;
const KEY = 'av.releases', TTL = 15 * 60 * 1000;

const keep = list => list
  .filter(r => !r.draft && !r.prerelease)
  .map(r => ({ tag: r.tag_name, date: r.published_at, url: r.html_url, body: (r.body || '').replace(/\r/g, '') }))
  .sort((a, b) => b.date.localeCompare(a.date));

const get = async url => {
  const res = await fetch(url);
  if (!res.ok) throw new Error(String(res.status));
  return keep(await res.json());
};

const load = async () => {
  let cached;
  try { cached = JSON.parse(localStorage.getItem(KEY)); } catch { /* storage unavailable */ }
  if (cached && Date.now() - cached.at < TTL) return cached.list;
  try {
    const list = await get(API);
    try { localStorage.setItem(KEY, JSON.stringify({ at: Date.now(), list })); } catch { /* storage unavailable */ }
    return list;
  } catch (error) {
    // Rate limit or no network: an older copy from this browser is better than nothing.
    if (cached) return cached.list;
    if (window.AV_SNAPSHOT) return get(window.AV_SNAPSHOT);
    throw error;
  }
};

const plain = s => s
  .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
  .replace(/\s*\((?:(?:#\d+|ADR \d+)(?:,\s*|\s+e\s+)?)+\)/g, '')
  .replace(/[*`_]{1,2}(?=\S)|(?<=\S)[*`_]{1,2}/g, m => (m.includes('_') ? m : ''))
  .replace(/\s+/g, ' ').trim();

const section = (body, names) => {
  const parts = body.split(/^## /m).slice(1);
  const hit = parts.find(p => names.test(p));
  return hit && hit.slice(hit.indexOf('\n') + 1);
};

// The main points of a release, as { title, text }.
const highlights = body => {
  const main = section(body, /^(Destaques|Novidades|O que dá para fazer)/);
  if (main) {
    const blocks = main.split(/^### /m).slice(1);
    if (blocks.length) return blocks.map(b => {
      const [title, ...rest] = b.split('\n');
      let first = rest.find(l => l.trim()) || '';
      // Some notes open with how it used to be. In that case, the first bullet carries the news.
      const bullet = rest.find(l => /^[-*]\s/.test(l));
      if (bullet && /\b(era|tinha|mostrava|exigia|abria|parava)\b/.test(first) && !/\bagora\b/i.test(first)) first = bullet;
      return { title: plain(title), text: plain(first.replace(/^[-*]\s+/, '')) };
    });
    const items = [...main.matchAll(/^[-*]\s+\*\*(.+?)\*\*:?\s*(.*)$/gm)];
    if (items.length) return items.map(m => ({ title: plain(m[1]).replace(/:$/, ''), text: plain(m[2]) }));
  }
  return [...body.matchAll(/^\*\s+(?:feat|fix)(?:\([^)]*\))?:\s*(.+?)\s+by @/gm)]
    .slice(0, 6)
    .map(m => ({ title: m[1][0].toUpperCase() + m[1].slice(1), text: '' }));
};

const day = iso => new Date(iso).toLocaleDateString('pt-BR', { day: 'numeric', month: 'long', year: 'numeric' });
window.AV = { load, highlights, day, repo: `https://github.com/${REPO}` };
}
