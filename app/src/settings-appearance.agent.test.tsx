import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type * as AppSettings from "@/lib/app-settings";
import { loadUserSettings } from "@/lib/user-settings";
import { agent, check, openSettings, openTab, option, renderApp, resetSettingsTest, run, setupDaemon } from "@/test/settings-app";

// As preferências ficam na cópia local, como no resto dos testes; só a foto chega ao daemon.
vi.mock("@/lib/app-settings", async (original) => {
  const actual = await original<typeof AppSettings>();
  const offline = async () => { throw new actual.SettingsError("offline", "sem daemon nos testes"); };
  return {
    ...actual,
    settingsAccess: () => ({
      read: offline, merge: offline, fill: offline, wallpaperRead: offline,
      wallpaperReplace: async () => ({ version: "v1", written: true }),
      wallpaperRemove: async () => ({ version: "v2", written: true }),
    }),
  };
});

afterEach(resetSettingsTest);

test("a aparência vale e é gravada na hora, e continua ao fechar", async () => {
  setupDaemon();
  renderApp();
  const root = document.documentElement;
  const trigger = await screen.findByRole("button", { name: "Settings" });
  expect(root.getAttribute("data-av-preset")).toBe("carbon");
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Appearance" }));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Indigo" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("indigo"));
  // Temas para telas LCD, com os blocos destacados do fundo da página.
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Slate" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("slate"));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Sand" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("sand"));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Dusk" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("dusk"));
  // Temas de vidro: superfícies translúcidas sobre um papel de parede de gradientes.
  for (const [name, id] of [["Glass", "glass"], ["Liquid Glass", "glass3d"], ["Obsidian Glass", "glassobsidian"], ["Aurora Glass", "glassaurora"]]) {
    fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name }));
    await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(id));
  }
  // Temas criados pelos agents: Oliva (Codex), Orquídea (Oh My Pi) e Argila (Claude).
  for (const [name, id] of [["Olive", "olive"], ["Orchid", "orchid"], ["Clay", "clay"]]) {
    fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name }));
    await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(id));
  }
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Anime" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("anime"));
  // O destaque entra onde o usuário marca, em qualquer combinação; a forma é independente do tema.
  expect(root.getAttribute("data-av-accent-places")).toBe("");
  fireEvent.click(dialog.getByRole("checkbox", { name: "Blocks" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: "Header and sidebar" }));
  await waitFor(() => expect(root.getAttribute("data-av-accent-places")).toBe("chrome blocks"));
  fireEvent.click(dialog.getByRole("checkbox", { name: "Blocks" }));
  await waitFor(() => expect(root.getAttribute("data-av-accent-places")).toBe("chrome"));
  expect(root.getAttribute("data-av-shape")).toBe("theme");
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Shape" })).getByRole("radio", { name: "Pixel" }));
  await waitFor(() => expect(root.getAttribute("data-av-shape")).toBe("pixel"));
  expect(loadUserSettings()).toMatchObject({ preset: "anime", accentPlaces: ["chrome"], shape: "pixel" });
  fireEvent.click(dialog.getByRole("button", { name: "Close settings" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull());
  expect(root.getAttribute("data-av-preset")).toBe("anime");
});

test("o tema Anime é selecionável pelo agent e continua no modo escuro ao reabrir", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", theme: "dark" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));

  expect(dialog.getByRole("radio", { name: "Anime" }).getAttribute("aria-checked")).toBe("false");
  {
    const result = await agent.act({ steps: [{ ref: "Tema", action: "setValue", args: ["Anime"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(dialog.getByRole("radio", { name: "Anime" }).getAttribute("aria-checked")).toBe("true");
  expect(loadUserSettings()).toMatchObject({ preset: "anime", theme: "dark" });

  app.unmount();
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(document.documentElement.getAttribute("data-av-preset")).toBe("anime");
  expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark");
});

test("interface, texto e código têm fontes próprias, também uma instalada no sistema pelo nome", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  openTab("Tipografia");
  const root = document.documentElement;


  expect([root.getAttribute("data-av-ui-font"), root.getAttribute("data-av-text-font"), root.getAttribute("data-av-code-font")])
    .toEqual(["geist", "ui", "geist-mono"]);
  await run({ ref: "Fonte do texto", action: "setValue", args: ["Source Serif 4"] });
  await waitFor(() => expect(root.getAttribute("data-av-text-font")).toBe("source-serif"));
  await run({ ref: "Fonte do código", action: "setValue", args: ["JetBrains Mono"] });
  await waitFor(() => expect(root.getAttribute("data-av-code-font")).toBe("jetbrains-mono"));

  // Instalada: o campo do nome aparece; nome inválido avisa e não vale, o válido entra ao sair do campo.
  expect(dialog.queryByRole("textbox", { name: "Fonte instalada para Fonte da interface" })).toBeNull();
  await run({ ref: "Fonte da interface", action: "setValue", args: ["Instalada"] });
  await waitFor(() => expect(root.getAttribute("data-av-ui-font")).toBe("custom"));
  const name = dialog.getByRole("textbox", { name: "Fonte instalada para Fonte da interface" });
  fireEvent.change(name, { target: { value: 'Roboto"; color: red' } });
  expect(dialog.getByText("Use só letras, números, espaço, ponto, hífen e sublinhado.")).toBeTruthy();
  fireEvent.blur(name);
  expect(root.style.getPropertyValue("--av-installed-ui")).toBe("");
  fireEvent.change(name, { target: { value: "  Anthropic Sans " } });
  fireEvent.blur(name);
  await waitFor(() => expect(root.style.getPropertyValue("--av-installed-ui")).toBe('"Anthropic Sans"'));
  expect(loadUserSettings()).toMatchObject({ uiFont: "custom", uiFontName: "Anthropic Sans", textFont: "source-serif", codeFont: "jetbrains-mono" });

  app.unmount();
  localStorage.setItem("av.settings", JSON.stringify({ uiFont: "comic", textFont: "newsreader", codeFontName: "a{b}" }));
  expect(loadUserSettings()).toMatchObject({ uiFont: "geist", textFont: "newsreader", codeFontName: "" });
});

test("as fontes que o app traz podem ser escolhidas para títulos e números, em qualquer tema", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  openTab("Tipografia");
  const root = document.documentElement;


  // Começa na fonte do tema, e a escolha vale no Grafite, que não tem fonte própria.
  expect(root.getAttribute("data-av-title-font")).toBe("theme");
  expect(root.getAttribute("data-av-figure-font")).toBe("theme");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Overpass"] });
  await waitFor(() => expect(root.getAttribute("data-av-title-font")).toBe("overpass"));
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Inter"] });
  expect(loadUserSettings().titleFont).toBe("inter");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Overpass"] });
  await run({ ref: "Fonte dos números", action: "setValue", args: ["7 segmentos"] });
  await waitFor(() => expect(root.getAttribute("data-av-figure-font")).toBe("dseg"));
  expect(loadUserSettings()).toMatchObject({ preset: "carbon", titleFont: "overpass", figureFont: "dseg" });

  // Trocar de tema não desfaz a escolha; "Do tema" volta à fonte que o tema traz.
  openTab("Tema e cor");
  await run({ ref: "Tema", action: "setValue", args: ["Pixel"] });
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("pixel"));
  expect(root.getAttribute("data-av-title-font")).toBe("overpass");
  openTab("Tipografia");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Do tema"] });
  await waitFor(() => expect(root.getAttribute("data-av-title-font")).toBe("theme"));

  app.unmount();
  localStorage.setItem("av.settings", JSON.stringify({ titleFont: "gótica", figureFont: "dseg" }));
  expect(loadUserSettings()).toMatchObject({ titleFont: "theme", figureFont: "dseg" });
  localStorage.setItem("av.settings", JSON.stringify({ titleFont: "dseg" }));
  expect(loadUserSettings()).toMatchObject({ titleFont: "dseg" });
});

test("entrada do texto: suave e com cursor por padrão, muda na aba Aparência, vai para a raiz e é validada na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ textAnimation: "fade", textCaret: true });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(document.documentElement.getAttribute("data-av-text-motion")).toBe("fade");
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Layout e movimento" }));
  {
    const result = await agent.act({ steps: [{ ref: "Entrada do texto", action: "setValue", args: ["Desfoque"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("switch", { name: "Cursor ao escrever" }));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ textAnimation: "blur", textCaret: false }));
  expect(document.documentElement.getAttribute("data-av-text-motion")).toBe("blur");
  localStorage.setItem("av.settings", JSON.stringify({ textAnimation: "digitando", textCaret: "sim" }));
  expect(loadUserSettings()).toMatchObject({ textAnimation: "fade", textCaret: true });
});

test("rostos dos agents: ligados por padrão, o anel depende deles, o rosto de cada CLI é escolhido e validado na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ agentFaces: true, faceStatusRing: false, cliFaces: {} });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Layout e movimento" }));

  expect(await dialog.findByRole("heading", { name: "Rostos dos agents" })).toBeTruthy();
  expect(loadUserSettings().cliIdentity).toBe("beside");
  await run(option("Identificação da CLI", "Sobreposto ao avatar"));
  expect(loadUserSettings().cliIdentity).toBe("overlay");
  await run(option("Identificação da CLI", "Oculto"));
  expect(loadUserSettings().cliIdentity).toBe("hidden");
  fireEvent.click(dialog.getByRole("switch", { name: "Estado no rosto" }));
  await waitFor(() => expect(loadUserSettings().faceStatusRing).toBe(true));

  // O rosto de cada CLI fica na página do agent: escolher uma arte no Codex grava só ele.
  fireEvent.click(dialog.getByRole("tab", { name: "CLIs" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Codex" }));
  const codex = dialog.getByRole("region", { name: "Preferências" });
  expect(codex.querySelector('[data-logo="logo-codex"]')).toBeTruthy();
  fireEvent.click(within(codex).getByRole("button", { name: "Trocar o avatar" }));
  fireEvent.click(await screen.findByRole("radio", { name: "Google Antigravity" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({ codex: { kind: "art", id: "logo-agy" } }));
  expect(codex.querySelector('[data-logo="logo-agy"]')).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Usar o padrão" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({}));
  expect(codex.querySelector('[data-logo="logo-codex"]')).toBeTruthy();
  fireEvent.click(await screen.findByRole("radio", { name: "Gato" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({ codex: { kind: "art", id: "cat" } }));

  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Layout e movimento" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Mostrar os rostos dos agents" }));
  await waitFor(() => expect(loadUserSettings().agentFaces).toBe(false));
  expect(dialog.queryByRole("switch", { name: "Estado no rosto" })).toBeNull();
  fireEvent.click(dialog.getByRole("tab", { name: "CLIs" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Codex" }));
  expect(within(dialog.getByRole("region", { name: "Preferências" })).queryByRole("button", { name: "Trocar o avatar" })).toBeNull();

  localStorage.setItem("av.settings", JSON.stringify({
    agentFaces: "sim",
    cliIdentity: "invalid", cliFaces: { codex: { kind: "art", id: "cat" }, omp: { kind: "icon", icon: "bot" }, gemini: { kind: "art", id: "owl" }, claude_code: "fox" },
  }));
  expect(loadUserSettings()).toMatchObject({ agentFaces: true, cliIdentity: "beside", cliFaces: { codex: { kind: "art", id: "cat" } } });
});

test("o painel de detalhes guarda o layout, a ordem, a largura e as preferências de aparência", async () => {
  await openSettings();
  openTab("Conversa");
  openTab("Painel de detalhes");
  await run({ ref: "Desenvolvimento", action: "press" });
  expect(loadUserSettings().detailLayout.hidden).toEqual(["tree", "tools", "mcp"]);
  await run({ ref: "Mover Ambiente para baixo", action: "press" });
  expect(loadUserSettings().detailLayout.order[0]).toBe("links");
  await check("Mostrar serviços parados", false);
  expect(loadUserSettings().detailStopped).toBe(false);
  const width = screen.getByRole("spinbutton", { name: "Largura do painel (px)" });
  fireEvent.change(width, { target: { value: "419" } });
  fireEvent.blur(width);
  expect(loadUserSettings().detailWidth).toBe(419);
});

test("os temas de vidro compartilham ajustes locais de fundo, transparência, desfoque, reflexos e sombras", async () => {
  await openSettings();
  openTab("Aparência");
  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  const themes = within(dialog.getByRole("radiogroup", { name: "Tema" }));
  fireEvent.click(themes.getByRole("radio", { name: "Vidro" }));
  await run(option("Desfoque do vidro", "Suave"));
  await run(option("Transparência do vidro", "Intenso"));
  await run(option("Reflexos do vidro", "Desligado"));
  await run(option("Sombras do vidro", "Suave"));
  const background = within(dialog.getByRole("radiogroup", { name: "Fundo do vidro" }));
  fireEvent.click(background.getByRole("radio", { name: "Sólido" }));
  fireEvent.click(themes.getByRole("radio", { name: "Aurora Glass" }));
  expect(loadUserSettings()).toMatchObject({
    preset: "glassaurora", glassBlur: "low", glassTransparency: "high", glassShine: "off", glassDepth: "low", glassBackdrop: "solid",
  });
  expect(document.documentElement.getAttribute("data-av-glass-backdrop")).toBe("solid");
});

test("a foto que termina de salvar com as configurações reabertas pode ser excluída sem reabrir a tela", async () => {
  const photo = new File(["foto"], "fundo.png", { type: "image/png" });
  const stored = new Map<string, unknown>();
  vi.stubGlobal("indexedDB", {
    open() {
      const request = {
        onsuccess: () => {},
        result: {
          close() {},
          transaction() {
            const tx = {
              oncomplete: () => {},
              objectStore: () => ({
                get: (key: string) => ({ result: stored.get(key) }),
                put: (value: unknown, key: string) => { stored.set(key, value); },
                delete: (key: string) => { stored.delete(key); },
              }),
            };
            queueMicrotask(() => tx.oncomplete());
            return tx;
          },
        },
      };
      queueMicrotask(() => request.onsuccess());
      return request;
    },
  });
  let finish!: (bitmap: unknown) => void;
  vi.stubGlobal("createImageBitmap", vi.fn(() => new Promise(resolve => { finish = resolve; })));
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: vi.fn() } as unknown as CanvasRenderingContext2D);
  if (!HTMLCanvasElement.prototype.toBlob) {
    Object.defineProperty(HTMLCanvasElement.prototype, "toBlob", { configurable: true, writable: true, value: () => undefined });
  }
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(callback => callback(new Blob(["foto"], { type: "image/webp" })));

  await openSettings();
  openTab("Aparência");
  fireEvent.click(screen.getByRole("radio", { name: "Aurora Glass" }));
  fireEvent.change(screen.getByLabelText("Escolher imagem"), { target: { files: [photo] } });
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Configurações" }), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull());
  await run({ ref: "Configurações", action: "press" });
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Aparência");
  expect(screen.queryByRole("button", { name: "Excluir imagem" })).toBeNull();

  finish({ width: 2000, height: 1000, close: vi.fn() });
  await screen.findByRole("button", { name: "Excluir imagem" });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:"));
  expect(screen.getByRole("radio", { name: "Imagem", checked: true })).toBeTruthy();
  expect(stored.get("shared")).toMatchObject({ version: "v1", photo: expect.any(Blob) });

  await run({ ref: "Excluir imagem", action: "press" });
  await waitFor(() => expect(loadUserSettings().glassBackdrop).toBe("gradient"));
  expect(screen.queryByRole("button", { name: "Excluir imagem" })).toBeNull();
  expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe("");
  expect(stored.has("glass")).toBe(false);
  await waitFor(() => expect(stored.get("shared")).toEqual({ version: "v2", photo: null }));
});

test("a busca de fontes filtra a lista e a barra de tamanho grava com o teclado", async () => {
  await openSettings();
  openTab("Aparência");
  openTab("Tipografia");
  fireEvent.click(screen.getByRole("combobox", { name: "Fonte do texto" }));
  fireEvent.change(await screen.findByLabelText("Buscar opção"), { target: { value: "litera" } });
  await waitFor(() => expect(screen.queryByRole("option", { name: "Inter" })).toBeNull());
  fireEvent.click(await screen.findByRole("option", { name: "Literata" }));
  expect(loadUserSettings().textFont).toBe("literata");
  const slider = screen.getByRole("slider", { name: /Tamanho da letra/ });
  fireEvent.keyDown(slider, { key: "ArrowRight" });
  fireEvent.keyUp(slider, { key: "ArrowRight" });
  await waitFor(() => expect(loadUserSettings().codeFontSize).toBe("14"));
});

test("a cor personalizada sincroniza HEX, canais RGB e cores recentes", async () => {
  await openSettings();
  openTab("Aparência");
  fireEvent.click(screen.getByRole("radio", { name: "Personalizada" }));
  const hex = screen.getByLabelText("Cor hex da área central");
  fireEvent.change(hex, { target: { value: "#37f10b" } });
  fireEvent.keyDown(hex, { key: "Enter" });
  await waitFor(() => expect(loadUserSettings().mainSurfaceColor).toBe("#37f10b"));
  expect(screen.getByLabelText("Vermelho")).toHaveProperty("value", "55");
  expect(within(screen.getByRole("group", { name: "Cor da área central" })).getByLabelText("Verde")).toHaveProperty("value", "241");
  expect(within(screen.getByRole("group", { name: "Cor da área central" })).getByLabelText("Azul")).toHaveProperty("value", "11");
  expect(screen.getByRole("button", { name: "#37f10b" })).toBeTruthy();
});

test("o mini-mapa destaca a região afetada ao passar o mouse ou focar uma configuração", async () => {
  await openSettings();
  openTab("Conversa");
  const dialog = screen.getByRole("dialog", { name: "Configurações" });
  const map = () => dialog.querySelector("[data-impact-map]") as HTMLElement;
  expect(map().getAttribute("data-impact-zone")).toBe("conversation");

  // Passar o mouse em "Índice da conversa" muda o destaque para o índice lateral.
  const indexRow = dialog.querySelector('[data-setting="conversationIndex"]') as HTMLElement;
  fireEvent.mouseEnter(indexRow);
  expect(map().getAttribute("data-impact-zone")).toBe("convIndex");
  expect(within(map()).getByText("Índice lateral da conversa")).toBeTruthy();

  // Focar "Abrir subtarefa" muda o destaque para a coluna da subtarefa.
  const subtaskRow = dialog.querySelector('[data-setting="subtaskOpen"]') as HTMLElement;
  fireEvent.focus(subtaskRow);
  expect(map().getAttribute("data-impact-zone")).toBe("subtask");
  expect(within(map()).getByText("Painel de subtarefa")).toBeTruthy();

  // Em App → Geral, "Contagem no título da janela" acende a barra de título do SO.
  openTab("App");
  expect(map().getAttribute("data-impact-zone")).toBe("header");
  const titleRow = dialog.querySelector('[data-setting="titleCounts"]') as HTMLElement;
  fireEvent.mouseEnter(titleRow);
  expect(map().getAttribute("data-impact-zone")).toBe("titlebar");
  expect(within(map()).getByText("Barra de título da janela")).toBeTruthy();
});
