// Deixa o usuário apontar um elemento da página: realça o que está sob o ponteiro e guarda o que foi clicado.
// Roda na página, que não é confiável: o que sai daqui vai só para o rascunho, onde o usuário lê antes de mandar.
(() => {
  window.__avPick?.stop();
  const layer = document.createElement("div");
  layer.style.cssText = "all:initial;position:fixed;inset:0;width:100%;height:100%;margin:0;padding:0;border:0;background:transparent;cursor:crosshair;z-index:2147483647";
  const box = document.createElement("div");
  box.style.cssText = "all:initial;position:fixed;display:none;box-sizing:border-box;border:2px solid #3b82f6;background:rgba(59,130,246,.18);pointer-events:none";
  const label = document.createElement("div");
  label.style.cssText = "all:initial;position:fixed;display:none;padding:2px 6px;background:#1d4ed8;color:#fff;font:12px/1.4 monospace;pointer-events:none;max-width:60%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis";
  layer.append(box, label);
  const state = { result: null, cancelled: false, stop };

  // A camada cobre tudo, inclusive os quadros: a página não recebe nada enquanto o usuário escolhe.
  const under = (x, y) => {
    layer.style.pointerEvents = "none";
    const el = document.elementFromPoint(x, y);
    layer.style.pointerEvents = "auto";
    return el && el !== layer ? el : null;
  };
  const unique = (selector) => {
    try { return document.querySelectorAll(selector).length === 1; } catch { return false; }
  };
  const selectorOf = (el) => {
    const parts = [];
    for (let at = el; at && at.nodeType === 1; at = at.parentElement) {
      const tag = CSS.escape(at.localName);
      const own = [at.id && "#" + CSS.escape(at.id), ...["data-testid", "data-test", "name", "aria-label"].map((name) => {
        const value = at.getAttribute(name);
        return value && value.length < 80 && tag + "[" + name + "=" + JSON.stringify(value) + "]";
      })].find((s) => s && unique(s));
      if (own) return [own, ...parts].join(" > ");
      const same = at.parentElement ? [...at.parentElement.children].filter((c) => c.localName === at.localName) : [];
      parts.unshift(same.length > 1 ? tag + ":nth-of-type(" + (same.indexOf(at) + 1) + ")" : tag);
      if (parts.length > 1 && unique(parts.join(" > "))) break;
    }
    return parts.join(" > ");
  };
  const htmlOf = (el) => {
    const copy = el.cloneNode(true);
    for (const field of [copy, ...copy.querySelectorAll("input")]) {
      if (field.localName === "input" && field.type === "password") field.removeAttribute("value");
    }
    return copy.outerHTML.replace(/\s+/g, " ").slice(0, 600);
  };
  const name = (el) => el.localName + (el.id ? "#" + el.id : "") + [...el.classList].slice(0, 2).map((c) => "." + c).join("");

  function show(x, y) {
    const el = under(x, y);
    box.style.display = label.style.display = el ? "block" : "none";
    if (!el) return;
    const r = el.getBoundingClientRect();
    Object.assign(box.style, { left: r.left + "px", top: r.top + "px", width: r.width + "px", height: r.height + "px" });
    label.textContent = name(el) + "  " + Math.round(r.width) + "×" + Math.round(r.height);
    Object.assign(label.style, { left: Math.max(0, r.left) + "px", top: (r.top > 24 ? r.top - 22 : Math.min(innerHeight - 22, r.bottom + 2)) + "px" });
  }
  function onMove(e) {
    e.stopImmediatePropagation();
    show(e.clientX, e.clientY);
  }
  function onClick(e) {
    e.preventDefault();
    e.stopImmediatePropagation();
    const el = under(e.clientX, e.clientY);
    if (!el) return;
    const r = el.getBoundingClientRect();
    const result = {
      selector: selectorOf(el).slice(0, 500),
      name: name(el).slice(0, 120),
      text: (el.innerText || el.getAttribute("aria-label") || el.getAttribute("alt") || "").trim().replace(/\s+/g, " ").slice(0, 200),
      html: htmlOf(el),
      url: location.href.slice(0, 2048),
      title: document.title.slice(0, 300),
      viewport: [innerWidth, innerHeight],
      // Da página inteira, como a captura a quer.
      rect: { x: r.left + scrollX, y: r.top + scrollY, width: r.width, height: r.height },
      scroll: [scrollX, scrollY],
    };
    stop();
    state.result = result;
  }
  function onKey(e) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopImmediatePropagation();
    stop();
    state.cancelled = true;
  }
  const swallow = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
  const pressed = ["pointerdown", "mousedown", "pointerup", "mouseup", "contextmenu", "dblclick"];
  function stop() {
    window.removeEventListener("keydown", onKey, true);
    layer.remove();
  }
  layer.addEventListener("mousemove", onMove);
  layer.addEventListener("click", onClick);
  for (const type of pressed) layer.addEventListener(type, swallow);
  window.addEventListener("keydown", onKey, true);
  document.documentElement.append(layer);
  // Por cima também de um <dialog> aberto.
  try { layer.popover = "manual"; layer.showPopover(); } catch {}
  window.__avPick = state;
  return true;
})()
