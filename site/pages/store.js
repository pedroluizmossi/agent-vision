// Lê o catálogo da Loja, o mesmo que o app consulta, e desenha as capas. Nada é copiado para o site: um pacote novo aparece aqui
// quando é publicado no agent-vision-store. Os textos do catálogo entram como texto, nunca como HTML.
{
const REPO = 'https://github.com/pedroluizmossi/agent-vision-store';
const BASE = 'https://pedroluizmossi.github.io/agent-vision-store/';
const RAW = 'https://raw.githubusercontent.com/pedroluizmossi/agent-vision-store/';

const TYPES = {
  plugin: ['Plugin', 'plugins', 'Um programa que acrescenta telas ao app e ferramentas para os agents. Só liga depois que você aprova o que ele pede.', 'gear'],
  theme: ['Tema', 'temas', 'Troca as cores do app, no modo claro e no escuro.', 'sprout'],
  skin: ['Visual do Mundo', 'visuais do Mundo', 'Troca o cenário do Mundo, a tela em que cada equipe de agents trabalha num terreno.', 'planet'],
  mascot: ['Mascote', 'mascotes', 'O companheiro que aparece na conversa e mostra, com gestos, o que o agent está fazendo.', 'cat'],
  icon: ['Ícone do app', 'ícones do app', 'Troca o ícone do cabeçalho, da janela e da bandeja do sistema.', 'owl'],
  connection: ['Servidor MCP', 'servidores MCP', 'Dá aos agents as ferramentas de um serviço de fora, como a consulta à documentação de uma biblioteca.', 'compass'],
  skill: ['Skill', 'skills', 'Um texto que ensina os agents a fazer algo do jeito certo. Você lê inteiro antes de instalar.', 'book'],
  preset: ['Preset', 'presets', 'Um agent já configurado para um tipo de trabalho.', 'robot'],
  workflow: ['Workflow', 'workflows', 'Uma sequência de passos com agents, que você roda quantas vezes quiser.', 'comet'],
};

const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids.filter(k => k != null)); return e; };
const styled = (e, vars) => { for (const [k, v] of Object.entries(vars)) e.style.setProperty(k, v); return e; };
const pt = text => text?.pt ?? '';
const latest = pkg => pkg.versions.find(v => v.version === pkg.latest) ?? pkg.versions[0];
const typeLine = pkg => pkg.types.map((t, i) => { const name = TYPES[t]?.[0] ?? t; return i ? name.toLowerCase() : name; }).join(' e ');

// O app tira da vitrine a versão que a loja desligou. Uma regra que não dá para ler também tira.
const numbers = v => v.split(/[.+-]/, 3).map(Number);
const compare = (a, b) => { const [x, y] = [numbers(a), numbers(b)]; const i = x.findIndex((n, j) => n !== y[j]); return i < 0 ? 0 : x[i] - y[i]; };
const matches = (rule, version) => rule.split(',').every(part => {
  const m = /^\s*(<=|>=|<|>|=)\s*(\d+\.\d+\.\d+)\s*$/.exec(part);
  if (!m) return true;
  const d = compare(version, m[2]);
  return { '<': d < 0, '<=': d <= 0, '>': d > 0, '>=': d >= 0, '=': d === 0 }[m[1]];
});

const load = async () => {
  const res = await fetch(BASE + 'index.json');
  if (!res.ok) throw new Error(String(res.status));
  const index = await res.json();
  const off = (index.revoked ?? []).filter(r => r.action === 'disable');
  const packages = index.packages.filter(p => !off.some(r => r.id === p.id && matches(r.versions, p.latest)));
  if (!packages.length) throw new Error('empty');
  const find = id => packages.find(p => p.id === id);
  return {
    packages,
    featured: (index.featured ?? []).filter(f => find(f.id)).map(f => ({ pkg: find(f.id), title: pt(f.title) || pt(find(f.id).name), text: pt(f.text) || pt(find(f.id).summary) })),
    collections: (index.collections ?? [])
      .map(c => ({ ...c, packages: c.packages.filter(p => find(p.id)).map(p => ({ pkg: find(p.id), why: pt(p.why) })) }))
      .filter(c => c.packages.length > 1),
  };
};

/** "7 plugins, 3 temas e 1 visual do Mundo", do tipo com mais pacotes para o com menos. */
const count = packages => {
  const parts = Object.keys(TYPES).map(t => [t, packages.filter(p => p.types.includes(t)).length]).filter(([, n]) => n).sort((a, b) => b[1] - a[1])
    .map(([t, n]) => n + ' ' + (n > 1 ? TYPES[t][1] : TYPES[t][0].replace(/^./, c => c.toLowerCase())));
  return new Intl.ListFormat('pt-BR').format(parts);
};

// --- Capas ---------------------------------------------------------------------------------------

/** Um arquivo do pacote, na versão que o catálogo mostra. */
const art = (pkg, item, name) => /^[\w./-]+$/.test(name) ? RAW + [pkg.id + '-' + pkg.latest, 'packages', pkg.id, item.path, name].filter(Boolean).join('/') : '';
const media = image => /^[0-9a-f]{64}$/.test(image.sha256) ? BASE + 'media/' + image.sha256 + '.webp' : '';
const shot = image => make('picture', {},
  make('source', { media: '(prefers-color-scheme:dark)', srcset: media(image.dark) }),
  make('img', { src: media(image.light), alt: pt(image.alt), loading: 'lazy' }));

/** Um gesto do mascote. A folha tem os gestos em fila, com os quadros de cada um juntos. */
const mascot = (pkg, mood) => {
  const item = pkg.items.find(i => i.type === 'mascot'), { spec } = item;
  const at = Math.max(0, spec.moods.indexOf(mood)) * spec.frames, last = spec.moods.length * spec.frames - 1;
  return styled(make('i', { className: 'masc' }), {
    'background-image': 'url("' + art(pkg, item, spec.art) + '")', 'background-size': (last + 1) * 100 + '% 100%', 'aspect-ratio': spec.size.join('/'),
    '--from': at / last * 100 + '%', '--to': (at + spec.frames) / last * 100 + '%', '--n': spec.frames, '--t': spec.seconds + 's',
  });
};

/** O ícone, sozinho no meio da capa. */
const iconCover = pkg => { const item = pkg.items.find(i => i.type === 'icon'); return [make('img', { src: art(pkg, item, item.art), alt: '', loading: 'lazy' })]; };

/** O app em miniatura, metade no claro e metade no escuro. */
const themeCover = pkg => {
  const { colors } = pkg.items.find(i => i.type === 'theme');
  return [0, 1].map(mode => {
    const half = make('span', { className: 'half' });
    for (const [name, pair] of Object.entries(colors)) if (/^oklch\([\d. %/]+\)$/.test(pair[mode])) half.style.setProperty('--t-' + name, pair[mode]);
    half.innerHTML = '<span class="side"><i></i><i></i><i></i></span><span class="body"><span><i></i><i></i><i></i></span><b></b></span>';
    return half;
  });
};

/** Um pedaço do Mundo: a casa e um terreno, com as medidas do pacote. */
const skinCover = pkg => {
  const item = pkg.items.find(i => i.type === 'skin'), { home, pieces, terrains, water, sea } = item.spec;
  const url = name => 'url("' + art(pkg, item, name) + '")';
  const land = terrains.find(t => t.spots.length > 1) ?? terrains[0];
  const piece = (p, x, y) => styled(make('i'), { left: x + 'px', top: y + 'px', width: p.size[0] + 'px', height: p.size[1] + 'px', 'background-image': url(p.art), 'background-size': (p.frames ?? 1) * 100 + '% 100%' });
  const standing = (name, place) => pieces[name] && place && piece(pieces[name], place[0] - pieces[name].foot[0], place[1] - pieces[name].foot[1]);
  const width = home.size[0] + land.size[0] + 40;
  const scene = make('span', { className: 'scene' }, piece(home, 0, 0),
    ...['house', 'mill', 'tower'].map(n => standing(n, home.places[n])), piece(land, home.size[0] + 40, 0));
  styled(scene, { width: width + 'px', height: Math.max(home.size[1], land.size[1]) + 'px', '--w': width });
  const sky = make('span', { className: 'sky' }, scene);
  if (/^#[0-9a-f]{6}$/i.test(sea[0])) sky.style.backgroundColor = sea[0];
  if (water) sky.style.backgroundImage = url(water.art);
  return [sky];
};

const DRAWN = {
  text: c => [make('s', { textContent: pt(c.before) }), make('b', { textContent: pt(c.title) }), make('span', { textContent: pt(c.text) })],
  document: c => [make('b', { textContent: pt(c.title) }), make('small', { textContent: pt(c.note) }), make('strong', { textContent: pt(c.heading) }), make('span', { textContent: pt(c.text) })],
  question: c => [make('span', { className: 'ask', textContent: pt(c.ask) }), make('code', { textContent: c.tool }), make('b', { textContent: pt(c.answer) })],
  flow: c => c.steps.map(column => make('span', { className: 'col' }, ...column.map(s => make('b', { className: s.strong ? 'strong' : '', textContent: pt(s.name) })))),
};

const MOODS = ['working', 'thinking', 'done', 'resting'];
const cover = pkg => {
  const c = pkg.page?.cover, box = (kind, kids) => make('span', { className: 'cv cv-' + kind }, make('span', { className: 'in-cv' }, ...kids));
  try {
    if (c?.kind === 'image') return box('image', [shot(c.image)]);
    if (DRAWN[c?.kind]) return box(c.kind, DRAWN[c.kind](c));
    if (pkg.types.includes('icon')) return box('icon', iconCover(pkg));
    if (pkg.types.includes('theme')) return box('theme', themeCover(pkg));
    if (pkg.types.includes('mascot')) return box('mascot', MOODS.map(m => mascot(pkg, m)));
    if (pkg.types.includes('skin')) return box('skin', skinCover(pkg));
  } catch { /* um formato que o site ainda não conhece: fica a capa simples */ }
  return box('plain', [make('img', { src: 'bots/' + (TYPES[pkg.types[0]]?.[3] ?? 'gear') + '.svg', alt: '' }), make('b', { textContent: pt(pkg.name) })]);
};

/** O cartão de um pacote. O link abre a página dele. */
const card = (pkg, { title = pt(pkg.name), text = pt(pkg.summary), big = false } = {}) => make('a', { className: big ? 'pk big' : 'pk', href: 'loja.html#' + pkg.id },
  cover(pkg), make('span', { className: 'tx' }, make('small', { textContent: title === pt(pkg.name) ? typeLine(pkg) : pt(pkg.name) + ', ' + typeLine(pkg).toLowerCase() }), make('b', { textContent: title }), make('span', { textContent: text })));

window.LOJA = { load, count, cover, card, mascot, shot, make, pt, latest, typeLine, TYPES, repo: REPO };
}
