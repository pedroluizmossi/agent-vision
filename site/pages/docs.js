{
const $ = id => document.getElementById(id);
const root = document.body.dataset.root;
const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };

// Menu em telas estreitas, e o item atual à vista.
const side = $('lado'), menu = $('menu');
const openMenu = open => { side.classList.toggle('open', open); menu.setAttribute('aria-expanded', open); };
menu.onclick = () => openMenu(!side.classList.contains('open'));
$('conteudo').addEventListener('click', () => openMenu(false));
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && side.classList.contains('open') && !$('search').open) {
    openMenu(false);
    menu.focus();
  }
});
document.querySelector('.mobile-index').addEventListener('click', e => {
  if (e.target.closest('a')) e.currentTarget.open = false;
});
const current = side.querySelector('[aria-current],.on');
if (current) side.scrollTop = current.offsetTop - side.clientHeight / 2;

document.querySelectorAll('.code').forEach(box => {
  const button = make('button', { type: 'button', textContent: 'Copiar' });
  button.onclick = async () => {
    try { await navigator.clipboard.writeText(box.querySelector('pre').textContent); button.textContent = 'Copiado'; }
    catch { button.textContent = 'Selecione o texto'; }
    setTimeout(() => { button.textContent = 'Copiar'; }, 1600);
  };
  box.append(button);
});

// Marca, no sumário, a última seção que já passou pelo topo.
const links = [...document.querySelectorAll('.toc a')];
const heads = links.map(a => $(decodeURIComponent(a.hash.slice(1))));
if (links.length) {
  let waiting = false;
  const mark = () => {
    waiting = false;
    let at = heads.findLastIndex(h => h.getBoundingClientRect().top < 120);
    if (innerHeight + scrollY >= document.body.scrollHeight - 4) at = links.length - 1;
    links.forEach((a, i) => a.classList.toggle('on', i === at));
  };
  addEventListener('scroll', () => { if (!waiting) { waiting = true; requestAnimationFrame(mark); } }, { passive: true });
  mark();
}

if (window.mermaid) {
  const probe = document.querySelector('pre.mermaid');
  const dark = getComputedStyle(probe).colorScheme === 'dark' || matchMedia('(prefers-color-scheme:dark)').matches;
  mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: dark ? 'dark' : 'neutral', flowchart: { useMaxWidth: false }, sequence: { useMaxWidth: false }, fontFamily: 'Geist, system-ui, sans-serif' });
  // Um diagrama com erro não impede os outros, e o texto dele continua na página.
  mermaid.run({ querySelector: 'pre.mermaid', suppressErrors: true });
}

// Busca: o índice só é baixado quando ela abre.
const box = $('search'), input = $('q'), hits = $('hits');
const fold = s => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
let index, picked = 0;
const load = () => index ??= fetch(root + 'docs/busca.json')
  .then(r => { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
  .then(pages => pages.flatMap(p => p.s.map(([id, heading, text]) => ({
    page: p.p, url: p.p + (id ? '#' + id : ''), title: p.t, group: p.g, heading, text, t: fold(p.t), h: fold(heading), x: fold(text), adr: p.p.includes('decisoes/'),
  }))));
const count = (text, word) => text.split(word).length - 1;
const search = (list, query) => {
  const words = fold(query).split(/\s+/).filter(w => w.length > 1);
  if (!words.length) return [];
  const scored = [];
  for (const s of list) {
    let score = 0;
    for (const w of words) {
      const part = (s.t.includes(w) ? (s.heading ? 6 : 30) : 0) + (s.h.includes(w) ? 20 : 0) + Math.min(5, count(s.x, w));
      if (!part) { score = 0; break; }
      score += part;
    }
    if (score) scored.push([s.adr ? score / 3 : score, s]);
  }
  return scored.sort((a, b) => b[0] - a[0]).map(x => x[1]);
};
// O texto sem acentos tem o mesmo comprimento do original quando cada letra acentuada é um caractere só.
const snippet = (s, query) => {
  const text = s.text.normalize('NFC'), folded = [...text].map(c => fold(c)[0] ?? c).join('');
  const words = fold(query).split(/\s+/).filter(w => w.length > 1);
  const at = Math.max(0, Math.min(...words.map(w => folded.indexOf(w)).filter(i => i >= 0), text.length) );
  const start = at >= text.length ? 0 : Math.max(0, at - 50);
  const out = make('small');
  let i = start;
  const end = Math.min(text.length, start + 170);
  if (start) out.append('…');
  while (i < end) {
    const next = words.map(w => [folded.indexOf(w, i), w.length]).filter(([p]) => p >= 0 && p < end).sort((a, b) => a[0] - b[0])[0];
    if (!next) { out.append(text.slice(i, end)); break; }
    out.append(text.slice(i, next[0]), make('mark', { textContent: text.slice(next[0], next[0] + next[1]) }));
    i = next[0] + next[1];
  }
  if (end < text.length) out.append('…');
  return out;
};
const pick = i => {
  const all = [...hits.querySelectorAll('a')];
  if (!all.length) return;
  picked = (i + all.length) % all.length;
  all.forEach((a, j) => a.classList.toggle('on', j === picked));
  all[picked].scrollIntoView({ block: 'nearest' });
};
const show = async () => {
  const query = input.value.trim();
  if (query.length < 2) { hits.replaceChildren(make('p', { textContent: 'Digite o nome de uma tela, um comando ou uma variável.' })); return; }
  try {
    const found = search(await load(), query);
    if (query !== input.value.trim()) return;
    if (!found.length) { hits.replaceChildren(make('p', { textContent: `Nada encontrado para "${query}". Tente uma palavra só.` })); return; }
    const groups = new Map();
    for (const section of found) {
      if (!groups.has(section.page)) groups.set(section.page, []);
      groups.get(section.page).push(section);
    }
    hits.replaceChildren();
    for (const sections of groups.values()) {
      const title = sections[0].title;
      const group = make('section', {}, make('h3', { textContent: title }));
      const more = make('button', { type: 'button', textContent: 'Mais em ' + title });
      let shown = 0;
      const append = size => {
        more.remove();
        const next = sections.slice(shown, shown + size).map(s => make('a', {
          href: root + 'docs/' + s.url, onclick: () => box.close(),
        }, make('b', { textContent: s.heading || 'Visão geral' }), snippet(s, query)));
        group.append(...next);
        shown += next.length;
        if (shown < sections.length) group.append(more);
        return next[0];
      };
      more.onclick = () => append(8)?.focus();
      append(4);
      hits.append(group);
    }
    pick(0);
  } catch {
    index = undefined;
    hits.replaceChildren(make('p', { textContent: 'Não consegui carregar a busca. Confira a conexão e tente de novo.' }));
  }
};
const openSearch = () => { if (!box.open) box.showModal(); input.select(); load().catch(() => { index = undefined; }); show(); };
$('find').onclick = openSearch;
input.oninput = show;
input.onkeydown = e => {
  if (e.key === 'ArrowDown') { e.preventDefault(); pick(picked + 1); }
  if (e.key === 'ArrowUp') { e.preventDefault(); pick(picked - 1); }
  if (e.key === 'Enter') hits.querySelector('.on')?.click();
};
box.onclick = e => { if (e.target === box) box.close(); };
addEventListener('keydown', e => {
  const typing = e.target.closest?.('input,textarea,select');
  if ((e.key === '/' && !typing) || (e.key.toLowerCase() === 'k' && (e.ctrlKey || e.metaKey))) { e.preventDefault(); openSearch(); }
});
}
