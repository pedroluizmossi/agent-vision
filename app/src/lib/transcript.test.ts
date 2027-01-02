import { describe, expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import {
  createTranscript,
  eventsToMessages,
  hasOpenPermission,
  messageText,
  metadataOf,
  turnOf,
  updateTranscript,
  userHistory,
  withPartial,
} from "./transcript";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "t1",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/tmp",
  role: "revisor",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.1,
  summary: "ok",
  retry_of: null,
  turns: 1,
};

let seq = 0;
const ev = (kind: Record<string, unknown>): TaskEvent =>
  ({ task_id: "t1", seq: ++seq, ts: "2026-11-24T00:00:00Z", ...kind }) as TaskEvent;

describe("eventsToMessages", () => {
  test("agrupa turnos e liga cada ferramenta ao seu resultado pelo id", () => {
    seq = 0;
    const events = [
      ev({ type: "user_message", text: "liste os arquivos" }),
      ev({ type: "status", status: "running" }),
      ev({ type: "session_started", session_id: "s1", model: "haiku" }),
      ev({ type: "tool_call", id: "c1", name: "Bash", input: { command: "ls" } }),
      ev({ type: "tool_result", id: "c1", output: "a.txt", is_error: false }),
      ev({ type: "message", text: "Há um arquivo." }),
      ev({ type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.1, duration_ms: 900 }),
      ev({ type: "user_message", text: "e agora?" }),
      ev({ type: "message", text: "Continua um." }),
    ];
    const messages = eventsToMessages(task, events);

    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "user", "assistant"]);
    expect(messages[1].parts.map((p) => p.type)).toEqual(["tool-call", "tool-result", "text"]);
    const result = messages[1].parts[1];
    expect(result.type === "tool-result" && result.toolCallId).toBe("c1");
    expect(turnOf(messages[1])?.outcome).toEqual({ isError: false, costUsd: 0.1, durationMs: 900 });
    expect(turnOf(messages[1])?.technical).toMatchObject([
      { kind: "session", sessionId: "s1", model: "haiku" },
    ]);
    expect(turnOf(messages[3])?.outcome).toBeUndefined();
  });

  test("sem id, liga o resultado à chamada pendente mais antiga", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "x" }),
      ev({ type: "tool_call", id: null, name: "file_change", input: [] }),
      ev({ type: "tool_call", id: null, name: "Bash", input: { command: "ls" } }),
      ev({ type: "tool_result", id: null, output: "erro", is_error: true }),
    ]);
    const [, bash, result] = messages[1].parts;
    expect(bash.type === "tool-call" && result.type === "tool-result").toBe(true);
    if (bash.type === "tool-call" && result.type === "tool-result") {
      expect(result.toolCallId).toBe(bash.id);
      expect(result.state).toBe("error");
    }
  });

  test("tarefas antigas sem user_message usam o prompt como primeira mensagem", () => {
    seq = 0;
    const messages = eventsToMessages(task, [ev({ type: "message", text: "feito" })]);
    expect(messages[0]).toMatchObject({
      role: "user",
      parts: [{ type: "text", content: "liste os arquivos" }],
    });
  });

  test("erros ficam no turno, não no texto", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "x" }),
      ev({ type: "error", message: "processo terminou com 1" }),
    ]);
    expect(messages[1].parts).toEqual([]);
    expect(turnOf(messages[1])?.errors).toEqual(["processo terminou com 1"]);
  });
});

describe("createTranscript", () => {
  test("processa só os eventos novos e mantém as mensagens antigas com a mesma identidade", () => {
    seq = 0;
    const transcript = createTranscript();
    const first = [
      ev({ type: "user_message", text: "oi" }),
      ev({ type: "message", text: "olá" }),
      ev({ type: "result", text: "olá", is_error: false, cost_usd: null, duration_ms: null }),
      ev({ type: "user_message", text: "e agora?" }),
      ev({ type: "message", text: "pensando" }),
    ];
    const before = updateTranscript(transcript, task, first);
    const second = [...first, ev({ type: "message", text: "feito" })];
    const after = updateTranscript(transcript, task, second);
    expect(after).toHaveLength(4);
    // As três primeiras não mudaram; só a última resposta é um objeto novo.
    expect(after.slice(0, 3)).toEqual(before.slice(0, 3));
    after.slice(0, 3).forEach((m, i) => expect(m).toBe(before[i]));
    expect(after[3]).not.toBe(before[3]);
    expect(after[3].parts).toHaveLength(2);
    expect(before[3].parts).toHaveLength(1);
    // Um evento que não aparece na conversa não muda nenhuma mensagem antiga.
    expect(updateTranscript(transcript, task, [...second, ev({ type: "status", status: "completed" })])[0]).toBe(before[0]);
  });

  test("lista que não continua a anterior recomeça", () => {
    seq = 0;
    const transcript = createTranscript();
    updateTranscript(transcript, task, [ev({ type: "user_message", text: "a" }), ev({ type: "message", text: "b" })]);
    seq = 100;
    const other = updateTranscript(transcript, task, [ev({ type: "user_message", text: "c" })]);
    expect(other.map(messageText)).toEqual(["c"]);
  });

  test("evento já lido trocado no cache (contagens do Codex) refaz a conversa", () => {
    seq = 0;
    const transcript = createTranscript();
    const call = ev({ type: "tool_call", id: null, name: "file_change", input: { changes: [{ path: "a.rs", kind: "update" }] } });
    const events = [ev({ type: "user_message", text: "edite" }), call];
    updateTranscript(transcript, task, events);
    const counted = { ...call, input: { changes: [{ path: "a.rs", kind: "update", added: 3, removed: 1 }] } } as TaskEvent;
    const after = updateTranscript(transcript, task, events.map((e) => (e === call ? counted : e)));
    const part = after[1].parts.find((p) => p.type === "tool-call");
    expect(part && "input" in part && JSON.stringify(part.input)).toContain("\"added\":3");
  });

  test("anexos do pedido ficam nos metadados", () => {
    seq = 0;
    const attachments = [{ name: "a.png", path: "/x/a.png", mime: "image/png" }];
    const [user] = eventsToMessages(task, [ev({ type: "user_message", text: "veja", attachments })]);
    expect(metadataOf(user)?.attachments).toEqual(attachments);
  });
});

describe("withPartial", () => {
  test("põe o pedaço na última resposta, ou numa resposta nova depois do pedido", () => {
    seq = 0;
    const messages = eventsToMessages(task, [ev({ type: "user_message", text: "oi" }), ev({ type: "message", text: "olá" })]);
    const partial = { task_id: "t1", seq: 2, thinking: false, text: "e mais" };
    const withText = withPartial(messages, partial);
    expect(withText[0]).toBe(messages[0]);
    expect(metadataOf(withText[1])?.streaming).toEqual({ thinking: false, text: "e mais" });
    expect(withPartial(messages, null)).toBe(messages);
    const fresh = withPartial(messages.slice(0, 1), partial);
    expect(fresh.map((m) => m.role)).toEqual(["user", "assistant"]);
    // O id é o da resposta quando o primeiro evento dela for gravado: a mensagem continua a mesma na tela.
    seq = 0;
    const asked = eventsToMessages(task, [ev({ type: "user_message", text: "oi" })]);
    const writing = withPartial(asked, { task_id: "t1", seq: 1, thinking: false, text: "e m" });
    seq = 0;
    const answered = eventsToMessages(task, [ev({ type: "user_message", text: "oi" }), ev({ type: "message", text: "e mais" })]);
    expect(writing[1]!.id).toBe(answered[1]!.id);
  });
});

describe("userHistory", () => {
  test("pedidos do mais novo para o mais velho, sem repetir", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "a" }),
      ev({ type: "user_message", text: "b" }),
      ev({ type: "user_message", text: "a" }),
    ]);
    expect(userHistory(messages)).toEqual([{ text: "a", parts: [] }, { text: "b", parts: [] }]);
  });

  test("só o que o usuário escreveu, com o que foi junto, sem o que o agent-vision mandou", () => {
    seq = 0;
    const screen = { type: "screen", kind: "screen", label: "Início", target: "/", line: "[Tela atual: Início (/)]" };
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "manda", parts: [screen] }),
      ev({ type: "user_message", text: "Sim", origin: "user", parts: [{ type: "answer", number: 1, question: "Pode?" }] }),
      ev({ type: "user_message", text: "[agent-vision] O usuário aprovou: Delegar X.", origin: "system", parts: [{ type: "notice", kind: "approved", subject: "Delegar X" }] }),
      ev({ type: "user_message", text: "de outro agent", origin: "agent" }),
    ]);
    expect(userHistory(messages)).toEqual([{ text: "Sim", parts: [] }, { text: "manda", parts: [] }]);
  });
});

describe("sessão viva: pedidos de permissão, turno da CLI e avisos", () => {
  test("o pedido fica no turno, aberto até a decisão, que só renova a mensagem dele", () => {
    seq = 0;
    const transcript = createTranscript();
    const opened = [
      ev({ type: "user_message", text: "rode os testes" }),
      ev({ type: "tool_call", id: "c1", name: "Bash", input: { command: "npm test" } }),
      ev({ type: "permission_request", request_id: "r1", tool: "Bash", input: { command: "npm test" }, tool_use_id: "c1",
        suggestions: [{ type: "add_rules", rules: [{ tool: "Bash", content: "npm test:*" }], behavior: "allow" }] }),
    ];
    const first = transcript.update(opened);
    const [request] = metadataOf(first[1])!.permissions!;
    expect(request).toMatchObject({ requestId: "r1", tool: "Bash", toolUseId: "c1", at: 1 });
    expect(request.decision).toBeUndefined();
    expect(hasOpenPermission(first[1])).toBe(true);

    const decided = [...opened, ev({ type: "permission_decision", request_id: "r1", allow: false, by: "user", message: "use pnpm" })];
    const second = transcript.update(decided);
    expect(second[0]).toBe(first[0]);
    expect(second[1]).not.toBe(first[1]);
    expect(metadataOf(second[1])!.permissions![0].decision).toMatchObject({ allow: false, by: "user", message: "use pnpm" });
    expect(hasOpenPermission(second[1])).toBe(false);
    // O que já foi publicado não muda por baixo: a decisão entra numa lista nova.
    expect(metadataOf(first[1])!.permissions![0].decision).toBeUndefined();
    // Uma segunda decisão para o mesmo pedido não muda nada: vale a primeira.
    const third = transcript.update([...decided, ev({ type: "permission_decision", request_id: "r1", allow: true, by: "timeout" })]);
    expect(metadataOf(third[1])!.permissions![0].decision?.by).toBe("user");
  });

  test("o turno aberto pela CLI vira uma resposta nova com o aviso, e o aviso do daemon fica onde chegou", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "suba o servidor" }),
      ev({ type: "notice", text: "este turno rodou sem sessão viva" }),
      ev({ type: "message", text: "subi em segundo plano" }),
      ev({ type: "cli_turn", summary: "o servidor parou" }),
      ev({ type: "message", text: "o servidor caiu" }),
    ]);
    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "assistant"]);
    expect(metadataOf(messages[1])?.notices).toEqual([expect.objectContaining({ text: "este turno rodou sem sessão viva", at: 0 })]);
    expect(metadataOf(messages[2])?.cliTurn).toEqual({ summary: "o servidor parou" });
    expect(messages.map((m) => metadataOf(m)?.turn?.number)).toEqual([undefined, 1, 2]);
    expect(userHistory(messages)).toEqual([{ text: "suba o servidor", parts: [] }]);
  });
});

describe("entrega de subtarefas", () => {
  test("abre uma resposta nova e não vira mensagem do usuário", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "delegue" }),
      ev({ type: "message", text: "delegado" }),
      ev({ type: "delivery", items: [{ delivery: "d1", child: "c1", status: "review", summary: "feito" }, { delivery: "d2", child: "c2", status: null, summary: null }] }),
      ev({ type: "message", text: "recebi" }),
    ]);
    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "assistant"]);
    expect(metadataOf(messages[2])?.deliveries).toHaveLength(2);
    expect(messages.map((m) => metadataOf(m)?.turn?.number)).toEqual([undefined, 1, 2]);
    expect(messageText(messages[2])).toBe("recebi");
    expect(userHistory(messages)).toEqual([{ text: "delegue", parts: [] }]);
  });

  test("o achado que chega no meio do trabalho vai com quem o mandou", () => {
    seq = 0;
    const notes = [{ note: "n1", child: "c1", text: "divide por zero", urgent: true, severity: "high" as const }];
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "delegue" }), ev({ type: "message", text: "seguindo" }),
      ev({ type: "delivery", items: [], notes }), ev({ type: "message", text: "corrigindo" }),
    ]);
    expect(metadataOf(messages[2])).toMatchObject({ deliveries: [], deliveryNotes: notes });
    expect(messageText(messages[2])).toBe("corrigindo");
  });

  test("a mensagem de quem delegou diz de quem veio", () => {
    seq = 0;
    const messages = eventsToMessages(task, [ev({ type: "user_message", text: "faça" }), ev({ type: "user_message", text: "use a 8080", from: "p1" })]);
    expect(messages.map((m) => metadataOf(m)?.from)).toEqual([undefined, "p1"]);
  });
});

describe("voltar a uma mensagem", () => {
  const event = (seq: number, kind: object) => ({ task_id: "t1", seq, ts: `2026-11-24T00:00:${String(seq).padStart(2, "0")}Z`, ...kind }) as TaskEvent;

  test("a primeira que a CLI recebeu não é ponto de volta, mesmo depois de um pedido cancelado na espera", () => {
    const transcript = createTranscript();
    const messages = transcript.update([
      // Cancelado antes de a CLI abrir: fica no log, sem `message_id`, e a CLI nunca o viu.
      event(1, { type: "user_message", text: "primeira" }), event(2, { type: "error", message: "a CLI não abriu" }),
      event(3, { type: "status", status: "failed" }),
      event(4, { type: "user_message", text: "segunda", message_id: "b" }), event(5, { type: "status", status: "running" }),
      event(6, { type: "message", text: "ok" }), event(7, { type: "status", status: "completed" }),
      event(8, { type: "user_message", text: "terceira", message_id: "c" }), event(9, { type: "status", status: "running" }),
    ]);
    const asked = messages.filter((m) => m.role === "user");
    expect(asked.map((m) => [messageText(m), metadataOf(m)?.rewindTo])).toEqual([
      ["primeira", undefined], ["segunda", undefined], ["terceira", 8],
    ]);
  });
  const said = [
    event(1, { type: "user_message", text: "um", message_id: "a" }), event(2, { type: "message", text: "ok um" }),
    event(3, { type: "user_message", text: "dois", message_id: "b" }), event(4, { type: "message", text: "ok dois" }),
  ];

  test("o que saiu do contexto sai da tela, e a lista já publicada não muda", () => {
    const transcript = createTranscript();
    const before = transcript.update(said);
    expect(before.map((m) => metadataOf(m)?.rewindTo)).toEqual([undefined, undefined, 3, undefined]);
    const after = transcript.update([...said, event(5, { type: "rewound", to: 3 })]);
    expect(after.map(messageText)).toEqual(["um", "ok um"]);
    expect(metadataOf(after[1])?.rewound).toEqual({ files: 0 });
    expect(before).toHaveLength(4);
    expect(after[0]).toBe(before[0]);
    const next = transcript.update([...said, event(5, { type: "rewound", to: 3 }), event(6, { type: "user_message", text: "três", message_id: "c" }), event(7, { type: "message", text: "ok três" })]);
    expect(next.map(messageText)).toEqual(["um", "ok um", "três", "ok três"]);
    expect(eventsToMessages(task, [...said, event(5, { type: "rewound", to: 3 })]).map(messageText)).toEqual(["um", "ok um"]);
  });
});

test("a mensagem do assistente guarda quem a escreveu e não volta pelo ↑ do campo", () => {
  const author = { kind: "assistant", task: "chat", name: "Assistente", approved: true };
  const messages = eventsToMessages(task, [ev({ type: "user_message", text: "liste" }), ev({ type: "message", text: "Pronto." }), ev({ type: "user_message", text: "mescle", author })]);
  expect(messages.filter((m) => m.role === "user").map((m) => metadataOf(m)?.author?.name)).toEqual([undefined, "Assistente"]);
  expect(userHistory(messages)).toEqual([{ text: "liste", parts: [] }]);
});
