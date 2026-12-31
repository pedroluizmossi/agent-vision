// O que as ferramentas dos agents fazem dentro da página: ler, achar, escolher, enviar arquivo, inspecionar e medir.
// Entra nos quadros da mesma origem e nos componentes com shadow DOM aberto. Um quadro de outro site não se deixa ler, e só é citado.
// Um erro volta como { error }, sem o rastro do JavaScript.
(() => {
  const SELECTOR = 'a[href], button, input, textarea, select, summary, [contenteditable="true"], [onclick], [draggable="true"], ' +
    ["button", "link", "textbox", "checkbox", "radio", "switch", "tab", "menuitem", "option", "combobox", "slider"].map((r) => '[role="' + r + '"]').join(", ");
  const MAX_REFS = 3000;
  const TEXT_PAGE = 8000;
  const fold = (text) => String(text ?? "").trim().replace(/\s+/g, " ").toLowerCase();
  const line = (text, max) => String(text ?? "").trim().replace(/\s+/g, " ").slice(0, max);
  const styleOf = (el) => (el.ownerDocument.defaultView ?? window).getComputedStyle(el);

  // Cada documento ou shadow root alcançável, com o deslocamento dele na página.
  function places() {
    const open = [];
    const closed = [];
    const walk = (root, dx, dy, frame) => {
      open.push({ root, dx, dy, frame });
      for (const el of root.querySelectorAll("*")) {
        if (el.shadowRoot) walk(el.shadowRoot, dx, dy, frame);
        if (el.localName !== "iframe" && el.localName !== "frame") continue;
        const r = el.getBoundingClientRect();
        let doc = null;
        try { doc = el.contentDocument; } catch {}
        if (doc?.body) walk(doc, dx + r.left + el.clientLeft, dy + r.top + el.clientTop, line(el.title || el.name || el.src, 120) || "quadro");
        else if (r.width > 2 && r.height > 2) closed.push({ url: line(el.src, 300), x: Math.round(dx + r.left), y: Math.round(dy + r.top), width: Math.round(r.width), height: Math.round(r.height) });
      }
    };
    walk(document, 0, 0, undefined);
    return { open, closed };
  }

  function shown(el) {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    const s = styleOf(el);
    return s.visibility !== "hidden" && s.display !== "none" && s.opacity !== "0";
  }

  // O valor de um campo de senha não sai da página.
  const valueOf = (el) => (el.type === "password" ? "" : el.localName === "select" ? el.selectedOptions[0]?.label : el.value);
  const labelOf = (el) => el.labels?.[0]?.innerText;
  const nameOf = (el) => line(el.getAttribute("aria-label") || (el.localName === "select" ? labelOf(el) : el.innerText) || labelOf(el) || valueOf(el)
    || el.getAttribute("placeholder") || el.getAttribute("title") || el.querySelector?.("img[alt]")?.alt, 120);

  function describe(el, { dx, dy, frame }) {
    const r = el.getBoundingClientRect();
    const input = ["input", "textarea", "select"].includes(el.localName);
    return {
      ref: el.getAttribute("data-av-ref"), tag: el.localName,
      type: line(el.getAttribute("type"), 40) || undefined, role: line(el.getAttribute("role"), 40) || undefined,
      text: nameOf(el) || undefined,
      value: input && !["checkbox", "radio", "submit", "button"].includes(el.type) ? line(valueOf(el), 120) || undefined : undefined,
      checked: ["checkbox", "radio"].includes(el.type) ? el.checked : undefined,
      disabled: el.disabled || el.getAttribute("aria-disabled") === "true" || undefined,
      options: el.localName === "select" ? [...el.options].slice(0, 30).map((o) => line(o.label, 60)) : undefined,
      href: el.localName === "a" ? line(el.getAttribute("href"), 160) : undefined,
      frame,
      x: Math.round(dx + r.left + r.width / 2), y: Math.round(dy + r.top + r.height / 2),
    };
  }

  function fullText(open) {
    return open.filter((p) => p.root.nodeType === 9).map((p) => (p.frame ? "\n[quadro: " + p.frame + "]\n" : "") + (p.root.body?.innerText || ""))
      .concat(open.filter((p) => p.root.nodeType === 11).map((p) => [...p.root.children].map((c) => c.innerText || "").join("\n")))
      .join("\n").replace(/\n{3,}/g, "\n\n").trim();
  }

  function read({ query, from = 0, text_from = 0, limit = 80 } = {}) {
    const { open, closed } = places();
    // As marcas da leitura anterior sairiam repetidas: um elemento que sumiu da lista ainda teria a dele.
    const found = [];
    for (const place of open) {
      place.root.querySelectorAll("[data-av-ref]").forEach((el) => el.removeAttribute("data-av-ref"));
      for (const el of place.root.querySelectorAll(SELECTOR)) {
        if (found.length >= MAX_REFS) break;
        if (!shown(el)) continue;
        el.setAttribute("data-av-ref", "e" + (found.length + 1));
        found.push([el, place]);
      }
    }
    const text = fullText(open);
    const out = { title: line(document.title, 300), url: location.href.slice(0, 2048) };
    const wanted = fold(query);
    const listed = found.map(([el, place]) => describe(el, place));
    const elements = wanted ? listed.filter((e) => fold([e.text, e.value, e.href, ...(e.options ?? [])].join(" ")).includes(wanted)) : listed;
    out.elements = elements.slice(from, from + limit);
    out.elements_total = elements.length;
    if (from + limit < elements.length) out.elements_next = from + limit;
    if (wanted) {
      const low = text.toLowerCase();
      const needle = String(query).trim().toLowerCase();
      out.matches = [];
      let at = -1;
      let total = 0;
      while ((at = low.indexOf(needle, at + 1)) >= 0) {
        if (total++ < 20) out.matches.push({ text_from: at, text: line(text.slice(Math.max(0, at - 100), at + needle.length + 100), 400) });
      }
      out.matches_total = total;
    } else {
      out.text = text.slice(text_from, text_from + TEXT_PAGE);
      out.text_total = text.length;
      if (text_from + TEXT_PAGE < text.length) out.text_next = text_from + TEXT_PAGE;
    }
    if (closed.length) out.other_site_frames = closed.slice(0, 10);
    return out;
  }

  // Por referência de uma leitura ou por seletor CSS.
  function find({ ref, selector }) {
    for (const place of places().open) {
      let el = null;
      try { el = place.root.querySelector(ref ? '[data-av-ref="' + ref + '"]' : selector); } catch { return { error: "seletor CSS inválido: " + selector }; }
      if (el) return { el, place };
    }
    return { error: ref ? ref + " não está mais na página: rode read_page de novo" : "nada na página corresponde a " + selector };
  }

  function point(target) {
    const first = find(target);
    if (first.error) return first;
    const was = [scrollX, scrollY];
    first.el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
    // Rolar muda o deslocamento dos quadros.
    const { el, place } = find(target);
    const r = el.getBoundingClientRect();
    return {
      x: place.dx + r.left + r.width / 2, y: place.dy + r.top + r.height / 2,
      // Na página, para um recorte da captura.
      rect: { x: place.dx + r.left + scrollX, y: place.dy + r.top + scrollY, width: r.width, height: r.height },
      was, scroll: [scrollX, scrollY], viewport: [innerWidth, innerHeight],
    };
  }

  // Seleciona o que o campo focado tem, para ser apagado.
  function grab() {
    let el = document.activeElement;
    for (let inner = el; inner; inner = el.shadowRoot?.activeElement ?? el.contentDocument?.activeElement) el = inner;
    if (el?.isContentEditable) (el.ownerDocument.defaultView ?? window).getSelection().selectAllChildren(el);
    else if (["input", "textarea"].includes(el?.localName) && !el.readOnly && !el.disabled) el.select();
    else return { error: "nenhum campo de texto está com o foco: indique `ref` ou `selector`" };
    return { ok: true };
  }

  function announce(el) {
    for (const type of ["input", "change"]) el.dispatchEvent(new Event(type, { bubbles: true }));
  }

  function choose({ values, ...target }) {
    const { el, error } = find(target);
    if (error) return { error };
    if (el.localName !== "select") return { error: "isto não é um <select>: abra com click e clique na opção" };
    if (values.length > 1 && !el.multiple) return { error: "este <select> aceita uma opção só" };
    const options = [...el.options];
    const picked = values.map((v) => options.find((o) => o.value === v) ?? options.find((o) => fold(o.label) === fold(v)));
    const missing = values.filter((_, i) => !picked[i] || picked[i].disabled);
    if (missing.length) return { error: "sem a opção " + missing.join(", ") + ". Há: " + options.filter((o) => !o.disabled).slice(0, 50).map((o) => line(o.label, 60)).join(" | ") };
    el.focus();
    options.forEach((o) => { o.selected = picked.includes(o); });
    announce(el);
    return { selected: [...el.selectedOptions].map((o) => line(o.label, 120)) };
  }

  function attach({ name, mime, data, append, ...target }) {
    const found = find(target);
    if (found.error) return found;
    // Quem se clica costuma ser um botão ou rótulo que esconde o campo.
    const el = found.el.matches('input[type="file"]') ? found.el : found.el.control ?? found.el.querySelector('input[type="file"]') ?? found.el.closest("label, form")?.querySelector('input[type="file"]');
    const bag = new DataTransfer();
    if (append && el?.files) for (const file of el.files) bag.items.add(file);
    bag.items.add(new File([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], name, { type: mime }));
    if (el?.type === "file") {
      if (bag.files.length > 1 && !el.multiple) return { error: "este campo aceita um arquivo só" };
      el.files = bag.files;
      announce(el);
      return { files: [...el.files].map((f) => f.name) };
    }
    // Uma área de soltar, sem campo.
    for (const type of ["dragenter", "dragover", "drop"]) found.el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: bag }));
    return { dropped: [name] };
  }

  function check({ text, gone, selector, url }) {
    if (url && !location.href.includes(url)) return false;
    if (!text && !gone && !selector) return document.readyState !== "loading";
    const { open } = places();
    if (selector) {
      try {
        if (!open.some((p) => [...p.root.querySelectorAll(selector)].some(shown))) return false;
      } catch { return { error: "seletor CSS inválido: " + selector }; }
    }
    if (!text && !gone) return true;
    const page = fold(fullText(open));
    return (!text || page.includes(fold(text))) && (!gone || !page.includes(fold(gone)));
  }

  const tagOf = (el) => el.localName + (el.id ? "#" + line(el.id, 80) : "") + [...el.classList].slice(0, 3).map((c) => "." + line(c, 40)).join("");
  const PLAIN = new Set(["none", "normal", "auto", "0px", "rgba(0, 0, 0, 0)", "visible", "static", "1", "row", "stretch", "start", "0px 0px", "baseline", "transparent", "content-box", "separate", "all", "nowrap", "0 1 auto"]);
  const STYLES = ["display", "position", "top", "right", "bottom", "left", "z-index", "box-sizing", "margin", "padding", "border", "border-radius", "color", "background-color",
    "background-image", "box-shadow", "font-family", "font-size", "font-weight", "line-height", "letter-spacing", "text-align", "white-space", "opacity", "visibility", "overflow", "flex",
    "flex-direction", "flex-wrap", "justify-content", "align-items", "gap", "grid-template-columns", "transform", "transition", "cursor", "pointer-events"];

  function rulesOf(el) {
    const out = [];
    const walk = (rules, from) => {
      for (const rule of rules) {
        if (rule.media && !(el.ownerDocument.defaultView ?? window).matchMedia(rule.media.mediaText).matches) continue;
        if (rule.selectorText) {
          let hit = false;
          try { hit = el.matches(rule.selectorText); } catch {}
          if (hit) out.push({ selector: line(rule.selectorText, 200), css: line(rule.style.cssText, 400), from });
        }
        if (rule.cssRules?.length) walk(rule.cssRules, from);
      }
    };
    const root = el.getRootNode();
    for (const sheet of [...(root.styleSheets ?? []), ...(root.adoptedStyleSheets ?? [])]) {
      // A folha de outro site não se deixa ler.
      try { walk(sheet.cssRules, sheet.href ? line(sheet.href, 200) : "<style>"); } catch { out.push({ from: line(sheet.href, 200), unreadable: true }); }
    }
    return out.slice(-20);
  }

  function inspect(target) {
    const { el, place, error } = find(target);
    if (error) return { error };
    const r = el.getBoundingClientRect();
    const s = styleOf(el);
    const styles = {};
    for (const name of STYLES) {
      const value = s.getPropertyValue(name);
      if (value && !PLAIN.has(value) && !/^(0px )?none|^0px none/.test(value)) styles[name] = line(value, 200);
    }
    const view = el.ownerDocument.defaultView ?? window;
    const [cx, cy] = [r.left + r.width / 2, r.top + r.height / 2];
    const inside = cx >= 0 && cy >= 0 && cx < view.innerWidth && cy < view.innerHeight;
    const top = inside ? el.getRootNode().elementFromPoint?.(cx, cy) : null;
    const parents = [];
    for (let at = el.parentElement; at && parents.length < 5; at = at.parentElement) {
      const p = styleOf(at);
      parents.push({ element: tagOf(at), display: p.display, position: p.position === "static" ? undefined : p.position, overflow: p.overflow === "visible" ? undefined : p.overflow,
        size: Math.round(at.getBoundingClientRect().width) + "x" + Math.round(at.getBoundingClientRect().height) });
    }
    return {
      element: tagOf(el), text: nameOf(el) || undefined, role: el.getAttribute("role") || undefined, frame: place.frame,
      attributes: Object.fromEntries([...el.attributes].filter((a) => !["class", "style", "data-av-ref", "value"].includes(a.name)).slice(0, 20).map((a) => [line(a.name, 80), line(a.value, 200)])),
      box: { x: Math.round(place.dx + r.left), y: Math.round(place.dy + r.top), width: Math.round(r.width * 10) / 10, height: Math.round(r.height * 10) / 10 },
      visible: shown(el), in_view: inside,
      covered_by: top && top !== el && !el.contains(top) && !top.contains(el) ? tagOf(top) : undefined,
      content_overflows: el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1 ? { width: el.scrollWidth, height: el.scrollHeight } : undefined,
      inline_style: line(el.getAttribute("style"), 400) || undefined,
      styles, rules: rulesOf(el), parents,
    };
  }

  // ---------------- Medir ----------------

  function paint() {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    const known = new Map();
    // Pelo canvas, porque o navegador devolve oklch() e afins como foram escritos.
    return (color) => {
      if (known.has(color)) return known.get(color);
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
      known.set(color, [r, g, b, a / 255]);
      return known.get(color);
    };
  }
  const light = ([r, g, b]) => {
    const [x, y, z] = [r, g, b].map((c) => ((c /= 255) <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * x + 0.7152 * y + 0.0722 * z;
  };

  function accessibility() {
    const problems = {};
    const add = (rule, el, more) => {
      const entry = (problems[rule] ??= { count: 0, examples: [] });
      entry.count++;
      if (entry.examples.length < 5) entry.examples.push(tagOf(el) + (more ? " (" + more + ")" : ""));
    };
    const named = (el) => nameOf(el) || el.getAttribute("aria-labelledby") || el.querySelector("svg title");
    if (!document.documentElement.lang) add("página sem lang", document.documentElement);
    const all = (selector) => [...document.querySelectorAll(selector)].filter(shown);
    all("img:not([alt])").forEach((el) => add("imagem sem alt", el));
    all("button, a[href], [role=button]").forEach((el) => named(el) || add("botão ou link sem nome", el));
    all("input:not([type=hidden]):not([type=submit]):not([type=button]), select, textarea").forEach((el) => {
      if (!el.labels?.length && !el.getAttribute("aria-label") && !el.getAttribute("aria-labelledby") && !el.title) add("campo sem rótulo", el, el.placeholder && "só placeholder");
    });
    let level = 0;
    all("h1, h2, h3, h4, h5, h6").forEach((el) => {
      const now = Number(el.localName[1]);
      if (level && now > level + 1) add("título que pula nível", el, "h" + level + " → h" + now);
      level = now;
    });
    const ids = new Map();
    document.querySelectorAll("[id]").forEach((el) => ids.has(el.id) ? add("id repetido", el) : ids.set(el.id, el));
    const color = paint();
    let looked = 0;
    // Um SVG ou XML aberto direto não tem `body`.
    const texts = document.createTreeWalker(document.body ?? document.documentElement, NodeFilter.SHOW_TEXT);
    while (texts.nextNode() && looked < 1500) {
      const el = texts.currentNode.parentElement;
      if (!texts.currentNode.data.trim() || !el || !shown(el)) continue;
      looked++;
      let back = [255, 255, 255, 1];
      let sure = true;
      for (let at = el; at; at = at.parentElement) {
        const s = styleOf(at);
        if (s.backgroundImage !== "none") { sure = false; break; }
        const c = color(s.backgroundColor);
        if (c[3] > 0.99) { back = c; break; }
        if (c[3] > 0) { sure = false; break; }
      }
      const s = styleOf(el);
      const ink = color(s.color);
      if (!sure || ink[3] < 0.99) continue;
      const [a, b] = [light(ink), light(back)].sort((x, y) => y - x);
      const ratio = (a + 0.05) / (b + 0.05);
      const size = parseFloat(s.fontSize);
      const need = size >= 24 || (size >= 18.6 && Number(s.fontWeight) >= 700) ? 3 : 4.5;
      if (ratio < need) add("contraste baixo", el, ratio.toFixed(1) + ":1, pede " + need + ":1");
    }
    return problems;
  }

  async function measure() {
    const seen = { lcp: 0, cls: 0 };
    const watch = (type, use) => {
      try {
        const observer = new PerformanceObserver((list) => list.getEntries().forEach(use));
        observer.observe({ type, buffered: true });
        return () => observer.disconnect();
      } catch { return () => {}; }
    };
    const stops = [watch("largest-contentful-paint", (e) => { seen.lcp = e.startTime; }), watch("layout-shift", (e) => { if (!e.hadRecentInput) seen.cls += e.value; })];
    await new Promise((done) => setTimeout(done, 100));
    stops.forEach((stop) => stop());
    const nav = performance.getEntriesByType("navigation")[0];
    const ms = (n) => (n > 0 ? Math.round(n) : undefined);
    const resources = performance.getEntriesByType("resource");
    const kb = (n) => Math.round(n / 102.4) / 10;
    const item = (r) => ({ url: line(r.name, 300), type: r.initiatorType, kb: kb(r.transferSize || r.encodedBodySize), ms: Math.round(r.duration) });
    const types = {};
    for (const r of resources) {
      const t = (types[r.initiatorType || "outro"] ??= { count: 0, kb: 0 });
      t.count++;
      t.kb = Math.round((t.kb + kb(r.transferSize)) * 10) / 10;
    }
    const top = (key) => [...resources].sort((a, b) => key(b) - key(a)).slice(0, 8).filter((r) => key(r) > 0).map(item);
    return {
      url: location.href.slice(0, 2048),
      times_ms: { first_byte: ms(nav?.responseStart), first_paint: ms(performance.getEntriesByName("first-contentful-paint")[0]?.startTime), largest_paint: ms(seen.lcp),
        dom_ready: ms(nav?.domContentLoadedEventEnd), load: ms(nav?.loadEventEnd) },
      layout_shift: Math.round(seen.cls * 1000) / 1000,
      dom_elements: document.getElementsByTagName("*").length,
      requests: resources.length + 1, transferred_kb: kb(resources.reduce((sum, r) => sum + r.transferSize, nav?.transferSize ?? 0)),
      by_type: types, heaviest: top((r) => r.transferSize || r.encodedBodySize), slowest: top((r) => r.duration),
      accessibility: accessibility(),
    };
  }

  return { read, point, grab, choose, attach, check, inspect, measure };
})()
