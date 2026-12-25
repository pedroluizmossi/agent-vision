import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { previewBody } from "@/components/json-render/Preview";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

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

test("a prévia mostra o HTML do arquivo sem script, sem rede e sem acesso ao app", async () => {
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "<style>button{color:red}</style><button>Delegar</button><script>alert(1)</script>" });
  show(fence([add("/root", "r"), add("/elements/r", el("Preview", { label: "Tecla", file: "botoes/01.html" }))].join("\n")), "t1");
  const frame = await screen.findByTitle<HTMLIFrameElement>("Tecla");
  expect(read).toHaveBeenCalledWith("t1", "botoes/01.html");
  expect(frame.tagName).toBe("IFRAME");
  expect(frame.getAttribute("sandbox")).toBe("");
  expect(frame.srcdoc).toContain("default-src 'none'");
  expect(frame.srcdoc).toContain("<button>Delegar</button>");
  expect(frame.srcdoc).not.toContain("<script");
});

test("a prévia não lê arquivo de fora da pasta da tarefa", async () => {
  const read = vi.spyOn(api, "taskFile").mockClear();
  show(fence([add("/root", "r"), add("/elements/r", el("Preview", { label: "Tecla", file: "/etc/passwd" }))].join("\n")), "t1");
  expect(await screen.findByText(/não foi possível ler/)).toBeTruthy();
  expect(read).not.toHaveBeenCalled();
});

test("links, metas e quadros saem da prévia; estilo e âncora ficam", () => {
  const html = previewBody(`<meta http-equiv="refresh" content="0;url=https://x.test"><base href="https://x.test"><style>a{color:red}</style>
    <a href="https://x.test" ping="https://x.test" target="_self">a</a><a href="#b">b</a><iframe src="https://x.test"></iframe>
    <svg><a xlink:href="https://x.test"><animate attributeName="href" to="https://x.test"></animate></a><use href="#i"></use></svg>`);
  expect(html).not.toContain("x.test");
  expect(html).toContain("<style>a{color:red}</style>");
  expect(html).toContain('href="#b"');
  expect(html).toContain('href="#i"');
});
