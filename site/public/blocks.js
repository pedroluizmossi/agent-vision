// Abas e botão de copiar dos blocos MDX (site/blocks.mjs). Sem este arquivo, os exemplos ficam todos à vista.
{
document.querySelectorAll('.av-blocks .av-snippet').forEach(box => {
  const caption = box.querySelector('figcaption'), name = caption.textContent;
  const button = document.createElement('button');
  button.type = 'button';
  let timer;
  const say = text => { button.textContent = text; button.setAttribute('aria-label', `${text}: ${name}`); };
  say('Copiar');
  button.onclick = async () => {
    try { await navigator.clipboard.writeText(box.querySelector('code').textContent); say('Copiado'); }
    catch { say('Selecione o texto'); }
    clearTimeout(timer);
    timer = setTimeout(say, 1600, 'Copiar');
  };
  caption.append(button);
});

document.querySelectorAll('.av-blocks .av-examples').forEach((group, g) => {
  const panels = [...group.querySelectorAll(':scope > .av-example')];
  const list = document.createElement('div');
  list.className = 'av-tabs';
  list.setAttribute('role', 'tablist');
  list.setAttribute('aria-label', group.getAttribute('aria-label'));
  const tabs = panels.map((panel, i) => {
    const tab = document.createElement('button');
    Object.assign(tab, { type: 'button', id: `av-tab-${g}-${i}`, textContent: panel.dataset.label });
    panel.id = `av-panel-${g}-${i}`;
    tab.setAttribute('role', 'tab');
    tab.setAttribute('aria-controls', panel.id);
    panel.setAttribute('role', 'tabpanel');
    panel.setAttribute('aria-labelledby', tab.id);
    if (!panel.querySelector('a,button,summary')) panel.tabIndex = 0;
    panel.querySelector(':scope > .av-example-title').hidden = true;
    tab.onclick = () => select(i);
    return tab;
  });
  const select = at => tabs.forEach((tab, i) => {
    tab.setAttribute('aria-selected', i === at);
    tab.tabIndex = i === at ? 0 : -1;
    panels[i].hidden = i !== at;
  });
  list.onkeydown = e => {
    const at = tabs.indexOf(e.target), last = tabs.length - 1;
    const to = { ArrowRight: at === last ? 0 : at + 1, ArrowLeft: at ? at - 1 : last, Home: 0, End: last }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    select(to);
    tabs[to].focus();
  };
  group.removeAttribute('role');
  group.removeAttribute('aria-label');
  list.append(...tabs);
  group.prepend(list);
  select(0);
});
}
