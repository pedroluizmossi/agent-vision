import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { createTranscript } from "@/lib/transcript";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

const ts = "2026-12-01T00:00:00Z";
const shot = { name: `${"a".repeat(32)}-ferramenta.png`, mime: "image/png" };
const page = { name: `${"b".repeat(32)}-ferramenta.png`, mime: "image/png" };

// Duas ferramentas seguidas viram um bloco fechado; a segunda devolveu duas imagens e nenhum texto.
const events = [
  { seq: 1, ts, type: "user_message", text: "veja a tela" },
  { seq: 2, ts, type: "tool_call", id: "a", name: "Bash", input: { command: "ls" } },
  { seq: 3, ts, type: "tool_result", id: "a", output: "tela.png", is_error: false },
  { seq: 4, ts, type: "tool_call", id: "b", name: "Read", input: { file_path: "tela.png" } },
  { seq: 5, ts, type: "tool_result", id: "b", output: "", is_error: false, images: [shot, page] },
];

function show(settings: Partial<UserSettings> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrap = (node: ReactNode) => (
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, ...settings }}>{node}</UserSettingsContext.Provider>
    </QueryClientProvider>
  );
  render(wrap(<Transcript messages={createTranscript().update(events as never)} running={false} taskId="t1" />));
}

afterEach(() => vi.restoreAllMocks());

test("imagens da ferramenta ficam à vista com o bloco fechado e abrem no visualizador com zoom", async () => {
  await i18n.changeLanguage("pt-BR");
  const blob = vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  show();
  // O bloco das duas ferramentas está fechado, mas as miniaturas estão na conversa.
  const list = await screen.findByRole("list", { name: "Imagens de Read" });
  const first = await within(list).findByRole("button", { name: "Ver tela.png, imagem 1 de 2" });
  expect(await within(list).findByRole("button", { name: "Ver tela.png, imagem 2 de 2" })).toBeTruthy();
  expect(blob).toHaveBeenCalledWith("t1", shot.name);
  expect(blob).toHaveBeenCalledWith("t1", page.name);

  fireEvent.click(first);
  const viewer = await screen.findByRole("dialog", { name: "Imagem 1 de 2" });
  fireEvent.click(within(viewer).getByRole("button", { name: "Próxima imagem" }));
  expect(await screen.findByRole("dialog", { name: "Imagem 2 de 2" })).toBeTruthy();
  // As setas passam de imagem dentro do visualizador, dando a volta.
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "ArrowRight" });
  expect(await screen.findByRole("dialog", { name: "Imagem 1 de 2" })).toBeTruthy();
  // Com a imagem carregada, o zoom e de volta a caber na tela. No jsdom a tela mede zero, e ela já aparece no tamanho real.
  const open = within(screen.getByRole("dialog"));
  const picture = await open.findByAltText("tela.png");
  Object.defineProperties(picture, { naturalWidth: { value: 1600 }, naturalHeight: { value: 900 } });
  fireEvent.load(picture);
  fireEvent.click(open.getByRole("button", { name: "Ampliar" }));
  expect(picture.style.width).toBe("3200px");
  fireEvent.click(open.getByRole("button", { name: "Ajustar à tela" }));
  expect(picture.style.width).toBe("1600px");
});

test("imagens de chamadas separadas na conversa permitem avançar e voltar no visualizador", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const third = { name: `${"9".repeat(32)}-ferramenta.png`, mime: "image/png" };
  const multiEvents = [
    { seq: 1, ts, type: "user_message", text: "compare os três prints" },
    { seq: 2, ts, type: "tool_call", id: "r1", name: "Read", input: { file_path: "a.png" } },
    { seq: 3, ts, type: "tool_result", id: "r1", output: "", is_error: false, images: [shot] },
    { seq: 4, ts, type: "tool_call", id: "r2", name: "Read", input: { file_path: "b.png" } },
    { seq: 5, ts, type: "tool_result", id: "r2", output: "", is_error: false, images: [page] },
    { seq: 6, ts, type: "tool_call", id: "r3", name: "Read", input: { file_path: "c.png" } },
    { seq: 7, ts, type: "tool_result", id: "r3", output: "", is_error: false, images: [third] },
  ];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(multiEvents as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );

  // As três chamadas são um bloco só: as imagens delas ficam numa lista só, cada uma com o arquivo de onde veio.
  const list = await screen.findByRole("list", { name: "Imagens de Read" });
  await waitFor(() => expect(within(list).getAllByRole("button")).toHaveLength(3));
  expect(within(list).getAllByRole("listitem").map((item) => item.textContent)).toEqual(["a.png", "b.png", "c.png"]);
  const thumbs = [1, 2, 3].map((n) => within(list).getByRole("button", { name: `Ver ${"abc"[n - 1]}.png, imagem ${n} de 3` }));
  fireEvent.click(thumbs[0]!);
  const viewer = await screen.findByRole("dialog", { name: "Imagem 1 de 3" });
  fireEvent.click(within(viewer).getByRole("button", { name: "Próxima imagem" }));
  expect(await screen.findByRole("dialog", { name: "Imagem 2 de 3" })).toBeTruthy();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "ArrowRight" });
  expect(await screen.findByRole("dialog", { name: "Imagem 3 de 3" })).toBeTruthy();
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Imagem anterior" }));
  expect(await screen.findByRole("dialog", { name: "Imagem 2 de 3" })).toBeTruthy();
});

test("juntas, as imagens são miniaturas, ou grandes pela preferência Tamanho das imagens", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  for (const [toolImageSize, height] of [["small", "max-h-40"], ["large", "max-h-72"]] as const) {
    show({ toolImageSize });
    const thumb = await screen.findByRole("button", { name: "Ver tela.png, imagem 1 de 2" });
    expect(thumb.querySelector("img")!.className).toContain(height);
    cleanup();
  }
});

test("com a preferência Dentro da ferramenta, as imagens só aparecem com a ferramenta aberta", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  show({ toolImages: "inside", toolGroups: "expanded" });
  expect(screen.queryByRole("list", { name: "Imagens de Read" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /^Read/ }));
  expect(await screen.findByRole("list", { name: "Imagens de Read" })).toBeTruthy();
  // A saída sem texto diz que só veio imagem.
  expect(screen.getByText("(só 2 imagens)")).toBeTruthy();
});

test("imagem que o daemon não devolve aparece como indisponível", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockRejectedValue(new Error("anexo não encontrado"));
  show();
  await waitFor(() => expect(screen.getAllByText("Imagem indisponível")).toHaveLength(2));
});

test("imagens anexadas pelo usuário abrem no mesmo visualizador; o arquivo de texto continua link", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const tela = { name: `${"c".repeat(32)}-tela.png`, path: "/dados/tela.png", mime: "image/png" };
  const log = { name: `${"d".repeat(32)}-log.txt`, path: "/dados/log.txt", mime: "text/plain" };
  const erro = { name: `${"e".repeat(32)}-erro.png`, path: "/dados/erro.png", mime: "image/png" };
  const sent = [{ seq: 1, ts, type: "user_message", text: "olhe isto", attachments: [tela, log, erro] }];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(sent as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("link", { name: "Abrir log.txt" })).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Ver erro.png" }));
  // A segunda imagem da mensagem (o texto não conta).
  const viewer = await screen.findByRole("dialog", { name: "Imagem 2 de 2" });
  fireEvent.click(within(viewer).getByRole("button", { name: "Próxima imagem" }));
  expect(await screen.findByRole("dialog", { name: "Imagem 1 de 2" })).toBeTruthy();
});

test("anexo binário vira cartão que baixa no clique, sem abrir no navegador", async () => {
  await i18n.changeLanguage("pt-BR");
  const load = vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["PK"], { type: "application/octet-stream" }));
  const saved: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { saved.push(this.download); });
  const zip = { name: `${"a".repeat(32)}-dados.zip`, path: "/dados/dados.zip", mime: "application/octet-stream" };
  // A mensagem diz imagem, mas o daemon serviu o arquivo como binário.
  const falsa = { name: `${"b".repeat(32)}-falsa.png`, path: "/dados/falsa.png", mime: "image/png" };
  const show = (attachments: object[]) => render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update([{ seq: 1, ts, type: "user_message", text: "veja", attachments }] as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  show([zip]);
  const card = await screen.findByRole("button", { name: "Baixar dados.zip" });
  expect(screen.queryByRole("link")).toBeNull();
  expect(screen.queryByRole("img", { name: "dados.zip" })).toBeNull();
  // Nada é buscado antes do clique.
  expect(load).not.toHaveBeenCalled();
  fireEvent.click(card);
  await waitFor(() => expect(saved).toEqual(["dados.zip"]));
  expect(load).toHaveBeenCalledWith("t1", zip.name);
  show([falsa]);
  expect(await screen.findByRole("button", { name: "Baixar falsa.png" })).toBeTruthy();
});

test("imagem de fora na resposta do agent só carrega com o clique, pelo daemon", async () => {
  await i18n.changeLanguage("pt-BR");
  const remote = vi.spyOn(api, "taskRemoteImage").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const answer = [
    { seq: 1, ts, type: "user_message", text: "mostre o gráfico" },
    { seq: 2, ts, type: "message", text: "Veja:\n\n![gráfico](https://exemplo.com/g.png)\n\n![local](./tela.png)" },
  ];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(answer as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  const chip = await screen.findByRole("button", { name: "Mostrar imagem de exemplo.com" });
  // Caminho local fica o texto alternativo; nada sai antes do clique.
  expect(screen.getByText("local")).toBeTruthy();
  expect(remote).not.toHaveBeenCalled();
  fireEvent.click(chip);
  await waitFor(() => expect(remote).toHaveBeenCalledWith("t1", "https://exemplo.com/g.png"));
  expect(await screen.findByRole("button", { name: "Ampliar gráfico" })).toBeTruthy();
});

test("PNG da pasta da tarefa citado por caminho absoluto vira miniatura e abre ampliado", async () => {
  await i18n.changeLanguage("pt-BR");
  const load = vi.spyOn(api, "taskFileImage").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const events = [{ seq: 1, ts, type: "message", text: "![Corujinha](/projeto/icons/corujinha.png)\n\n![Fora](/outro/fora.png)" }] as const;
  const client = new QueryClient();
  render(<QueryClientProvider client={client}>
    <Transcript messages={createTranscript().update(events)} running={false} taskId="t1" roots={["/projeto"]} />
  </QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Ampliar Corujinha" }));
  expect(await screen.findByRole("dialog", { name: "Corujinha" })).toBeTruthy();
  expect(load).toHaveBeenCalledWith("t1", "icons/corujinha.png", false);
  expect(load).toHaveBeenCalledTimes(1);
  // Fora da pasta da tarefa, fica o texto alternativo.
  expect(screen.getByText("Fora")).toBeTruthy();
});

test("GIF da pasta de anexos da tarefa aparece na resposta; o de outra tarefa, não", async () => {
  await i18n.changeLanguage("pt-BR");
  const load = vi.spyOn(api, "taskFileImage").mockResolvedValue(new Blob(["GIF89a"], { type: "image/gif" }));
  const text = "![Fila](/dados/attachments/t1/fila.gif)\n\n![Outra](/dados/attachments/t2/fila.gif)\n\n![Sobe](/dados/attachments/t1/../t2/a.gif)";
  render(<QueryClientProvider client={new QueryClient()}>
    <Transcript messages={createTranscript().update([{ seq: 1, ts, type: "message", text }])} running={false} taskId="t1" roots={["/projeto"]} />
  </QueryClientProvider>);
  expect(await screen.findByRole("button", { name: "Ampliar Fila" })).toBeTruthy();
  expect(load.mock.calls).toEqual([["t1", "fila.gif", true]]);
  expect(screen.getByText("Outra")).toBeTruthy();
});

test("SVG com script aparece como imagem na conversa, nunca como HTML nem link para abrir", async () => {
  await i18n.changeLanguage("pt-BR");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" id="injetado"><script>window.__svg = 1</script><text>diagrama</text></svg>`;
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob([svg], { type: "image/svg+xml" }));
  const diagrama = { name: `${"f".repeat(32)}-ferramenta.svg`, mime: "image/svg+xml" };
  // Um `.svg` de antes, guardado como texto: o daemon agora o serve como SVG.
  const antigo = { name: `${"0".repeat(32)}-antigo.svg`, path: "/dados/antigo.svg", mime: "text/plain; charset=utf-8" };
  const anexo = { name: `${"1".repeat(32)}-fluxo.svg`, path: "/dados/fluxo.svg", mime: "image/svg+xml" };
  const svgEvents = [
    { seq: 1, ts, type: "user_message", text: "desenhe", attachments: [anexo, antigo] },
    { seq: 2, ts, type: "tool_call", id: "s", name: "excalidraw", input: {} },
    { seq: 3, ts, type: "tool_result", id: "s", output: "", is_error: false, images: [diagrama] },
  ];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const { container } = render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(svgEvents as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  // A imagem da ferramenta e o anexo SVG são `<img>` com a URL `blob:`.
  const list = await screen.findByRole("list", { name: "Imagens de excalidraw" });
  const thumb = await within(list).findByRole("button", { name: "Ver imagem 1 de 1" });
  expect(thumb.querySelector("img")?.getAttribute("src")).toMatch(/^blob:/);
  const attached = await screen.findByRole("button", { name: "Ver fluxo.svg" });
  expect(within(attached).getByRole("img", { name: "fluxo.svg" }).getAttribute("src")).toMatch(/^blob:/);
  // O conteúdo do SVG não entrou na página.
  expect(container.querySelector("#injetado, script")).toBeNull();
  expect(screen.queryByText("diagrama")).toBeNull();
  // O `.svg` antigo fica como cartão, sem link para abrir a URL `blob:` como documento.
  await waitFor(() => expect(screen.getByText("antigo.svg")).toBeTruthy());
  expect(screen.queryByRole("link", { name: "Abrir antigo.svg" })).toBeNull();
  // No visualizador, também `<img>`.
  fireEvent.click(thumb);
  const viewer = await screen.findByRole("dialog", { name: "Imagem 2 de 2" });
  expect(within(viewer).getByRole("img", { name: "Imagem 2 de 2" }).tagName).toBe("IMG");
  expect(viewer.querySelector("script")).toBeNull();
});

test("imagem que o navegador não desenha (AVIF num WebKitGTK antigo) vira aviso no lugar do ícone quebrado", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["avif"], { type: "image/avif" }));
  const foto = { name: `${"2".repeat(32)}-ferramenta.avif`, mime: "image/avif" };
  const anexo = { name: `${"3".repeat(32)}-foto.avif`, path: "/dados/foto.avif", mime: "image/avif" };
  const avifEvents = [
    { seq: 1, ts, type: "user_message", text: "veja", attachments: [anexo] },
    { seq: 2, ts, type: "tool_call", id: "f", name: "Read", input: {} },
    { seq: 3, ts, type: "tool_result", id: "f", output: "", is_error: false, images: [foto] },
  ];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(avifEvents as never)} running={false} taskId="t1" />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  const list = await screen.findByRole("list", { name: "Imagens de Read" });
  fireEvent.error((await within(list).findByRole("button", { name: "Ver imagem 1 de 1" })).querySelector("img")!);
  expect(await within(list).findByText("Imagem indisponível")).toBeTruthy();
  // O anexo vira o cartão com o nome, que abre o arquivo.
  fireEvent.error(within(await screen.findByRole("button", { name: "Ver foto.avif" })).getByRole("img"));
  expect(await screen.findByRole("link", { name: "Abrir foto.avif" })).toBeTruthy();
});

test("SVG e AVIF da pasta da tarefa citados pelo agent também viram miniatura", async () => {
  await i18n.changeLanguage("pt-BR");
  const load = vi.spyOn(api, "taskFileImage").mockResolvedValue(new Blob(["<svg/>"], { type: "image/svg+xml" }));
  const events = [{ seq: 1, ts, type: "message", text: "![Fluxo](/projeto/docs/fluxo.svg)\n\n![Foto](/projeto/foto.avif)" }] as const;
  render(<QueryClientProvider client={new QueryClient()}>
    <Transcript messages={createTranscript().update(events)} running={false} taskId="t1" roots={["/projeto"]} />
  </QueryClientProvider>);
  expect(await screen.findByRole("button", { name: "Ampliar Fluxo" })).toBeTruthy();
  expect(load).toHaveBeenCalledWith("t1", "docs/fluxo.svg", false);
  expect(load).toHaveBeenCalledWith("t1", "foto.avif", false);
});

test("imagens citadas com file:// (imagem ou link) dentro da pasta da tarefa carregam sem [blocked]", async () => {
  await i18n.changeLanguage("pt-BR");
  const load = vi.spyOn(api, "taskFileImage").mockResolvedValue(new Blob(["jpg"], { type: "image/jpeg" }));
  const events = [{
    seq: 1,
    ts,
    type: "message",
    text: "Gerada em:\n\n- [cute_agents.jpg](file:///home/pedro/.gemini/cute_agents.jpg)\n- ![Preview](file:///home/pedro/preview.png)\n- [fora.png](file:///outro/fora.png)",
  }] as const;
  render(<QueryClientProvider client={new QueryClient()}>
    <Transcript messages={createTranscript().update(events)} running={false} taskId="t1" roots={["/home/pedro"]} />
  </QueryClientProvider>);
  expect(await screen.findByRole("button", { name: "Ampliar cute_agents.jpg" })).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Ampliar Preview" })).toBeTruthy();
  expect(load).toHaveBeenCalledWith("t1", ".gemini/cute_agents.jpg", false);
  expect(load).toHaveBeenCalledWith("t1", "preview.png", false);
  expect(load).toHaveBeenCalledTimes(2);
  expect(screen.queryByText(/\[blocked\]/)).toBeNull();
  expect(screen.getByText("fora.png")).toBeTruthy();

  // Botão direito na imagem abre o menu próprio da imagem (Ampliar, Copiar imagem, Salvar imagem…, Copiar caminho).
  const thumb = screen.getByRole("button", { name: "Ampliar cute_agents.jpg" });
  fireEvent.contextMenu(thumb);
  expect(await screen.findByRole("menuitem", { name: "Copiar imagem" })).toBeTruthy();
  expect(screen.getByRole("menuitem", { name: "Salvar imagem…" })).toBeTruthy();
  expect(screen.getByRole("menuitem", { name: "Copiar caminho" })).toBeTruthy();
});
