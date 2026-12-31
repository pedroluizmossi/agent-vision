import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { panelsAsText } from "@/lib/agent-panel-text";
import { panelId, readable } from "@/components/json-render/answer";
import { previewBody } from "@/components/json-render/Preview";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { taskDefaults } from "./test/fixtures";
import { createTranscript, withPartial, type TranscriptMessage } from "@/lib/transcript";

const add = (path: string, value: unknown) => JSON.stringify({ op: "add", path, value });
const el = (type: string, props: object, children: string[] = [], extra: object = {}) => ({ type, props, children, ...extra });
const FORM = [
  add("/root", "r"),
  add("/state", { nome: "", aba: "a" }),
  add("/elements/r", el("Stack", {}, ["n", "b", "so"])),
  add("/elements/n", el("Input", { label: "Nome", value: { $bindState: "/nome" } }, [], { watch: { "/nome": { action: "reply", params: { text: "sem clique" } } } })),
  add("/elements/b", el("Button", { label: "Enviar" }, [], { on: { press: { action: "reply", params: { text: { $template: "Nome: ${/nome}" } } } } })),
  add("/elements/so", el("Text", { text: "escondido" }, [], { visible: { $state: "/aba", eq: "b" } })),
].join("\n");

function show(text: string, taskId?: string) {
  const messages = createTranscript().update([{ seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text }]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><Transcript messages={messages} running={false} taskId={taskId} /></QueryClientProvider>);
}
const fence = (code: string) => `Veja:\n\n\`\`\`spec\n${code}\n\`\`\``;

beforeEach(async () => { vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t1" } as unknown as Task); await i18n.changeLanguage("pt-BR"); });

test("o formulário do painel só manda a mensagem no clique", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ id: "t1" } as Task);
  show(fence(FORM), "t1");
  fireEvent.change(await screen.findByRole("textbox", { name: "Nome" }), { target: { value: "Ana" } });
  expect(screen.queryByText("escondido")).toBeNull();
  await new Promise((done) => setTimeout(done, 20));
  expect(send).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0]!.slice(0, 2)).toEqual(["t1", "Nome: Ana"]);
});

test("o painel respondido fica travado com o que foi preenchido, e dá para responder de novo", async () => {
  const id = `${panelId(FORM)}-a-1`;
  const answered = { ...taskDefaults, id: "t1", panel_answers: [{ id, values: { nome: "Ana", aba: "b" }, at: "2026-12-01T00:01:00Z" }] } as unknown as Task;
  vi.spyOn(api, "task").mockResolvedValue(answered);
  const send = vi.spyOn(api, "sendMessage").mockClear().mockResolvedValue(answered);
  show(fence(FORM), "t1");
  expect(await screen.findByText(/respondido/)).toBeTruthy();
  const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Nome" });
  await waitFor(() => expect(name.value).toBe("Ana"));
  expect(name.disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" }).disabled).toBe(true);
  expect(screen.getByText("escondido")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Responder de novo" }));
  await waitFor(() => expect(name.disabled).toBe(false));
  fireEvent.change(name, { target: { value: "Bia" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0]).toEqual(["t1", "Nome: Bia", { queue: true, panel: { id, values: { nome: "Bia", aba: "b" } } }]);
});

const LABEL = "Painel montado pelo agent";
const task1 = "0f8fad5b-d9cb-469f-a165-70867728950e";
const framed = (panel: HTMLElement) => panel.classList.contains("border");

test("o painel pronto não tem barra, e a moldura é uma só", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t1", title: "Arrumar o login", status: "completed" } as unknown as Task);
  show(fence(FORM), "t1");
  const form = await screen.findByRole("region", { name: LABEL });
  await screen.findByRole("textbox", { name: "Nome" });
  expect(framed(form)).toBe(true);
  expect(form.querySelector(".bg-muted.border-b")).toBeNull();
  expect(screen.queryByText(/montado pelo agent|chegando|respondido/i)).toBeNull();
});

test.each([
  ["TaskCard", [add("/root", "r"), add("/elements/r", el("TaskCard", { id: task1 }))]],
  ["Card", [add("/root", "r"), add("/elements/r", el("Card", { title: "Arrumar o login" }))]],
])("%s sozinho fica só com a própria borda", async (_, code) => {
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: task1, title: "Arrumar o login", status: "completed" } as unknown as Task);
  show(fence(code.join("\n")), "t1");
  const text = await screen.findByText("Arrumar o login");
  const panel = screen.getByRole("region", { name: LABEL });
  expect(framed(panel)).toBe(false);
  expect(panel.querySelectorAll(".border")).toHaveLength(1);
  expect(panel.querySelector(".border")!.contains(text)).toBe(true);
});

test("o cartão de tarefa só diz que ela não existe depois da resposta do daemon", async () => {
  let fail = (_: Error) => {};
  vi.spyOn(api, "task").mockImplementation(() => new Promise((_, reject) => { fail = reject; }));
  show(fence([add("/root", "r"), add("/elements/r", el("TaskCard", { id: task1 }))].join("\n")));
  expect(await screen.findByRole("status", { name: /Carregando a tarefa/ })).toBeTruthy();
  expect(screen.queryByText(/não encontrada/)).toBeNull();
  fail(new Error("não existe"));
  expect(await screen.findByText(/não encontrada/)).toBeTruthy();
});

test("copiar a tabela do painel leva as células separadas por tabulação", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  show(fence([add("/root", "r"), add("/elements/r", el("Table", { columns: ["Nome", "Total"], rows: [["a\nb", 2], ["c", 3.5]] }))].join("\n")));
  fireEvent.click(await screen.findByRole("button", { name: "Copiar tabela" }));
  expect(writeText).toHaveBeenCalledWith("Nome\tTotal\na b\t2\nc\t3.5");
});

test("sem moldura, o cartão respondido ainda diz o estado e reabre", async () => {
  const code = [add("/root", "r"), add("/elements/r", el("Card", { title: "Escolha" }, ["b"])),
    add("/elements/b", el("Button", { label: "Enviar" }, [], { on: { press: { action: "reply", params: { text: "vai" } } } }))].join("\n");
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t1", panel_answers: [{ id: `${panelId(code)}-a-1`, values: {}, at: "2026-12-01T00:01:00Z" }] } as unknown as Task);
  show(fence(code), "t1");
  expect(await screen.findByText("Painel respondido")).toBeTruthy();
  expect(framed(screen.getByRole("region", { name: LABEL }))).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Responder de novo" }));
  await waitFor(() => expect(screen.queryByText("Painel respondido")).toBeNull());
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" }).disabled).toBe(false);
});

test("a correção pedida pelo daemon aparece como aviso, e não como mensagem do usuário", async () => {
  const at = "2026-12-01T00:00:00Z";
  const messages = createTranscript().update([
    { seq: 1, ts: at, type: "user_message", text: "mostre" },
    { seq: 2, ts: at, type: "message", text: "primeira" },
    { seq: 3, ts: at, type: "panel_refused", problems: ["o filho `x` não existe"], attempt: 1, max: 2 },
    { seq: 4, ts: at, type: "message", text: "corrigido" },
  ]);
  render(<QueryClientProvider client={new QueryClient()}><Transcript messages={messages} running={false} taskId="t1" /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: /recebeu o pedido de correção \(1 de 2\)/ }));
  expect(screen.getByText("o filho `x` não existe")).toBeTruthy();
  expect(messages.filter((m) => m.role === "user")).toHaveLength(1);
});

test("o painel com erro fica recolhido numa linha, e o corrigido aparece", async () => {
  const at = "2026-12-01T00:00:00Z";
  const one = (text: string) => [add("/root", "r"), add("/elements/r", el("Text", { text }))].join("\n");
  const transcript = createTranscript();
  const events = [
    { seq: 1, ts: at, type: "user_message" as const, text: "mostre" },
    { seq: 2, ts: at, type: "message" as const, text: `${fence(one("com erro"))}\n\n${fence(one("certo"))}` },
  ];
  const before = transcript.update(events);
  const messages = transcript.update([
    ...events,
    { seq: 3, ts: at, type: "panel_refused" as const, problems: ["falta um filho"], panels: [panelId(one("com erro"))], attempt: 1, max: 2 },
    { seq: 4, ts: at, type: "message" as const, text: fence(one("corrigido")) },
  ]);
  expect(messages[1]).not.toBe(before[1]);
  render(<QueryClientProvider client={new QueryClient()}><Transcript messages={messages} running={false} taskId="t1" /></QueryClientProvider>);
  expect(await screen.findByText("corrigido")).toBeTruthy();
  expect(screen.getByText("certo")).toBeTruthy();
  expect(screen.queryByText("com erro")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /recebeu o pedido de correção \(1 de 2\)/ }));
  expect(await screen.findByText("com erro")).toBeTruthy();
  expect(screen.getByText("falta um filho")).toBeTruthy();
});

test("o painel que chegou aos poucos responde com a marca do texto inteiro", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t1" } as unknown as Task);
  const send = vi.spyOn(api, "sendMessage").mockClear().mockResolvedValue({ id: "t1" } as Task);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const at = "2026-12-01T00:00:00Z";
  const transcript = createTranscript();
  const asked = { seq: 1, ts: at, type: "user_message" as const, text: "mostre" };
  const view = (messages: TranscriptMessage[], running: boolean) => <QueryClientProvider client={client}><Transcript messages={messages} running={running} taskId="t1" /></QueryClientProvider>;
  const text = fence(FORM);
  const start = transcript.update([asked]);
  const partial = (size: number) => withPartial(start, { task_id: "t1", seq: 1, thinking: false, text: text.slice(0, size) });
  const { rerender } = render(view(partial(text.indexOf('{"op":"add","path":"/elements/so"')), true));
  expect(await screen.findByRole("button", { name: "Enviar" })).toBeTruthy();
  rerender(view(transcript.update([asked, { seq: 2, ts: at, type: "message", text }]), false));
  await waitFor(() => expect(screen.queryByText(/chegando/)).toBeNull());
  fireEvent.click(await screen.findByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0]![2]?.panel?.id).toBe(`${panelId(FORM)}-a-2`);
});

test("sem tarefa, o botão do painel fica desligado", async () => {
  show(fence(FORM));
  expect((await screen.findByRole<HTMLButtonElement>("button", { name: "Enviar" })).disabled).toBe(true);
});

test("componente fora do catálogo é recusado, com o texto recebido", async () => {
  const { container } = show(fence([add("/root", "r"), add("/elements/r", el("Iframe", { src: "https://example.com" }))].join("\n")), "t1");
  expect(await screen.findByText(/Painel recusado/)).toBeTruthy();
  expect(container.querySelector("iframe")).toBeNull();
});

test("um .spec de RPM continua sendo um bloco de código", async () => {
  show(fence("Name: av\nVersion: 1"), "t1");
  expect((await screen.findByText(/Name: av/)).closest("pre")).toBeTruthy();
  expect(screen.queryByText(/Painel recusado/)).toBeNull();
});

test("gráfico não lê caminho de fora da pasta da tarefa", async () => {
  const read = vi.spyOn(api, "taskFile");
  show(fence([add("/root", "r"), add("/elements/r", el("LineChart", { label: "Tempo", file: "../fora.json", x: "x", y: "y", name: "Agora" }))].join("\n")), "t1");
  expect(await screen.findByText(/não foi possível ler/)).toBeTruthy();
  expect(read).not.toHaveBeenCalled();
});

test("a prévia roda na página isolada, recebe o HTML e o tema, e se ajusta à altura do conteúdo", async () => {
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "<style>button{color:red}</style><button>Delegar</button><script>go()</script><script src='https://x.test/a.js'></script>", revision: "r1" });
  show(fence([add("/root", "r"), add("/elements/r", el("Preview", { label: "Tecla", file: "botoes/01.html" }))].join("\n")), "t1");
  const frame = await screen.findByTitle<HTMLIFrameElement>("Tecla");
  await waitFor(() => expect(read).toHaveBeenCalledWith("t1", "botoes/01.html"));
  expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
  expect(frame.getAttribute("src")).toMatch(/\/api\/preview-frame$/);
  const post = vi.spyOn(frame.contentWindow!, "postMessage").mockImplementation(() => {});
  const say = (preview: object, source: MessageEventSource | null = frame.contentWindow) =>
    fireEvent(window, new MessageEvent("message", { data: { preview }, source }));
  expect(post).not.toHaveBeenCalled();
  say({ ready: true });
  await waitFor(() => expect(post).toHaveBeenCalled());
  const [sent] = post.mock.calls.at(-1) as unknown as [{ html: string; theme: { tokens: object } }];
  expect(sent.html).toContain("<button>Delegar</button><script>go()</script>");
  expect(sent.html).not.toContain("x.test");
  expect(sent.theme.tokens).toHaveProperty("--ui-background");
  say({ height: 333 });
  await waitFor(() => expect(frame.style.height).toBe("333px"));
  // Uma prévia sem fim não toma a conversa, e outra janela não fala por ela.
  say({ height: 99999 });
  await waitFor(() => expect(frame.style.height).toBe("720px"));
  say({ height: 50 }, window);
  expect(frame.style.height).toBe("720px");
  say({ error: "x is not defined" });
  expect(await screen.findByText(/O script da prévia falhou: x is not defined/)).toBeTruthy();
});

test("a prévia não lê arquivo de fora da pasta da tarefa", async () => {
  const read = vi.spyOn(api, "taskFile").mockClear();
  show(fence([add("/root", "r"), add("/elements/r", el("Preview", { label: "Tecla", file: "/etc/passwd" }))].join("\n")), "t1");
  expect(await screen.findByText(/não foi possível ler/)).toBeTruthy();
  expect(read).not.toHaveBeenCalled();
});

test("links, metas e quadros saem da prévia; estilo e âncora ficam", () => {
  const html = previewBody(`<meta http-equiv="refresh" content="0;url=https://x.test"><base href="https://x.test"><style>a{color:red}</style>
    <a href="https://x.test" ping="https://x.test" target="_self">a</a><a href="#b">b</a><iframe src="https://x.test"></iframe><script src="https://x.test"></script>
    <svg><a xlink:href="https://x.test"><animate attributeName="href" to="https://x.test"></animate></a><use href="#i"></use></svg>`);
  expect(html).not.toContain("x.test");
  expect(html).toContain("<style>a{color:red}</style>");
  expect(html).toContain('href="#b"');
  expect(html).toContain('href="#i"');
});

test("o que o painel manda se lê sem JSON", () => {
  expect(readable({ titulo: "Bug", sempre: true, notas: "" }, "sim", "não")).toBe("- titulo: Bug\n- sempre: sim\n- notas: —");
  expect(readable([{ id: "x1", nome: "Testes", feito: false }, "solto"], "sim", "não")).toBe("1. nome: Testes; feito: não\n2. solto");
  expect(readable({ passos: [{ nome: "a" }] }, "sim", "não")).toBe("- passos:\n  1. nome: a");
});

const at = "2026-12-01T00:00:00Z";
const says = (seq: number, text: string) => ({ seq, ts: at, type: "message" as const, text });
const asks = (seq: number, text = "mostre") => ({ seq, ts: at, type: "user_message" as const, text });
const done = (seq: number, text: string, is_error = false) => ({ seq, ts: at, type: "result" as const, text, is_error, cost_usd: null, duration_ms: null }) as never;
function chat(events: Parameters<ReturnType<typeof createTranscript>["update"]>[0], props: Partial<Parameters<typeof Transcript>[0]> = {}, taskId = "t2") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = (more: typeof props = {}) => <QueryClientProvider client={client}><Transcript messages={createTranscript().update(events)} running={false} taskId={taskId} {...props} {...more} /></QueryClientProvider>;
  const shown = render(view());
  return { ...shown, again: (more: typeof props) => shown.rerender(view(more)) };
}
const name = () => screen.findByRole<HTMLInputElement>("textbox", { name: "Nome" });

test("o que foi digitado continua quando a tarefa termina e quando se volta à conversa", async () => {
  const text = fence(FORM);
  const { again, unmount } = chat([asks(1), says(2, text)], {}, "rascunho");
  fireEvent.change(await name(), { target: { value: "Ana" } });
  again({ result: { text, failed: false } });
  expect(await screen.findByRole("region", { name: "Resultado" })).toBeTruthy();
  expect((await name()).value).toBe("Ana");
  unmount();
  chat([asks(1), says(2, text)], {}, "rascunho");
  expect((await name()).value).toBe("Ana");
});

test("o mesmo formulário mandado de novo é outro painel", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t2", panel_answers: [{ id: `${panelId(FORM)}-a-2`, values: { nome: "Ana", aba: "a" }, at }] } as unknown as Task);
  chat([asks(1), says(2, fence(FORM)), asks(3), says(4, fence(FORM))]);
  expect(await screen.findByText(/respondido/)).toBeTruthy();
  const [first, second] = screen.getAllByRole<HTMLInputElement>("textbox", { name: "Nome" });
  await waitFor(() => expect(first!.disabled).toBe(true));
  expect([second!.disabled, second!.value]).toEqual([false, ""]);
});

test("com o painel chegando dá para preencher, mas não para enviar", async () => {
  const text = fence(FORM);
  const messages = withPartial(createTranscript().update([asks(1)]), { task_id: "t2", seq: 1, thinking: false, text: text.slice(0, text.indexOf('{"op":"add","path":"/elements/so"')) });
  chat([], { messages, running: true });
  expect((await name()).disabled).toBe(false);
  expect(screen.getByText("Painel chegando…")).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" }).disabled).toBe(true);
});

const STEPS = [
  add("/root", "r"),
  add("/state", { etapa: 1, enviado: false }),
  add("/elements/r", el("Stack", {}, ["v", "e", "um", "ok"])),
  add("/elements/v", el("Button", { label: "Voltar" }, [], { on: { press: { action: "setState", params: { statePath: "/etapa", value: 0 } } } })),
  add("/elements/e", el("Button", { label: "Enviar" }, [], { on: { press: [{ action: "reply", params: { text: "segue" } }, { action: "setState", params: { statePath: "/enviado", value: true } }] } })),
  add("/elements/um", el("Text", { text: "etapa zero" }, [], { visible: { $state: "/etapa", eq: 0 } })),
  add("/elements/ok", el("Text", { text: "obrigado" }, [], { visible: { $state: "/enviado" } })),
].join("\n");

test("depois do envio, o obrigado fica e dá para navegar no painel travado", async () => {
  const send = vi.spyOn(api, "sendMessage").mockClear().mockImplementation(async (_id, _text, options) =>
    ({ ...taskDefaults, id: "t2", panel_answers: [{ ...options!.panel!, at }] }) as unknown as Task);
  chat([asks(1), says(2, fence(STEPS))]);
  fireEvent.click(await screen.findByRole("button", { name: "Enviar" }));
  expect(await screen.findByText(/respondido/)).toBeTruthy();
  expect(send.mock.calls[0]![2]!.panel!.values).toEqual({ etapa: 1, enviado: true });
  expect(screen.getByText("obrigado")).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" }).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Voltar" }));
  expect(await screen.findByText("etapa zero")).toBeTruthy();
});

test("se o envio falha, o obrigado some e dá para tentar de novo", async () => {
  vi.spyOn(api, "sendMessage").mockClear().mockRejectedValue(new Error("sem rede"));
  chat([asks(1), says(2, fence(STEPS))]);
  const button = await screen.findByRole<HTMLButtonElement>("button", { name: "Enviar" });
  fireEvent.click(button);
  await waitFor(() => expect(api.sendMessage).toHaveBeenCalledOnce());
  await waitFor(() => expect(screen.queryByText("obrigado")).toBeNull());
  await waitFor(() => expect(button.disabled).toBe(false));
});

test("o raciocínio do agent não vira painel", async () => {
  chat([asks(1), { seq: 2, ts: at, type: "thinking", text: fence(FORM) }, says(3, "pronto")], { level: "thinking" });
  fireEvent.click((await screen.findAllByRole("button", { name: /Pensa|Racioc/ }))[0]!);
  await screen.findByText(/elements\/n/);
  expect(screen.queryByRole("textbox", { name: "Nome" })).toBeNull();
});

const chart = (file: string) => fence([add("/root", "r"), add("/elements/r", el("LineChart", { label: "Tempo", file, x: "x", y: "y", name: "Agora" }))].join("\n"));
const lines = (container: HTMLElement) => [...container.querySelectorAll("path.stroke-running")].map((p) => p.getAttribute("d"));

test("o gráfico usa a largura toda numa série de anos e desenha a linha de zeros", async () => {
  vi.spyOn(api, "taskFile").mockImplementation(async (_id, file) => ({ text: JSON.stringify({ x: [2020, 2023, 2026], y: file === "z.json" ? [0, 0, 0] : [1, 2, 3], v: [] }), revision: "r1" }));
  const { container } = chat([asks(1), says(2, `${chart("a.json")}\n\n${chart("z.json")}`)]);
  await waitFor(() => expect(lines(container)).toHaveLength(2));
  const [years, zeros] = lines(container);
  expect(years).toMatch(/^M0\.00 .*L50\.00 .*L100\.00 /);
  expect(zeros).toBe("M0.00 100.00L50.00 100.00L100.00 100.00");
  expect(screen.getAllByText("2020")).toHaveLength(2);
});

test("a mensagem nova lê de novo o arquivo que o agent regravou", async () => {
  let version = 0;
  const read = vi.spyOn(api, "taskFile").mockClear().mockImplementation(async () => ({ text: JSON.stringify({ x: [0, 1], y: [0, ++version * 10] }), revision: "r1" }));
  chat([asks(1), says(2, chart("a.json")), asks(3), says(4, chart("a.json"))]);
  await waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  expect(await screen.findByRole("figure", { name: /máximo de 20/ })).toBeTruthy();
});

test("depois da correção, o cartão do resultado é o painel corrigido, sem repetir a resposta", async () => {
  const [bad, good] = ["velho", "novo"].map((text) => fence([add("/root", "r"), add("/elements/r", el("Text", { text }))].join("\n")).replace("Veja:", `Achei 3 bugs (${text}):`));
  const refused = { seq: 4, ts: at, type: "panel_refused" as const, problems: ["x"], panels: [], attempt: 1, max: 2 };
  const { unmount } = chat([asks(1), says(2, bad!), done(3, bad!), refused, says(5, good!), done(6, good!)], { result: { text: "Achei 3 bugs, com o painel trocado", failed: false } });
  const card = await screen.findByRole("region", { name: "Resultado" });
  await waitFor(() => expect(card.textContent).toContain("Achei 3 bugs (novo)"));
  expect(screen.getAllByText("novo")).toHaveLength(1);
  unmount();
  // A correção não terminou: o resultado é a resposta original, no lugar dela.
  chat([asks(1), says(2, bad!), done(3, bad!), refused, done(5, "529", true)], { result: { text: bad!, failed: false } });
  await screen.findByRole("region", { name: "Resultado" });
  expect(await screen.findAllByText(/Achei 3 bugs/)).toHaveLength(1);
});

test("copiar a resposta leva texto, e não o JSON do painel", () => {
  const code = [
    add("/root", "r"), add("/state", { nome: "Ana", itens: [{ n: "um" }, { n: "dois" }] }),
    add("/elements/r", el("Stack", {}, ["m", "t", "i", "l", "b", "ok"])),
    add("/elements/ok", el("Text", { text: "obrigado" }, [], { visible: { $state: "/enviado" } })),
    add("/elements/m", el("Metric", { label: "Testes", value: 42, detail: "3 novos" })),
    add("/elements/t", el("Table", { columns: ["A", "B"], rows: [["x|y", 1]] })),
    add("/elements/i", el("Input", { label: "Nome", value: { $bindState: "/nome" } })),
    add("/elements/l", el("Stack", {}, ["x"], { repeat: { statePath: "/itens" } })),
    add("/elements/x", el("Badge", { label: { $item: "n" } })),
    add("/elements/b", el("Button", { label: "Enviar" })),
  ].join("\n");
  expect(panelsAsText(`${fence(code)}\n\nFim.`)).toBe("Veja:\n\n- Testes: **42** (3 novos)\n\n| A | B |\n| --- | --- |\n| x\\|y | 1 |\n\n- Nome: Ana\n- um\n- dois\n\nFim.");
  const rpm = fence("Name: av");
  expect(panelsAsText(rpm)).toBe(rpm);
});

test("o controle deslizante do painel tem nome, limites e muda o valor na tela", async () => {
  show(fence([
    add("/root", "s"), add("/state", { horas: 4 }),
    add("/elements/s", el("Slider", { label: "Horas", value: { $bindState: "/horas" }, min: 1, max: 8, unit: "h" })),
  ].join("\n")));
  const slider = await screen.findByRole<HTMLInputElement>("slider", { name: "Horas" });
  expect([slider.min, slider.max, slider.value]).toEqual(["1", "8", "4"]);
  fireEvent.keyDown(slider, { key: "ArrowRight" });
  expect(await screen.findByText("5 h")).toBeTruthy();
});
