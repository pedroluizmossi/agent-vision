import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type Attachment, type Project, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/home/dev/projeto",
  role: null,
  model: null,
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.05,
  summary: "Há um arquivo.",
  retry_of: null,
  turns: 1,
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const events: TaskEvent[] = [
  { type: "user_message", text: "liste os arquivos" },
  { type: "session_started", session_id: "s1", model: "haiku" },
  { type: "message", text: "Há um arquivo." },
  { type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.05, duration_ms: 900 },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
];

/** WebSocket falso que guarda a última conexão, para o teste mandar mensagens do barramento. */
class FakeSocket {
  static last: FakeSocket | null = null;
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

const bus = (kind: string, data: unknown) =>
  act(() => FakeSocket.last?.onmessage?.({ data: JSON.stringify({ kind, data }) }));

const agent = createAgent({ allow: () => true });

function setup(task: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.removeItem("av.workspace");
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  setup(base);
});

afterEach(() => vi.unstubAllGlobals());

function renderTask(task: Task) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const field = () => screen.getByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;

test("acompanha a largura da conversa ao abrir e fechar Arquivos e mantém o campo e o rascunho", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  let width = 960;
  const measure = Element.prototype.getBoundingClientRect;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (this.matches('[data-slot="scroll-area-viewport"]') && this.querySelector("h2")?.textContent === "Conversa") {
      return new DOMRect(0, 0, width, 400);
    }
    return measure.call(this);
  });
  renderTask(base);
  // A primeira conversa do arquivo carrega o app inteiro: no CI isso já passou dos 5 s do padrão.
  await screen.findByText("Há um arquivo.", { selector: "p" }, { timeout: 12_000 });
  const input = field();
  const files = screen.getByRole("button", { name: "Arquivos" });
  const columnWidthVar = () => input.form?.parentElement?.style.getPropertyValue("--av-transcript-w");
  expect(input.form?.style.width).toBe("var(--av-transcript-w, 100%)");
  expect(columnWidthVar()).toBe("");
  fireEvent.input(input, { target: { value: "rascunho" } });

  width = 680;
  fireEvent.click(files);
  expect(columnWidthVar()).toBe("680px");
  expect(field()).toBe(input);
  expect(input.value).toBe("rascunho");

  width = 960;
  fireEvent.click(files);
  expect(columnWidthVar()).toBe("");
  expect(field()).toBe(input);
});

test("o texto continua no campo quando o envio é recusado", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  const sent = vi.spyOn(api, "sendMessage").mockRejectedValue(new ApiError("a sessão da tarefa está indisponível", 400));
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["e agora?"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalledWith(base.id, "e agora?", {}));
  // O ui-sdk repete o erro na região `aria-live` dele (só para leitores de tela), um instante depois.
  expect(await screen.findByText("a sessão da tarefa está indisponível", { selector: "[data-slot=field-error]" })).toBeTruthy();
  expect(field().value).toBe("e agora?");
});

test("↑ no campo vazio traz o pedido anterior e ↓ volta", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  fireEvent.keyDown(field(), { key: "ArrowUp" });
  expect(field().value).toBe("liste os arquivos");
  fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect(field().value).toBe("");
});

test("no pedido trazido pelo ↑, o ↓ no meio do texto ou com Shift só anda o cursor", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  fireEvent.keyDown(field(), { key: "ArrowUp" });
  expect(field().value).toBe("liste os arquivos");
  // Com o cursor no meio do pedido trazido, `↓` é do campo (ex.: descer uma linha), e não troca o texto.
  field().setSelectionRange(3, 3);
  fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect(field().value).toBe("liste os arquivos");
  field().setSelectionRange(field().value.length, field().value.length);
  fireEvent.keyDown(field(), { key: "ArrowDown", shiftKey: true });
  expect(field().value).toBe("liste os arquivos");
  fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect(field().value).toBe("");
});

test("com o agent rodando, a mensagem entra no turno e dá para tirá-la antes de lida", async () => {
  const running: Task = { ...base, status: "running", finished_at: null, summary: null };
  setup(running);
  renderTask(running);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  expect(field().disabled).toBe(false);
  const queued: Task = { ...running, queue: [{ id: "q1", text: "rode os testes", created_at: "2026-11-24T00:00:02Z", enter_turn: true }] };
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(queued);
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["rode os testes"] },
      { ref: "Enviar para este turno", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalledWith(running.id, "rode os testes", { queue: true, enter_turn: true }));
  const list = await screen.findByRole("region", { name: "1 mensagem esperando para sair" });
  expect(within(list).getByText("rode os testes")).toBeTruthy();
  expect(within(list).getByRole("status").textContent).toBe("Entra depois da etapa atual");
  expect(field().value).toBe("");

  const removed = vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...running, queue: [] });
  fireEvent.click(within(list).getByRole("button", { name: "Tirar da fila" }));
  await waitFor(() => expect(removed).toHaveBeenCalledWith(running.id, "q1"));
  await waitFor(() => expect(screen.queryByRole("region", { name: /esperando para sair/ })).toBeNull());
});

test("mostra a resposta enquanto o agent escreve e troca pela completa", async () => {
  const running: Task = { ...base, status: "running", finished_at: null, summary: null };
  setup(running);
  renderTask(running);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  // A animação põe cada palavra num span: compara o texto do parágrafo inteiro.
  const paragraph = (text: string) => (_: string, el: Element | null) => el?.tagName === "P" && el.textContent === text;
  await bus("task_partial", { task_id: running.id, seq: 4, thinking: false, text: "Estou lendo o" });
  const live = await screen.findByText(paragraph("Estou lendo o"));
  // Só a resposta ao vivo anima; o histórico aberto aparece parado.
  expect(live.querySelector("[data-sd-animate]")).toBeTruthy();
  expect(screen.getByText("Há um arquivo.", { selector: "p" }).querySelector("[data-sd-animate]")).toBeNull();
  const writing = live.closest("[aria-busy='true']")!;
  // Um pedaço velho (antes do último evento) não aparece.
  await bus("task_event", { task_id: running.id, seq: 5, ts: "2026-11-24T00:00:02Z", type: "message", text: "Estou lendo o README." });
  const done = await screen.findByText(paragraph("Estou lendo o README."));
  // O texto gravado ocupa o mesmo lugar da resposta ao vivo: nada remonta nem anima de novo.
  expect(writing.isConnected && writing.contains(done)).toBe(true);
  expect(writing.getAttribute("aria-busy")).toBeNull();
  expect(screen.queryByText(paragraph("Estou lendo o"))).toBeNull();
  await bus("task_partial", { task_id: running.id, seq: 4, thinking: false, text: "atrasado" });
  expect(screen.queryByText(paragraph("atrasado"))).toBeNull();
});

test("o raciocínio sendo escrito ocupa o lugar do Trabalhando…", async () => {
  const running: Task = { ...base, status: "running", finished_at: null, summary: null };
  setup(running);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: "leia" },
    { type: "tool_call", id: "a", name: "Read", input: { file_path: "/p/a.ts" } },
    { type: "tool_result", id: "a", output: "ok", is_error: false },
  ].map((e, i) => ({ ...e, task_id: running.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent));
  renderTask(running);
  const working = () => screen.queryAllByText("Trabalhando…");
  await waitFor(() => expect(working()).toHaveLength(1));
  await bus("task_partial", { task_id: running.id, seq: 3, thinking: true, text: "Conferindo o teste" });
  expect(await screen.findByText((_, el) => el?.tagName === "P" && el.textContent === "Conferindo o teste")).toBeTruthy();
  expect(working()).toHaveLength(0);
});

test("anexa uma imagem e manda o nome que o daemon devolveu", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  const upload = vi.spyOn(api, "uploadAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/abc.png", mime: "image/png" });
  const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
  const image = new File(["x"], "tela.png", { type: "image/png" });
  fireEvent.change(input, { target: { files: [image] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(base.id, image));
  const list = await screen.findByRole("list", { name: "Arquivos anexados" });
  expect(within(list).getByRole("button", { name: "Tirar tela.png" })).toBeTruthy();

  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued" });
  await waitFor(() => expect((screen.getByRole("button", { name: "Enviar ao agent" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(sent).toHaveBeenCalledWith(base.id, "[Imagem 1]", { attachments: ["abc.png"] }));
});

test("cada imagem marca no texto a posição e a ordem dela, e tirar uma renumera as outras", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  let failThird = (_: Error) => {};
  vi.spyOn(api, "uploadAttachment").mockImplementation((_, sent) => {
    const file = sent as File;
    return file.name === "c.png"
    ? new Promise((_, reject) => { failThird = reject; })
    : Promise.resolve({ name: file.name, path: `/dados/${file.name}`, mime: file.type });
  });
  const paste = (name: string, type = "image/png") => fireEvent.paste(field(), { clipboardData: { files: [new File(["x"], name, { type })] } });
  const thumb = (name: string) => screen.getByRole("button", { name: `Tirar ${name}` }).closest("li")!;

  fireEvent.input(field(), { target: { value: "antes depois" } });
  field().setSelectionRange(5, 5);
  paste("a.png");
  await waitFor(() => expect(field().selectionStart).toBe("antes [Imagem 1]".length));
  expect(field().value).toBe("antes [Imagem 1] depois");
  field().setSelectionRange(field().value.length, field().value.length);
  paste("notas.txt", "text/plain");
  paste("b.png");
  expect(field().value).toBe("antes [Imagem 1] depois [Imagem 2] ");
  expect(within(thumb("b.png")).getByText("Imagem 2")).toBeTruthy();
  expect(within(thumb("notas.txt")).queryByText(/^Imagem/)).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Tirar a.png" }));
  expect(field().value).toBe("antes depois [Imagem 1] ");
  expect(within(thumb("b.png")).getByText("Imagem 1")).toBeTruthy();

  // O arquivo que o daemon recusou leva o marcador dele.
  field().setSelectionRange(field().value.length, field().value.length);
  paste("c.png");
  expect(field().value).toBe("antes depois [Imagem 1] [Imagem 2] ");
  await act(async () => failThird(new Error("recusado")));
  expect(field().value).toBe("antes depois [Imagem 1] ");
});

test("o anexo e as opções não enviados continuam no campo da tarefa ao sair da tela e voltar", async () => {
  const router = renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  vi.spyOn(api, "uploadAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/abc.png", mime: "image/png" });
  fireEvent.input(field(), { target: { value: "veja o print" } });
  fireEvent.paste(field(), { clipboardData: { files: [new File(["x"], "tela.png", { type: "image/png" })] } });
  await screen.findByRole("button", { name: "Tirar tela.png" });

  await act(() => router.navigate({ to: "/usage" }));
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Continuar a conversa" })).toBeNull());
  await act(() => router.navigate({ to: "/tasks/$taskId", params: { taskId: base.id } }));
  expect(await screen.findByRole("button", { name: "Tirar tela.png" })).toBeTruthy();
  expect(field().value).toBe("veja o print [Imagem 1] ");

  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued" });
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(sent).toHaveBeenCalledWith(base.id, "veja o print [Imagem 1]", { attachments: ["abc.png"] }));
  expect(screen.queryByRole("button", { name: "Tirar tela.png" })).toBeNull();
});

test("renomeia a tarefa e repete a última mensagem depois de uma falha", async () => {
  const failed: Task = { ...base, status: "failed", summary: "erro da API" };
  setup(failed);
  renderTask(failed);
  await screen.findByRole("heading", { name: "liste os arquivos" });
  const renamed = vi.spyOn(api, "annotateTask").mockResolvedValue({ ...failed, title: "Arquivos do projeto" });
  fireEvent.click(screen.getAllByRole("button", { name: "Renomear" })[0]);
  await screen.findByRole("textbox", { name: "Nome" });
  const saved = await agent.act({
    steps: [
      { ref: "Nome", action: "setValue", args: ["Arquivos do projeto"] },
      { ref: "Salvar", action: "press" },
    ],
  });
  expect(saved.ok, saved.error?.message).toBe(true);
  await waitFor(() => expect(renamed).toHaveBeenCalledWith(failed.id, { title: "Arquivos do projeto" }));
  expect(await screen.findByRole("heading", { name: "Arquivos do projeto" })).toBeTruthy();

  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...failed, status: "queued" });
  fireEvent.click(screen.getByRole("button", { name: "Repetir a última mensagem" }));
  await waitFor(() => expect(sent).toHaveBeenCalledWith(failed.id, "liste os arquivos", { resend: 1 }));
});

test("cada resposta tem o botão de copiar", async () => {
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  // A última resposta vira o cartão Resultado; o botão de copiar da mensagem continua lá.
  expect(screen.getAllByRole("button", { name: "Copiar resposta" }).length).toBeGreaterThan(0);
});

test("o botão do modelo mostra o que vale e o menu escolhe modelo e esforço para a próxima mensagem", async () => {
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "sonnet", name: "Sonnet", description: null, provider: null, default: true, efforts: ["low", "high"], default_effort: "low" },
    { id: "opus", name: "Opus", description: null, provider: null, default: false, efforts: ["low", "high", "max"], default_effort: "high" },
  ]);
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  // O catálogo chega sem abrir o menu: ninguém escolheu, e o esforço é o padrão do modelo.
  fireEvent.click(await screen.findByRole("button", { name: "Modelo e esforço: Sonnet · Baixo (padrão)" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Opus" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: /Esforço/ }));
  // Os níveis seguem o modelo escolhido, com o padrão dele marcado.
  expect(await screen.findByRole("menuitemradio", { name: "Padrão do agent (Alto)" })).toBeTruthy();
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Máximo" }));
  expect(await screen.findByRole("button", { name: "Modelo e esforço (alterados): Opus · Máximo" })).toBeTruthy();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });

  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued" });
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["capriche"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalledWith(base.id, "capriche", { model: "opus", effort: "max" }));
});

test("os Detalhes dizem o esforço da conversa, de onde ele veio e quando a CLI não o informou", async () => {
  const details = async (patch: Partial<Task>) => {
    const task: Task = { ...base, model_used: "claude-opus-5-6", ...patch };
    vi.spyOn(api, "task").mockResolvedValue(task);
    vi.spyOn(api, "tasks").mockResolvedValue([task]);
    renderTask(task);
    const line = (await screen.findByText("claude-opus-5-6", { selector: "span" })).parentElement!.textContent;
    cleanup();
    return line;
  };
  expect(await details({ effort: "high", effort_used: "high" })).toBe("claude-opus-5-6 · Alto");
  expect(await details({ effort_used: "medium" })).toBe("claude-opus-5-6 · Médio (padrão)");
  // Rodou antes de o daemon guardar o esforço: o padrão de hoje pode não ser o daquele turno.
  expect(await details({})).toBe("claude-opus-5-6 · esforço não informado");
});

test("a linha do campo mostra agent, pasta, autonomia e contexto, e o modelo só se não for o escolhido", async () => {
  const full: Task = { ...base, autonomy: "full", model: "haiku", model_used: "claude-sonnet-5-5", context: { used: 10, window: 100 } };
  vi.spyOn(api, "task").mockResolvedValue(full);
  vi.spyOn(api, "tasks").mockResolvedValue([full]);
  renderTask(full);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  const form = screen.getByRole("textbox", { name: "Continuar a conversa" }).closest("form")!;
  expect(within(form).getByText("Respondeu: claude-sonnet-5-5")).toBeTruthy();
  expect(within(form).getByRole("button", { name: /^Contexto: 10%/ })).toBeTruthy();
  // Agent e pasta não mudam numa conversa; só a autonomia é escolha.
  expect(within(form).getAllByRole("combobox").map((el) => el.getAttribute("aria-label"))).toEqual([
    "Permissões da mensagem",
  ]);
});

test("a autonomia escolhida na linha vai no próximo envio e não destaca o botão do modelo", async () => {
  const reading: Task = { ...base, autonomy: "read_only" };
  vi.spyOn(api, "task").mockResolvedValue(reading);
  vi.spyOn(api, "tasks").mockResolvedValue([reading]);
  renderTask(reading);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  fireEvent.click(screen.getByRole("combobox", { name: "Permissões da mensagem" }));
  fireEvent.click(await screen.findByRole("option", { name: /^Total/ }));
  expect(screen.getByRole("button", { name: /^Modelo e esforço: Padrão/ })).toBeTruthy();
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued" });
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["agora edite"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalledWith(base.id, "agora edite", { autonomy: "full" }));
});

test("arquivo que não é imagem aparece como cartão com o nome, no campo e na conversa", async () => {
  vi.spyOn(api, "events").mockResolvedValue([
    ...events,
    { type: "user_message", text: "veja o log", attachments: [{ name: "0123456789abcdef0123456789abcdef-build.log", path: "/dados/build.log", mime: "text/plain; charset=utf-8" }] },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent));
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["falhou"]));
  renderTask(base);
  // Na conversa, o nome sem o prefixo do daemon.
  expect(await screen.findByRole("link", { name: "Abrir build.log" })).toBeTruthy();
  const upload = vi.spyOn(api, "uploadAttachment").mockResolvedValue({ name: "abc-dados.csv", path: "/dados/dados.csv", mime: "text/plain; charset=utf-8" });
  const csv = new File(["a;b"], "dados.csv", { type: "text/csv" });
  fireEvent.change(document.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [csv] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(base.id, csv));
  const list = await screen.findByRole("list", { name: "Arquivos anexados" });
  expect(within(list).getByText("dados.csv")).toBeTruthy();
  expect(within(list).queryByRole("img")).toBeNull();
});

test("o campo aceita qualquer arquivo, e o que não é imagem de verdade perde a miniatura ao ser guardado", async () => {
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderTask(base);
  let finish = (_: Attachment) => {};
  const upload = vi.spyOn(api, "uploadAttachment").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  await waitFor(() => expect(document.querySelector('input[type="file"]')).toBeTruthy());
  const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
  expect(input.accept).toBe("");
  const fake = new File(["<html>"], "tela.png", { type: "image/png" });
  fireEvent.change(input, { target: { files: [fake] } });
  const list = await screen.findByRole("list", { name: "Arquivos anexados" });
  expect(await within(list).findByRole("img", { name: "tela.png" })).toBeTruthy();
  finish({ name: "abc-tela.png", path: "/dados/tela.png", mime: "application/octet-stream" });
  await waitFor(() => expect(within(list).queryByRole("img")).toBeNull());
  expect(within(list).getByText("tela.png")).toBeTruthy();
  // O grande demais nem sai do app.
  const video = new File(["x"], "video.mp4", { type: "video/mp4" });
  Object.defineProperty(video, "size", { value: (10 << 20) + 1 });
  fireEvent.change(input, { target: { files: [video] } });
  expect(await screen.findByText("video.mp4 passa de 10 MB, o limite por arquivo")).toBeTruthy();
  expect(upload).toHaveBeenCalledTimes(1);
});

test("@ no campo abre os arquivos do projeto e cita o escolhido", async () => {
  const index = vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["src/main.rs", "README.md"], truncated: false });
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  const typed = await agent.act({ steps: [{ ref: "Continuar a conversa", action: "setValue", args: ["@"] }] });
  expect(typed.ok, typed.error?.message).toBe(true);
  await waitFor(() => expect(index).toHaveBeenCalledWith(project.id));
  fireEvent.click(await screen.findByRole("option", { name: "src/main.rs" }));
  await waitFor(() => expect(field().value).toBe("@src/main.rs "));
});

test("chamadas de ferramenta seguidas viram um bloco fechado e o texto do agent fica à vista", async () => {
  const work = [
    { type: "user_message", text: "ajuste o tema" },
    { type: "message", text: "Vou olhar os arquivos." },
    { type: "tool_call", id: "c1", name: "shell", input: { command: `/usr/bin/zsh -lc "rg -n tema app"` } },
    { type: "tool_result", id: "c1", output: "", is_error: true },
    { type: "tool_call", id: "c2", name: "shell", input: { command: "/usr/bin/zsh -lc 'pnpm build'" } },
    { type: "tool_result", id: "c2", output: "ok", is_error: false },
    { type: "tool_call", id: null, name: "file_change", input: [{ path: "/repo/README.md", kind: "update" }] },
    { type: "message", text: "O tema Anime já aparece no seletor." },
    { type: "result", text: "O tema Anime já aparece no seletor.", is_error: false, cost_usd: 0.1, duration_ms: 900 },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  setup(base);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  expect(await screen.findByText("Vou olhar os arquivos.")).toBeTruthy();
  // As três chamadas viram uma linha: o que fizeram, quais e quantas falharam, sem o embrulho do shell.
  const group = await screen.findByRole("button", { name: /Rodou 2 comandos, editou 1 arquivo/ });
  // O resumo já diz o que foi: os nomes das ferramentas não se repetem ao lado.
  expect(group.textContent).not.toContain("shell");
  expect(group.textContent).toContain("1 com erro");
  expect(group.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByText("rg -n tema app")).toBeNull();
  fireEvent.click(group);
  expect(await screen.findByText("rg -n tema app")).toBeTruthy();
  expect(screen.getByText("pnpm build")).toBeTruthy();
  // O arquivo do `file_change` entra no resumo único do turno, não num cartão à parte.
  const transcript = screen.getByRole("list", { name: "Conversa com o agent" });
  expect(within(transcript).getAllByRole("button", { name: /Mudou 1 arquivo/ })).toHaveLength(1);
  expect(within(transcript).queryByRole("region", { name: "Arquivos que a ferramenta mudou" })).toBeNull();
  // O erro fica discreto: uma marca na linha da chamada.
  expect(screen.getByText("rg -n tema app").closest("button")!.textContent).toContain("erro");
});

test("o fim do turno diz quanto durou e quais arquivos mudaram, com as linhas a mais e a menos", async () => {
  const work = [
    { type: "user_message", text: "troque o título" },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: "/repo/src/titulo.ts", old_string: "a", new_string: "b\nc" } },
    { type: "tool_result", id: "e1", output: "ok", is_error: false },
    { type: "tool_call", id: "e2", name: "Write", input: { file_path: "/repo/src/novo.ts", content: "x" } },
    { type: "tool_result", id: "e2", output: "", is_error: true },
    { type: "message", text: "Título trocado." },
    { type: "result", text: "Título trocado.", is_error: false, cost_usd: 0.1, duration_ms: 65_000 },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  // Só a edição que deu certo conta.
  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  const changed = await within(transcript).findByRole("button", { name: /Mudou 1 arquivo/ });
  expect(changed.textContent).toContain("+2");
  expect(changed.textContent).toContain("−1");
  expect(screen.getByText(/1\s*min/)).toBeTruthy();
  fireEvent.click(changed);
  const list = await screen.findByRole("list", { name: "Arquivos mudados" });
  // Fora da pasta da tarefa, o caminho fica inteiro.
  expect(within(list).getByText("/repo/src/titulo.ts")).toBeTruthy();
  expect(within(list).queryByText(/novo\.ts/)).toBeNull();
});

test("com Na conversa, a edição aparece numa linha recolhida que abre o diff, e a que falhou fica dentro da ferramenta", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolDiffs: "each" }));
  const work = [
    { type: "user_message", text: "troque o título" },
    { type: "tool_call", id: "r1", name: "Read", input: { file_path: "/repo/src/titulo.ts" } },
    { type: "tool_result", id: "r1", output: "a", is_error: false },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: "/repo/src/titulo.ts", old_string: "titulo antigo", new_string: "titulo novo" } },
    { type: "tool_result", id: "e1", output: "ok", is_error: false },
    { type: "tool_call", id: "e2", name: "Write", input: { file_path: "/repo/src/novo.ts", content: "falhou" } },
    { type: "tool_result", id: "e2", output: "sem permissão", is_error: true },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  const edit = await screen.findByRole("region", { name: "Editou /repo/src/titulo.ts" });
  const row = within(edit).getByRole("button", { name: /titulo\.ts/ });
  expect(row.textContent).toContain("+1 −1");
  expect(row.getAttribute("aria-expanded")).toBe("false");
  expect(edit.textContent).not.toContain("titulo novo");
  // O clique abre e fecha só o diff; o bloco das ferramentas segue fechado.
  fireEvent.click(row);
  await waitFor(() => expect(edit.textContent).toContain("titulo novo"));
  expect(row.getAttribute("aria-expanded")).toBe("true");
  expect(screen.getByRole("button", { name: /editou 2 arquivos/ }).getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(row);
  await waitFor(() => expect(edit.textContent).not.toContain("titulo novo"));
  // A escrita que falhou não aparece fora da ferramenta.
  expect(screen.queryByRole("region", { name: "Escreveu /repo/src/novo.ts" })).toBeNull();
});

test("com Na conversa, várias edições seguidas não abrem nenhum diff, e a contagem ignora a linha que serviu de âncora", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolDiffs: "each" }));
  const work = [
    { type: "user_message", text: "insira as linhas" },
    { type: "tool_call", id: "repl", name: "REPL", input: { code: "await edit(...)" } },
    ...[1, 2, 3].flatMap((n) => [
      { type: "tool_call", id: `e${n}`, name: "Edit", input: { file_path: "/repo/src/a.ts", old_string: `ancora ${n}`, new_string: `ancora ${n}\nnova ${n}` } },
      { type: "tool_result", id: `e${n}`, output: "", is_error: false },
    ]),
    { type: "tool_result", id: "repl", output: "ok", is_error: false },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  const edits = await screen.findAllByRole("region", { name: "Editou /repo/src/a.ts" });
  expect(edits).toHaveLength(3);
  const rows = edits.map((edit) => within(edit).getByRole("button", { name: /a\.ts/ }));
  expect(rows.map((row) => row.getAttribute("aria-expanded"))).toEqual(["false", "false", "false"]);
  expect(rows.map((row) => row.textContent)).toEqual(Array(3).fill(expect.stringContaining("+1 −0")));
  expect(screen.queryByText(/nova \d/)).toBeNull();

  // Um botão nativo recebe o foco, e o Enter do navegador vira um clique sem ponteiro: abre só a edição escolhida.
  expect(rows[1]!.tagName).toBe("BUTTON");
  rows[1]!.focus();
  expect(document.activeElement).toBe(rows[1]);
  fireEvent.click(document.activeElement!, { detail: 0 });
  await waitFor(() => expect(edits[1]!.textContent).toContain("nova 2"));
  expect(rows.map((row) => row.getAttribute("aria-expanded"))).toEqual(["false", "true", "false"]);
});

test("um bloco é uma linha só: abre os arquivos somados e os passos de cada script, com os comandos parecidos juntos", async () => {
  const [measure, docs] = ["msg_1", "msg_2"];
  const bench = (n: number) => [
    { type: "tool_call", id: `b${n}`, name: "Bash", input: { command: `'/repo/bin/final' --bench 400 '${n}'` }, script: measure },
    { type: "tool_result", id: `b${n}`, output: "ok", is_error: false },
  ];
  const work = [
    { type: "user_message", text: "meça e documente" },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: "/repo/src/a.ts", old_string: "um", new_string: "dois" }, script: docs },
    { type: "tool_result", id: "e1", output: "", is_error: false },
    ...bench(1), ...bench(2), ...bench(3),
    { type: "tool_call", id: "e2", name: "Edit", input: { file_path: "/repo/src/a.ts", old_string: "x", new_string: "x\ny" }, script: docs },
    { type: "tool_result", id: "e2", output: "", is_error: false },
    // Os títulos chegam depois das chamadas: a CLI os grava com atraso.
    { type: "script", id: measure, title: "Measure everything against the base" },
    { type: "script", id: docs, title: "Write the docs" },
    // O arquivo já existia: a entrada tem três linhas, mas só uma mudou.
    { type: "tool_call", id: "w1", name: "Write", input: { file_path: "/repo/AGENTS.md", content: "a\nb\nc" }, script: docs },
    { type: "tool_result", id: "w1", output: "", is_error: false, patch: { added: 1, removed: 0, diff: " a\n b\n+c" } },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: `2026-11-24T00:00:${String(i).padStart(2, "0")}Z` }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  const task: Task = { ...base, cwd: "/repo" };
  setup(task);
  renderTask(task);

  const block = await screen.findByRole("button", { name: /Editou 2 arquivos, rodou 3 comandos/ });
  expect(block.getAttribute("aria-expanded")).toBe("false");
  expect(block.textContent).toContain("+3 −1");
  expect(block.textContent).toMatch(/13\s?s/);
  expect(screen.queryByRole("region", { name: /AGENTS\.md/ })).toBeNull();

  fireEvent.click(block);
  // O primeiro é o do bloco; o outro, o resumo do turno.
  fireEvent.click((await screen.findAllByRole("button", { name: /^Mudou 2 arquivos/ }))[0]!);
  const file = await screen.findByRole("region", { name: "Editou /repo/src/a.ts" });
  expect(file.textContent).toContain("src/a.ts+2 −12 edições");
  const agents = screen.getByRole("region", { name: "Editou /repo/AGENTS.md" });
  expect(agents.textContent).toContain("+1 −0");
  fireEvent.click(within(agents).getByRole("button"));
  await waitFor(() => expect(agents.textContent).toContain("+c"));

  // Os scripts intercalados são dois passos.
  expect(screen.getByRole("button", { name: /Write the docs.*3 chamadas/ })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Measure everything against the base.*3 chamadas/ }));
  const alike = await screen.findByRole("button", { name: /^Bash.*bin\/final --bench 400 1.*×3/ });
  fireEvent.click(alike);
  await waitFor(() => expect(screen.getAllByRole("button").filter((row) => /^Bash bin\/final --bench 400 \d$/.test(row.textContent ?? ""))).toHaveLength(3));
});

test("enquanto o agent trabalha, o bloco fica numa linha com o passo, e o comando de agora na linha acima do campo", async () => {
  const script = "msg_1";
  const work = [
    { type: "user_message", text: "meça" },
    { type: "tool_call", id: "b1", name: "Bash", input: { command: "echo um" }, script },
    { type: "script", id: script, title: "Measure rain and fog" },
    { type: "tool_result", id: "b1", output: "um", is_error: false },
    { type: "thinking", text: "falta o segundo" },
    { type: "tool_call", id: "b2", name: "Bash", input: { command: "echo dois" }, script },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  const running: Task = { ...base, status: "running", finished_at: null, summary: null };
  setup(running);
  renderTask(running);

  const block = await screen.findByRole("button", { name: /Measure rain and fog\s*Rodou 2 comandos/ });
  expect(block.textContent).not.toContain("echo dois");
  expect(screen.getByText("Rodando Bash").closest("[role=status]")!.textContent).toContain("echo dois");
  expect(block.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("button", { name: /^Bash/ })).toBeNull();
});

test("com a preferência Dentro da ferramenta, a edição não ganha linha própria e o diff abre com a chamada", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolDiffs: "inside" }));
  const work = [
    { type: "user_message", text: "troque o título" },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: "/repo/src/titulo.ts", old_string: "titulo antigo", new_string: "titulo novo" } },
    { type: "tool_result", id: "e1", output: "ok", is_error: false },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  const call = await screen.findByRole("button", { name: /^Edit/ });
  expect(screen.queryByRole("region", { name: "Editou /repo/src/titulo.ts" })).toBeNull();
  fireEvent.click(call);
  const edit = await screen.findByRole("region", { name: "Editou /repo/src/titulo.ts" });
  expect(edit.textContent).toContain("titulo novo");
  // Aberta a ferramenta, o diff já está à vista, sem outra linha para abrir.
  expect(within(edit).queryByRole("button", { expanded: false })).toBeNull();
});

test("o detalhe da conversa esconde ou mostra o raciocínio e as linhas técnicas, e vale para as próximas", async () => {
  const work = [
    { type: "user_message", text: "pense" },
    { type: "session_started", session_id: "s1", model: "haiku" },
    { type: "thinking", text: "Vou conferir o teste antes." },
    { type: "message", text: "Pronto." },
    { type: "result", text: "Pronto.", is_error: false, cost_usd: 0.01, duration_ms: 900 },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue(work);
  renderTask(base);

  // Padrão: Pensamento. O raciocínio aparece; as linhas técnicas, não.
  await screen.findByRole("button", { name: /Raciocínio/ });
  expect(screen.queryByText(/sessão s1/)).toBeNull();

  const choose = async (level: string) => {
    fireEvent.click(screen.getByRole("button", { name: "Detalhe da conversa" }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: level }));
  };
  await choose("Detalhado");
  expect(await screen.findByText(/sessão s1/)).toBeTruthy();
  await choose("Normal");
  await waitFor(() => expect(screen.queryByRole("button", { name: /Raciocínio/ })).toBeNull());
  expect(screen.queryByText(/sessão s1/)).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.settings")!).transcriptLevel).toBe("normal");
});

test("no detalhe Normal, o raciocínio escondido não separa as ferramentas em volta dele", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", transcriptLevel: "normal" }));
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: "veja" },
    { type: "tool_call", id: "r1", name: "Read", input: { file_path: "a.ts" } },
    { type: "tool_result", id: "r1", output: "a", is_error: false },
    { type: "thinking", text: "Agora rodo os testes." },
    { type: "tool_call", id: "b1", name: "Bash", input: { command: "pnpm test" } },
    { type: "tool_result", id: "b1", output: "ok", is_error: false },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent));
  renderTask(base);
  expect(await screen.findByRole("button", { name: /Leu 1 arquivo, rodou 1 comando/ })).toBeTruthy();
  expect(screen.queryByText("Agora rodo os testes.")).toBeNull();
});

test("o arquivo mudado no turno abre no editor pelo resumo", async () => {
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "b", revision: "r1" } as never);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: "troque" },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: "/home/dev/projeto/src/titulo.ts", old_string: "a", new_string: "b" } },
    { type: "tool_result", id: "e1", output: "ok", is_error: false },
    { type: "message", text: "Pronto." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent));
  renderTask(base);
  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  fireEvent.click(await within(transcript).findByRole("button", { name: /Mudou 1 arquivo/ }));
  fireEvent.click(within(await within(transcript).findByRole("list", { name: "Arquivos mudados" })).getByRole("button", { name: "src/titulo.ts" }));
  await waitFor(() => expect(read).toHaveBeenCalledWith(base.id, "src/titulo.ts"));
});

test("o anel de uso abre o contexto e só os limites da conta da conversa", async () => {
  const full: Task = { ...base, context: { used: 10, window: 100 } };
  const entry = { agent: "claude_code" as const, plan: "Max", updated_at: new Date().toISOString() };
  vi.spyOn(api, "limits").mockResolvedValue([
    { ...entry, account: "outra", limits: [{ window: "five_hour", used_percent: 88, status: null, resets_at: null }] },
    { ...entry, account: null, limits: [{ window: "weekly", used_percent: 53, status: null, resets_at: null }] },
  ] as unknown as Awaited<ReturnType<typeof api.limits>>);
  vi.spyOn(api, "task").mockResolvedValue(full);
  vi.spyOn(api, "tasks").mockResolvedValue([full]);
  renderTask(full);
  fireEvent.click(await screen.findByRole("button", { name: /^Contexto: 10%/ }));
  const limits = within(await screen.findByRole("region", { name: "Limites do plano" }));
  expect(limits.getByRole("meter", { name: "Semanal" }).getAttribute("aria-valuenow")).toBe("53");
  expect(limits.queryByText("5 horas")).toBeNull();
});

test("a barra abre os comandos em grupos, com a descrição, e o escolhido vira recente", async () => {
  const command_details = [{ name: "compact", skill: false, description: "Resume a conversa" }, { name: "pdf", skill: true, description: "Lê PDFs" }];
  const listed = { type: "session_started", session_id: "s1", commands: ["compact", "pdf"], command_details, task_id: base.id, seq: 9, ts: "2026-11-24T00:00:02Z" } as unknown as TaskEvent;
  vi.spyOn(api, "events").mockResolvedValue([...events, listed]);
  renderTask(base);
  const add = await screen.findByRole("button", { name: "Adicionar à mensagem" });
  // Os comandos chegam com os eventos: a `/` só abre o menu depois deles.
  fireEvent.click(add);
  await screen.findByRole("menuitem", { name: "Comandos de barra" });
  expect(field().placeholder).toBe("Digite @ para citar ou / para comandos");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
  fireEvent.input(field(), { target: { value: "/" } });
  expect(await screen.findByText("Skills")).toBeTruthy();
  expect(screen.getByText("Lê PDFs")).toBeTruthy();
  fireEvent.click(screen.getByText("/pdf"));
  await waitFor(() => expect(field().value).toBe("/pdf "));
  fireEvent.click(add);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Comandos de barra" }));
  expect(await screen.findByText("Recentes")).toBeTruthy();
  expect(screen.getAllByText("/pdf", { selector: "span" })).toHaveLength(1);
  expect(screen.queryByText("Skills")).toBeNull();
});

test("repetir a última mensagem usa o modelo escolhido, que só sai das opções quando o envio dá certo", async () => {
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "sonnet", name: "Sonnet", description: null, provider: null, default: true, efforts: [], default_effort: null },
    { id: "opus", name: "Opus", description: null, provider: null, default: false, efforts: [], default_effort: null },
  ]);
  const failed: Task = { ...base, status: "failed", summary: "erro da API" };
  setup(failed);
  renderTask(failed);
  fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço/ }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Opus" }));
  const changed = () => screen.queryByRole("button", { name: "Modelo e esforço (alterados): Opus" });
  await waitFor(() => expect(changed()).toBeTruthy());

  const sent = vi.spyOn(api, "sendMessage").mockRejectedValueOnce(new Error("daemon ocupado")).mockResolvedValue(failed);
  const retry = () => screen.getByRole("button", { name: "Repetir a última mensagem" }) as HTMLButtonElement;
  fireEvent.click(retry());
  expect(await screen.findByText("daemon ocupado")).toBeTruthy();
  expect(sent).toHaveBeenLastCalledWith(failed.id, "liste os arquivos", { model: "opus", resend: 1 });
  expect(changed()).toBeTruthy();

  await waitFor(() => expect(retry().disabled).toBe(false));
  fireEvent.click(retry());
  await waitFor(() => expect(sent).toHaveBeenCalledTimes(2));
  expect(sent).toHaveBeenLastCalledWith(failed.id, "liste os arquivos", { model: "opus", resend: 1 });
  await waitFor(() => expect(changed()).toBeNull());
});
