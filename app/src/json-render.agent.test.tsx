import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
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

beforeEach(async () => { await i18n.changeLanguage("pt-BR"); });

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
  const id = panelId(FORM);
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

test("a correção pedida pelo daemon aparece como aviso, e não como mensagem do usuário", async () => {
  const at = "2026-12-01T00:00:00Z";
  const messages = createTranscript().update([
    { seq: 1, ts: at, type: "user_message", text: "mostre" },
    { seq: 2, ts: at, type: "message", text: "primeira" },
    { seq: 3, ts: at, type: "panel_refused", problems: ["o filho `x` não existe"], attempt: 1, max: 2 },
    { seq: 4, ts: at, type: "message", text: "corrigido" },
  ]);
  render(<QueryClientProvider client={new QueryClient()}><Transcript messages={messages} running={false} taskId="t1" /></QueryClientProvider>);
  expect(await screen.findByText(/recebeu o pedido de correção \(1 de 2\)/)).toBeTruthy();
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
  const line = screen.getByText(/recebeu o pedido de correção \(1 de 2\)/);
  const details = line.closest("details")!;
  details.open = true;
  fireEvent(details, new Event("toggle"));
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
  expect(send.mock.calls[0]![2]?.panel?.id).toBe(panelId(FORM));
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
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "<style>button{color:red}</style><button>Delegar</button><script>go()</script><script src='https://x.test/a.js'></script>" });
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
