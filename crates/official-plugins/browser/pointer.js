// Mostra ao usuário onde o agent age: um ponteiro que anda até o ponto, uma onda no clique e uma moldura no campo em que ele digita.
// Entre uma ação e outra, o ponteiro espera onde parou ("rest"). Fica fora do <body>, não recebe cliques e some depois de um tempo sem
// ações. As capturas do agent o escondem antes. Devolve onde ele ficou, para voltar ao mesmo lugar numa página nova.
(async (kind, x, y, label, start) => {
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let state = window.__avPointer;
  if (!state?.layer.isConnected) {
    const layer = document.createElement("div");
    layer.setAttribute("aria-hidden", "true");
    layer.style.cssText = "all:initial;position:fixed;inset:0;width:100%;height:100%;margin:0;padding:0;border:0;background:transparent;overflow:hidden;pointer-events:none;z-index:2147483646;transition:opacity .3s";
    layer.style.opacity = "0";
    const arrow = document.createElement("div");
    arrow.style.cssText = "all:initial;position:absolute;left:0;top:0;width:18px;height:24px;background:#2563eb;clip-path:polygon(0 0,0 80%,24% 62%,42% 100%,60% 92%,43% 56%,72% 54%);pointer-events:none";
    const back = document.createElement("div");
    back.style.cssText = "all:initial;position:absolute;left:0;top:0;pointer-events:none;filter:drop-shadow(0 0 1px #fff) drop-shadow(0 0 1px #fff) drop-shadow(0 1px 2px rgba(0,0,0,.5))";
    const tag = document.createElement("div");
    tag.style.cssText = "all:initial;position:absolute;left:16px;top:20px;padding:2px 7px;border-radius:4px;background:#2563eb;color:#fff;font:600 11px/1.5 system-ui,sans-serif;white-space:nowrap;pointer-events:none;transition:opacity .3s";
    back.append(arrow, tag);
    layer.append(back);
    document.documentElement.append(layer);
    // Por cima também de um <dialog> aberto.
    try { layer.popover = "manual"; layer.showPopover(); } catch {}
    state = window.__avPointer = { layer, back, tag, timer: 0, at: null };
  }
  const { layer, back, tag } = state;
  clearTimeout(state.timer);
  clearTimeout(state.quiet);
  layer.style.display = "block";
  layer.style.opacity = "1";
  const place = ([left, top]) => "translate(" + left + "px," + top + "px)";
  const leave = () => {
    layer.style.opacity = "0";
    state.timer = setTimeout(() => layer.remove(), 300);
  };
  if (kind === "rest") {
    // Uma página mais estreita que a anterior não o deixa de fora.
    state.at ??= [Math.min(x, innerWidth - 20), Math.min(y, innerHeight - 24)];
    back.style.transform = place(state.at);
    if (!tag.textContent) tag.style.opacity = "0";
    state.quiet = setTimeout(() => (tag.style.opacity = "0"), 1500);
    state.timer = setTimeout(leave, 45000);
    return state.at;
  }
  const field = kind === "type" ? document.activeElement : null;
  if (field && field !== document.body) {
    const r = field.getBoundingClientRect();
    x ??= r.left + Math.min(r.width / 2, 40);
    y ??= r.top + r.height / 2;
    const frame = document.createElement("div");
    frame.style.cssText = "all:initial;position:absolute;box-sizing:border-box;border:2px solid #2563eb;border-radius:4px;pointer-events:none";
    Object.assign(frame.style, { left: r.left - 3 + "px", top: r.top - 3 + "px", width: r.width + 6 + "px", height: r.height + 6 + "px" });
    layer.append(frame);
    setTimeout(() => frame.remove(), 1500);
  }
  x ??= state.at?.[0] ?? innerWidth / 2;
  y ??= state.at?.[1] ?? innerHeight / 2;
  tag.textContent = label;
  tag.style.opacity = "1";
  const from = state.at ?? start ?? [innerWidth / 2, innerHeight / 2];
  state.at = [x, y];
  back.style.transform = place(state.at);
  if (!still) {
    back.animate([{ transform: place(from) }, { transform: place(state.at) }], { duration: 280, easing: "ease-out" });
    // Com a página parada em segundo plano a animação não termina: quem conta é o relógio.
    await new Promise((done) => setTimeout(done, 280));
  }
  if (kind === "click") {
    const wave = document.createElement("div");
    wave.style.cssText = "all:initial;position:absolute;width:36px;height:36px;box-sizing:border-box;border:3px solid #2563eb;border-radius:50%;pointer-events:none";
    Object.assign(wave.style, { left: x - 18 + "px", top: y - 18 + "px" });
    layer.append(wave);
    if (!still) wave.animate([{ transform: "scale(.3)", opacity: 1 }, { transform: "scale(1.4)", opacity: 0 }], { duration: 600, fill: "forwards" });
    setTimeout(() => wave.remove(), 600);
  }
  state.timer = setTimeout(leave, 45000);
  return state.at;
})
