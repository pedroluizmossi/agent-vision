import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "@ui-sdk/react/toast";
import { runAction } from "@/lib/actions";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, ApiError, type AgentInfo, type Task, type TaskEvent } from "@/api";
import type { MessageOrigin, MessagePart, MessageReference } from "@/bindings/core";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// O que vai além do texto e quem pediu, na conversa e de volta ao campo.
const project = { id: "p1", name: "pedidos", path: "/projetos/pedidos", created_at: "2026-11-24T00:00:00Z" };
const chat: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "claude_code", prompt: "um", cwd: "/dados/assistant",
  role: null, model: null, autonomy: "full", status: "completed", chat: true, created_at: "2026-11-24T00:00:00Z",
  started_at: null, finished_at: null, exit_code: 0, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 2,
};
const other: Task = { ...chat, id: "bbbbbbbb-2222-3333-4444-555555555555", agent: "codex", prompt: "arrume o site", cwd: project.path, status: "running", chat: false };
const GONE = "cccccccc-2222-3333-4444-555555555555";
const at = (seq: number, kind: object) => ({ task_id: chat.id, seq, ts: `2026-11-24T00:00:${String(seq).padStart(2, "0")}Z`, ...kind }) as TaskEvent;
const said = (seq: number, origin: MessageOrigin | undefined, text: string, ...parts: MessagePart[]) => at(seq, { type: "user_message", text, parts, origin, message_id: `m${seq}` });
const user = (seq: number, text: string, ...parts: MessagePart[]) => said(seq, "user", text, ...parts);
const view = (kind: "task" | "project" | "screen", label: string, target: string): MessagePart => ({ type: "screen", kind, label, target, line: `[Tela atual: ${label}, ${target}]` });
const seen = view("task", "arrume o site", other.id);
const live = view("screen", "Ao vivo", "/live");
const issue: MessageReference = {
  target: { kind: "work_item", provider: "github", id: "319" }, kind: "item", label: "#319 Separar os serviços", url: "https://github.com/a/b/issues/319", source: "GitHub",
  text: "Item 319 de GitHub: Separar os serviços\nEstado: open\n\nDescrição:\n## Problema\n\nA lista mistura os projetos.",
};
const cited: MessagePart = { type: "reference", ...issue };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(events: TaskEvent[], task: Task = chat, path = `/chat/${chat.id}`) {
  const agent: AgentInfo = { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/usr/bin/claude", available: true, features: ["rewind_conversation"] };
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    const found = [task, other].find((t) => t.id === id);
    if (!found) throw new ApiError("não existe", 404);
    return found;
  });
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([agent]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

const field = () => screen.getAllByRole<HTMLTextAreaElement>("textbox").find((box) => box.closest(".av-message-box"))!;

test("a tela atual sai do balão e vira um link embaixo dele", async () => {
  const router = setup([user(1, "um"), user(2, "manda pra frente", seen), user(3, "e este?", view("project", "pedidos", "p1")), user(4, "e aqui?", live)]);
  const bubble = await screen.findByText("manda pra frente");
  expect(bubble.className).toContain("av-user-bubble");
  const link = await screen.findByRole("link", { name: "Em: arrume o site" });
  expect(link.getAttribute("href")).toContain(`/tasks/${other.id}`);
  expect(link.title).toBe("Abrir a conversa: arrume o site");
  expect((await screen.findByRole("link", { name: "Em: pedidos" })).getAttribute("href")).toContain("/projects/p1");
  expect(screen.queryByText(/Tela atual:/)).toBeNull();
  fireEvent.click(screen.getByRole("link", { name: "Em: Ao vivo" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/live"));
});

test("a issue citada é um cartão fechado, com copiar, abrir, citar de novo e como está agora", async () => {
  setup([user(1, "faz a issue", { ...cited, shortened: 9000 } as MessagePart)], { ...chat, cwd: project.path });
  const copy = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copy } });
  const resolve = vi.spyOn(api, "resolveContext").mockResolvedValue({ items: [issue] });
  expect((await screen.findByText("faz a issue", { selector: ".av-user-bubble" })).textContent).toBe("faz a issue");
  const sent = within(screen.getByRole("list", { name: "Foi com a mensagem" }));
  expect(sent.queryByText(/A lista mistura/)).toBeNull();
  fireEvent.click(sent.getByRole("button", { name: /#319 Separar os serviços.*encurtada/ }));
  expect(await sent.findByRole("heading", { name: "Problema" })).toBeTruthy();
  expect(sent.getByText(/só o começo deste texto, que tem 9\.000 caracteres/)).toBeTruthy();
  expect(sent.getByRole("button", { name: "Abrir no serviço" })).toBeTruthy();
  fireEvent.click(sent.getByRole("button", { name: "Copiar" }));
  await waitFor(() => expect(copy).toHaveBeenCalledWith(issue.text));

  fireEvent.click(sent.getByRole("button", { name: "Ver como está agora" }));
  expect(await sent.findByText("Nada mudou desde o envio")).toBeTruthy();
  expect(resolve).toHaveBeenCalledWith("p1", [issue.target], { taskId: chat.id, lang: undefined });
  fireEvent.click(sent.getByRole("button", { name: "Ver como está agora" }));
  resolve.mockResolvedValue({ items: [{ ...issue, text: "Item 319\nEstado: closed" }] });
  fireEvent.click(sent.getByRole("button", { name: "Ver como está agora" }));
  expect(await sent.findByText("Mudou desde o envio. Agora está assim:")).toBeTruthy();
  expect(sent.getByText(/Estado: closed/)).toBeTruthy();

  fireEvent.click(sent.getByRole("button", { name: "Citar de novo" }));
  expect(await screen.findByRole("button", { name: "Ver prévia de #319 Separar os serviços" })).toBeTruthy();
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  fireEvent.input(field(), { target: { value: "e agora?" } });
  fireEvent.submit(field().closest("form")!);
  // Vai o conteúdo daquela vez, sem a marca de encurtada.
  await waitFor(() => expect(send.mock.calls[0]?.slice(1, 2)).toEqual(["e agora?"]));
  expect(send.mock.calls[0]![2]).toMatchObject({ parts: [cited] });
  expect(JSON.stringify(send.mock.calls[0]![2])).not.toContain("shortened");
});

test("plugin, contexto e o que não tem onde abrir usam o mesmo cartão", async () => {
  setup([user(1, "veja", { type: "plugin", plugin: "todo", name: "My TODO", title: "Comprar pão", text: "feito: não", fields: [{ label: "Prazo", value: "hoje" }] } as MessagePart, { type: "context", title: "Arquivo aberto", text: "src/a.ts" })]);
  const sent = within(await screen.findByRole("list", { name: "Foi com a mensagem" }));
  fireEvent.click(sent.getByRole("button", { name: /Comprar pão/ }));
  expect(await sent.findByText("Prazo")).toBeTruthy();
  expect(sent.getByText("feito: não")).toBeTruthy();
  expect(sent.getByRole("button", { name: "Copiar" })).toBeTruthy();
  expect(sent.queryByRole("button", { name: "Ver como está agora" })).toBeNull();
  fireEvent.click(sent.getByRole("button", { name: "Arquivo aberto" }));
  fireEvent.click((await sent.findAllByRole("button", { name: "Citar de novo" }))[1]!);
  expect(await screen.findByRole("button", { name: "Ver prévia de Arquivo aberto" })).toBeTruthy();
});

test("o pedido de uma subtarefa aparece como do agent que a delegou, com o começo e o resto a um clique", async () => {
  const prompt = `Revise o PR.\n${"Leia o diff inteiro. ".repeat(60)}`;
  setup([said(1, "agent", prompt), user(2, "falta muito?")], { ...chat, prompt, parent_id: other.id });
  const asked = within(await screen.findByRole("group", { name: "Mensagem de Codex" }));
  expect(asked.getByRole("link", { name: "Codex" }).getAttribute("href")).toContain(`/tasks/${other.id}`);
  expect(asked.getByText(/delegou esta tarefa/)).toBeTruthy();
  const more = asked.getByRole("button", { name: "Ver tudo" });
  expect(more.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(more);
  expect(asked.getByRole("button", { name: "Ver menos" }).getAttribute("aria-expanded")).toBe("true");
  // O que o usuário escreveu depois continua dele.
  expect(screen.getByText("falta muito?").className).toContain("av-user-bubble");
});

test("o pedido de um passo de workflow fica fechado, com os dados à parte", async () => {
  const prompt = 'Corrija só este bug:\n\n<data>{"id":"bug-01","titulo":"O webhook erra"}</data>';
  setup([said(1, "workflow", prompt)], { ...chat, prompt, meta: { "workflow-run.id": "r1", "workflow-run.name": "Caçar bugs", "workflow-run.step": "corrigir" } });
  const row = await screen.findByRole("button", { name: "Passo do workflow · Caçar bugs · corrigir" });
  expect(screen.queryByText(/Corrija só este bug/, { selector: "p" })).toBeNull();
  fireEvent.click(row);
  expect(await screen.findByText("Corrija só este bug:", { selector: "p" })).toBeTruthy();
  expect(screen.queryByText(/bug-01/, { selector: "pre" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Dados" }));
  expect((await screen.findByText(/bug-01/, { selector: "pre" })).textContent).toContain('"titulo": "O webhook erra"');
  expect(screen.getByRole("link", { name: "Abrir a execução" }).getAttribute("href")).toContain("run=r1");
});

test("a retomada, as regras do planejamento e a conversa de um bot saem do balão", async () => {
  setup([
    user(1, "melhore a tela", { type: "plan", profile: "Rápido", text: "Use worktree isolada." }),
    said(2, "system", "A execução anterior foi interrompida (o orquestrador reiniciou). Continue de onde parou.", { type: "notice", kind: "resumed", subject: "A execução anterior foi interrompida" }),
    user(3, "faz a revisão", { type: "conversation", text: "**Usuário:** oi, bot" }),
  ]);
  expect((await screen.findByText("melhore a tela", { selector: ".av-user-bubble" })).textContent).toBe("melhore a tela");
  expect(screen.getByRole("button", { name: "Planejar com agents · Rápido" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Retomada · A execução anterior foi interrompida" })).toBeTruthy();
  expect(screen.getByText("faz a revisão", { selector: ".av-user-bubble" }).textContent).toBe("faz a revisão");
  expect(screen.queryByText(/oi, bot/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Contexto da conversa" }));
  expect(await screen.findByText(/oi, bot/)).toBeTruthy();
});

test("o que não existe mais fica só com o nome, e um texto parecido fica como está", async () => {
  const typed = "[Tela atual: conversa “arrume o site”, id 1]";
  setup([user(1, "manda", view("task", "apagada", GONE)), user(2, "e isto?", view("project", "velho", "p9")), user(3, "e aqui?", view("screen", "Antiga", "/antiga")), user(4, typed)]);
  for (const name of ["Em: apagada", "Em: velho", "Em: Antiga"]) expect(await screen.findByText(name)).toBeTruthy();
  await waitFor(() => expect(api.task).toHaveBeenCalledWith(GONE));
  expect(screen.queryByRole("link", { name: /^Em: / })).toBeNull();
  expect(screen.getByText(typed).className).toContain("av-user-bubble");
});

test("automação, plugin e agent-vision não parecem do usuário, e a origem ausente aparece como sempre", async () => {
  setup([
    said(1, "automation", "rode a limpeza"), at(2, { type: "user_message", text: "faça o resumo", origin: "plugin", plugin: "todo", message_id: "m2" }),
    said(3, "system", "confira a entrega"), said(4, undefined, "de quem é?"), said(5, "other", "de uma versão nova"),
  ]);
  for (const name of ["Automação · rode a limpeza", "todo · faça o resumo", "agent-vision · confira a entrega"]) expect(await screen.findByRole("button", { name })).toBeTruthy();
  for (const text of ["de quem é?", "de uma versão nova"]) expect(screen.getByText(text).className).toContain("av-user-bubble");
  expect(document.querySelectorAll(".av-user-bubble")).toHaveLength(2);
  expect(screen.queryByText("Não se sabe")).toBeNull();
});

test("a resposta mostra a pergunta como citação, e copiar leva só a resposta", async () => {
  setup([user(1, "Sim, como na proposta", { type: "answer", number: 4, question: 'Uso "a" (ou b)?\nDiga já' }, seen)]);
  const copy = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copy } });
  const quote = await screen.findByText(/Uso "a" \(ou b\)\?/);
  expect(quote.tagName).toBe("BLOCKQUOTE");
  const bubble = quote.parentElement!;
  expect(bubble.textContent).toBe('Uso "a" (ou b)?\nDiga jáSim, como na proposta');
  expect(await screen.findByRole("link", { name: "Em: arrume o site" })).toBeTruthy();
  fireEvent.contextMenu(bubble);
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Copiar/ }));
  await waitFor(() => expect(copy).toHaveBeenCalledWith("Sim, como na proposta"));
});

test("o fim de um pedido leva à tarefa e mostra campos, não JSON", async () => {
  const note = (seq: number, kind: "approved" | "approved_failed" | "denied", subject: string, text: string) => said(seq, "system", text, { type: "notice", kind, subject });
  const done = (seq: number, id: string, extra: object = {}) => {
    const subject = `Delegar ${id.slice(0, 1)}`;
    return note(seq, "approved", subject, `[agent-vision] O usuário aprovou: ${subject}.\n\nResultado:\n${JSON.stringify({ id, status: "queued", ...extra })}`);
  };
  setup([
    done(1, other.id, { project: "pedidos", agent: "Codex", returns: "o resultado chega sozinho" }),
    done(2, GONE),
    note(3, "approved_failed", "Mesclar", "[agent-vision] O usuário aprovou, mas a execução falhou: Mesclar.\n\nErro: há conflito em a.rs"),
    note(4, "denied", "Apagar", "[agent-vision] O usuário recusou: Apagar. Não tente de novo sem ele pedir."),
    note(5, "approved", "Rodar", "[agent-vision] O usuário aprovou: Rodar.\n\nResultado:\npronto {"),
  ]);
  const link = await screen.findByRole("link", { name: "Abrir tarefa" });
  expect(link.getAttribute("href")).toContain(`/tasks/${other.id}`);
  // Fora do botão que abre a linha: os dois se alcançam pelo teclado.
  expect(link.closest("button")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Aprovado · Delegar b" }));
  const detail = (await screen.findByText("Projeto", { selector: "dt" })).closest("dl")!;
  expect(detail.textContent).toBe("ProjetopedidosAgentCodexEstadoRodando");
  fireEvent.click(screen.getByRole("button", { name: "Aprovado · Delegar c" }));
  expect(await screen.findByText("Na fila", { selector: "dl *" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Aprovado, mas falhou · Mesclar" }));
  expect(await screen.findByText("há conflito em a.rs")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Recusado · Apagar" }));
  expect(await screen.findByText("Apagar", { selector: "p" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Aprovado · Rodar" }));
  expect(await screen.findByText("pronto {")).toBeTruthy();
  expect(screen.queryByText(/"id"|returns|chega sozinho|Não tente de novo/)).toBeNull();
});

const numbered = (n: number): MessagePart => ({ type: "reference", kind: "pull", label: `#${n} Item`, text: `PR ${n}`, target: { kind: "pull", number: n } });
const chip = (name: string) => screen.queryByRole("button", { name: `Ver prévia de ${name}` });

test("voltar a uma mensagem põe o texto e os chips no campo, e o reenvio leva o conteúdo guardado", async () => {
  setup([user(1, "um"), at(2, { type: "message", text: "feito" }), user(3, "dois", cited, seen)]);
  vi.spyOn(api, "rewindPreview").mockResolvedValue({ text: "dois", files: null, files_error: null });
  vi.spyOn(api, "rewindTask").mockResolvedValue({ text: "dois", parts: [cited, seen] });
  const resolve = vi.spyOn(api, "resolveContext");
  const send = vi.spyOn(api, "sendMessage").mockRejectedValueOnce(new Error("sem rede")).mockResolvedValue(chat);
  fireEvent.click((await screen.findAllByRole("button", { name: "Voltar para antes desta mensagem" })).at(-1)!);
  const confirm = await screen.findByRole<HTMLButtonElement>("button", { name: "Voltar" });
  await waitFor(() => expect(confirm.disabled).toBe(false));
  fireEvent.click(confirm);
  await waitFor(() => expect(field().value).toBe("dois"));
  fireEvent.input(field(), { target: { value: "dois, mas melhor" } });
  // O envio que falha devolve o texto e os chips.
  for (let i = 1; i <= 2; i++) {
    await waitFor(() => expect(field().value).toBe("dois, mas melhor"));
    await waitFor(() => expect(chip("#319 Separar os serviços")).toBeTruthy());
    expect(chip("Em: arrume o site")).toBeTruthy();
    fireEvent.submit(field().closest("form")!);
    await waitFor(() => expect(send).toHaveBeenCalledTimes(i));
    expect(send.mock.calls[i - 1]![1]).toBe("dois, mas melhor");
    expect(send.mock.calls[i - 1]![2]).toMatchObject({ parts: [cited, seen] });
  }
  expect(resolve).not.toHaveBeenCalled();
  await waitFor(() => expect(chip("#319 Separar os serviços")).toBeNull());
});

test("no chip que voltou, Atualizar troca o conteúdo e avisa; o X tira", async () => {
  const running: Task = { ...chat, cwd: project.path, status: "running", queue: [{ id: "q1", text: "veja isto", parts: [cited, seen], origin: "user", created_at: chat.created_at }] };
  setup([user(1, "um")], running);
  vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...running, queue: [] });
  const resolve = vi.spyOn(api, "resolveContext").mockResolvedValue({ items: [issue] });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(running);
  fireEvent.click(await screen.findByRole("button", { name: "Editar (volta para a caixa)" }));
  await waitFor(() => expect(chip("#319 Separar os serviços")).toBeTruthy());
  fireEvent.click(chip("#319 Separar os serviços")!);
  const update = await screen.findByRole("button", { name: "Atualizar" });
  fireEvent.click(update);
  expect(await screen.findByText("Nada mudou desde o envio")).toBeTruthy();
  const closed = { ...issue, text: "Item 319\nEstado: closed" };
  resolve.mockResolvedValue({ items: [closed] });
  fireEvent.click(screen.getByRole("button", { name: "Atualizar" }));
  expect(await screen.findByText("Mudou: a mensagem leva agora o conteúdo atual")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Remover Em: arrume o site" }));
  await waitFor(() => expect(chip("Em: arrume o site")).toBeNull());
  fireEvent.submit(field().closest("form")!);
  await waitFor(() => expect(send.mock.calls[0]?.[2]).toMatchObject({ parts: [{ type: "reference", ...closed }] }));
});

test("a fila mostra o que o usuário escreveu, e editar traz as partes de volta", async () => {
  const queue: NonNullable<Task["queue"]> = [
    { id: "q1", text: "veja isto", parts: [seen], origin: "user", created_at: chat.created_at },
    { id: "q2", text: "Sim", parts: [{ type: "answer", number: 1, question: "Pode?" }], origin: "user", created_at: chat.created_at },
    { id: "q3", text: "[agent-vision] O usuário recusou: Apagar.", parts: [{ type: "notice", kind: "denied", subject: "Apagar" }], origin: "system", created_at: chat.created_at },
  ];
  const running: Task = { ...chat, status: "running", queue };
  setup([user(1, "um")], running);
  vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...running, queue: queue.slice(1) });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(running);
  const strip = within(await screen.findByRole("region", { name: /esperando para sair/ }));
  expect(strip.getByText("veja isto").title).toBe("veja isto");
  expect(strip.getByText("Sim")).toBeTruthy();
  expect(strip.getByText(/Apagar/).textContent).not.toContain("[agent-vision]");
  fireEvent.click(strip.getAllByRole("button", { name: "Editar (volta para a caixa)" })[0]!);
  await waitFor(() => expect(field().value).toBe("veja isto"));
  fireEvent.submit(field().closest("form")!);
  await waitFor(() => expect(send.mock.calls[0]?.slice(1)).toMatchObject(["veja isto", { parts: [seen] }]));
});

test("o ↑ traz a última mensagem com os chips, e o pedido seguinte troca os dela pelos dele", async () => {
  setup([user(1, "um", seen, numbered(0), { type: "answer", number: 1, question: "Pode?" }), at(2, { type: "message", text: "feito" }), user(3, "dois", cited)]);
  await screen.findByText("dois", { selector: ".av-user-bubble" });
  fireEvent.keyDown(field(), { key: "ArrowUp" });
  await waitFor(() => expect(field().value).toBe("dois"));
  expect(chip("#319 Separar os serviços")).toBeTruthy();
  field().setSelectionRange(0, 0);
  fireEvent.keyDown(field(), { key: "ArrowUp" });
  await waitFor(() => expect(field().value).toBe("um"));
  expect(chip("#319 Separar os serviços")).toBeNull();
  // A tela de agora é que vale.
  expect(chip("Em: arrume o site")).toBeNull();
  expect(chip("#0 Item")).toBeTruthy();
});

test.each([["ainda está na conversa", false], ["saiu com uma volta", true]])("no painel, a tela que %s", async (_, undone) => {
  localStorage.setItem("av.help.chat", JSON.stringify(chat.id));
  const now = { ...live, line: "[Tela atual: Ao vivo (/live)]" } as MessagePart;
  setup([user(1, "um"), user(2, "dois", now), ...(undone ? [at(3, { type: "rewound", to: 2, files: [] })] : [])], chat, "/live");
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar ao assistente" }));
  const panel = await screen.findByRole("region", { name: "Assistente" });
  await within(panel).findByText("um");
  const box = within(panel).getAllByRole("textbox").find((el) => el.closest(".av-message-box"))!;
  fireEvent.input(box, { target: { value: "três" } });
  fireEvent.submit(box.closest("form")!);
  // A mesma tela não se repete; a que o agent esqueceu vai de novo.
  await waitFor(() => expect(send.mock.calls[0]?.[1]).toBe("três"));
  expect(send.mock.calls[0]![2]?.parts).toEqual(undone ? [now] : undefined);
});

test("o que volta além do limite fica no campo, e o envio espera tirar o que sobra", async () => {
  const queue: NonNullable<Task["queue"]> = [
    { id: "q1", text: "a", parts: [0, 1, 2, 3].map(numbered), origin: "user", created_at: chat.created_at },
    { id: "q2", text: "b", parts: [4, 5, 6].map(numbered), origin: "user", created_at: chat.created_at },
  ];
  const running: Task = { ...chat, status: "running", queue };
  setup([user(1, "um")], running);
  vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...running, queue: [] });
  vi.spyOn(api, "cancel").mockResolvedValue();
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(running);
  fireEvent.click(await screen.findByRole("button", { name: "Parar" }));
  await waitFor(() => expect(screen.getAllByRole("button", { name: /^Ver prévia de #/ })).toHaveLength(7));
  expect(screen.getByText("Tire 2 referências para enviar: uma mensagem leva até 5")).toBeTruthy();
  fireEvent.submit(field().closest("form")!);
  fireEvent.click(screen.getByRole("button", { name: "Remover #0 Item" }));
  expect(await screen.findByText("Tire 1 referência para enviar: uma mensagem leva até 5")).toBeTruthy();
  expect(send).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Remover #1 Item" }));
  await waitFor(() => expect(screen.queryByText(/para enviar: uma mensagem leva/)).toBeNull());
  fireEvent.submit(field().closest("form")!);
  await waitFor(() => expect(send.mock.calls[0]?.[2]?.parts).toEqual([2, 3, 4, 5, 6].map(numbered)));
});

test("citar de novo com o campo cheio avisa que não coube, sem dizer que pôs", async () => {
  const success = vi.spyOn(toast, "success"), error = vi.spyOn(toast, "error");
  setup([user(1, "veja", ...[0, 1, 2, 3, 4, 5].map(numbered))]);
  const sent = within(await screen.findByRole("list", { name: "Foi com a mensagem" }));
  for (const row of sent.getAllByRole("button", { name: /^#/ })) fireEvent.click(row);
  await waitFor(() => expect(sent.getAllByRole("button", { name: "Citar de novo" })).toHaveLength(6));
  for (const button of sent.getAllByRole("button", { name: "Citar de novo" })) fireEvent.click(button);
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não coube: o campo está no limite. Tire um item e tente de novo."));
  expect(success).toHaveBeenCalledTimes(5);
  expect(chip("#4 Item")).toBeTruthy();
  expect(chip("#5 Item")).toBeNull();
});

test("a parte que esta versão não conhece é um cartão discreto, sem ações", async () => {
  setup([user(1, "", { type: "unknown" })]);
  const sent = within(await screen.findByRole("list", { name: "Foi com a mensagem" }));
  expect(sent.getByText("Conteúdo que esta versão não conhece")).toBeTruthy();
  expect(sent.queryByRole("button")).toBeNull();
});

test("na fila, o que acompanha a mensagem desce antes de espremer o texto", async () => {
  const item = { id: "q1", text: "confira o relatório", parts: [cited, { type: "commands", results: [{ command: "ls", cwd: "/p", status: "succeeded", exit_code: 0, output: "", truncated: false }] }] as MessagePart[], origin: "user" as const, effort: "high", created_at: chat.created_at };
  setup([user(1, "um")], { ...chat, status: "running", queue: [item] });
  const strip = within(await screen.findByRole("region", { name: /esperando para sair/ }));
  const text = strip.getByText("confira o relatório");
  // O jsdom não mede: vale a largura mínima do texto e a quebra da linha em volta dele.
  expect(text.className).toContain("min-w-[min(100%,12rem)]");
  expect(text.parentElement!.className).toContain("flex-wrap");
  expect(text.closest("li")!.className).toContain("flex-wrap");
  for (const extra of ["+ 1 item", "com o resultado de 1 comando"]) expect(strip.getByText(extra).parentElement).toBe(text.parentElement);
});

test("continuar numa tarefa nova e tentar do zero levam só o que serve fora da conversa; editar e reenviar leva tudo", async () => {
  const failed: Task = { ...chat, chat: false, cwd: project.path, status: "failed", failure: "context", summary: "parou", parts: [cited, seen], prompt: "arrume" };
  for (const [button, failure, whole] of [["Nova tarefa com resumo", "context", false], ["Editar e reenviar", "timeout", true]] as const) {
    setup([user(1, "arrume", cited, seen)], { ...failed, failure }, `/tasks/${failed.id}`);
    fireEvent.click((await screen.findAllByRole("button", { name: button }))[0]!);
    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByRole("button", { name: "Ver prévia de #319 Separar os serviços" })).toBeTruthy();
    expect(!!dialog.queryByRole("button", { name: "Ver prévia de Em: arrume o site" })).toBe(whole);
    cleanup();
  }
  setup([user(1, "arrume", cited, seen)], { ...failed, status: "completed" }, `/tasks/${failed.id}`);
  await screen.findByText("arrume", { selector: ".av-user-bubble" });
  await waitFor(() => expect(runAction("task.continue", { kind: "task", task: { ...failed, status: "completed" } }, "button")).not.toBe(false));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByRole("button", { name: "Ver prévia de #319 Separar os serviços" })).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Ver prévia de Em: arrume o site" })).toBeNull();
});
