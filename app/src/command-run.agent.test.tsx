import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi, type MockInstance } from "vitest";
import { ToastRegion } from "@ui-sdk/react/toast";
import { api, type TaskCommand, type TerminalInfo } from "@/api";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { Transcript } from "@/components/Transcript";
import { panel, usePanel } from "@/lib/bottom-panel";
import { refreshTaskCommands } from "@/lib/command-results";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const task = "conversa";
const terminal: TerminalInfo = { id: "t1", agent: null, cwd: "/p", session_id: null, exit_code: null, task_id: null };
type Events = Parameters<ReturnType<typeof createTranscript>["update"]>[0];
const answer = { seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text: "Rode:\n\n```bash\necho oi\n```" };

let list: MockInstance<typeof api.taskCommands>;
let run: MockInstance<typeof api.runInTerminal>;
let client: QueryClient;
/** O nome que o app deu ao bloco no último clique. */
const block = () => run.mock.lastCall![0].report!.block;
const command = (change: Partial<TaskCommand> = {}): TaskCommand => ({
  id: "c1", terminal_id: "t1", command: "echo oi\n", cwd: "/p", state: "done", exit_code: 0, output: "", truncated: false, told: false, auto: true,
  sent: false, held: false, stopped: false, block: run.mock.lastCall ? block() : null, elapsed_ms: 40, sends_in_ms: 2_400, needs: null, ...change,
});

function Panel() {
  const { open, tabs } = usePanel();
  return <output aria-label="painel">{`${open ? "aberto" : "fechado"} ${tabs.length}`}</output>;
}
const panelState = () => screen.getByLabelText("painel").textContent;
const strip = () => document.querySelector<HTMLElement>("[data-command-result]");

function show(events: unknown[] = [answer], settings = {}) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <UserSettingsContext value={{ ...DEFAULT_SETTINGS, ...settings }}>
        <textarea aria-label="mensagem" />
        <Transcript messages={createTranscript().update(events as Events)} running={false} runDir="/p" taskId={task} />
        <Panel />
        <ToastRegion />
      </UserSettingsContext>
    </QueryClientProvider>,
  );
}

/** Executa e mostra o que o daemon passa a dizer, como quando o barramento avisa. */
async function execute(...states: Partial<TaskCommand>[]) {
  fireEvent.click(await screen.findByRole("button", { name: "Executar" }));
  await waitFor(() => expect(run).toHaveBeenCalled());
  for (const state of states) await update(state);
}
async function update(state: Partial<TaskCommand>) {
  list.mockResolvedValue([command(state)]);
  await act(async () => {
    await refreshTaskCommands(client, task);
    // O Query avisa as telas na volta seguinte.
    await new Promise((resolve) => setTimeout(resolve, 10));
  });
}

beforeEach(async () => {
  vi.restoreAllMocks();
  localStorage.clear();
  panel.reload();
  await i18n.changeLanguage("pt-BR");
  list = vi.spyOn(api, "taskCommands").mockResolvedValue([]);
  run = vi.spyOn(api, "runInTerminal").mockClear().mockResolvedValue(terminal);
  vi.spyOn(api, "terminals").mockResolvedValue([terminal]);
});

test("o resultado aparece embaixo do comando, sem abrir o painel nem tirar o cursor da mensagem", async () => {
  show();
  const field = screen.getByLabelText("mensagem");
  field.focus();
  expect(strip()).toBeNull();
  const button = await screen.findByRole("button", { name: "Executar" });
  expect(fireEvent.mouseDown(button)).toBe(false);
  await execute({});
  expect(strip()!.textContent).toBe("Sem saída40 msvai ao agent em 3 sNão enviar");
  expect(panelState()).toBe("fechado 0");
  expect(document.activeElement).toBe(field);
  // Abrir é um pedido.
  fireEvent.click(within(strip()!).getByRole("button", { name: "Mostrar no terminal" }));
  await waitFor(() => expect(panelState()).toBe("aberto 1"));
});

test("mostra a saída ao vivo, e um comando rápido não pisca como rodando", async () => {
  show();
  await execute({ state: "running", exit_code: null, elapsed_ms: 5, sends_in_ms: null });
  expect(strip()).toBeNull();
  await update({ state: "running", exit_code: null, elapsed_ms: 80, output: "um", sends_in_ms: null });
  expect(strip()!.textContent).toContain("Rodando");
  await update({ state: "running", exit_code: null, elapsed_ms: 2_300, output: "um\ndois", sends_in_ms: null });
  expect(screen.getByLabelText("Saída do comando").textContent).toBe("um\ndois");
  expect(strip()!.textContent).toContain("2,3 s");
  await update({ exit_code: 101, output: "um\ndois\nerro" });
  expect(within(strip()!).getByRole("status").textContent).toBe("Falhou com código 101");
  // Sem saída nenhuma, o que demora também aparece.
  await update({ id: "c2", state: "running", exit_code: null, elapsed_ms: 5, sends_in_ms: null });
  expect(within(strip()!).getByRole("status").textContent).toBe("Falhou com código 101");
  await waitFor(() => expect(within(strip()!).getByRole("status").textContent).toBe("Rodando"));
});

test("parar, não enviar e enviar vão ao daemon, e a faixa diz o que vale", async () => {
  const stop = vi.spyOn(api, "stopTaskCommand").mockResolvedValue();
  const send = vi.spyOn(api, "sendTaskCommand").mockResolvedValue();
  show();
  await execute({ state: "running", exit_code: null, output: "servindo", sends_in_ms: null });
  fireEvent.click(screen.getByRole("button", { name: "Parar o comando" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith(task, "c1"));
  await update({ exit_code: 130, stopped: true, held: true, auto: false, output: "servindo", sends_in_ms: null });
  expect(strip()!.textContent).toBe("servindoInterrompido40 msnão enviadoEnviar ao agent");
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(task, "c1", true));
  await update({});
  fireEvent.click(screen.getByRole("button", { name: "Não enviar" }));
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(task, "c1", false));
  await update({ sent: true, sends_in_ms: null });
  expect(strip()!.textContent).toBe("Sem saída40 msenviado ao agent");
  await update({ auto: false, sends_in_ms: null });
  expect(strip()!.textContent).toContain("vai com a sua próxima mensagem");
});

test("o terminal abre sozinho para uma senha, some no fim e devolve o cursor", async () => {
  show();
  const field = screen.getByLabelText("mensagem");
  field.focus();
  await execute({ state: "running", exit_code: null, needs: "password", sends_in_ms: null });
  expect(strip()!.textContent).toContain("Esperando sua senha no terminal");
  expect(panelState()).toBe("aberto 1");
  await update({ state: "running", exit_code: null, output: "indo", sends_in_ms: null });
  expect(panelState()).toBe("aberto 1");
  await update({ output: "indo" });
  await waitFor(() => expect(panelState()).toBe("fechado 1"));
  expect(document.activeElement).toBe(field);
});

test("o painel que já estava aberto continua, e outra janela não abre o terminal", async () => {
  const first = show();
  act(() => panel.openTerminal("outro"));
  await execute({ state: "running", exit_code: null, needs: "screen", sends_in_ms: null });
  expect(panelState()).toBe("aberto 2");
  await update({});
  expect(panelState()).toBe("aberto 2");
  first.unmount();
  localStorage.clear();
  act(() => panel.reload());
  // O mesmo comando, noutra resposta: este bloco não foi executado aqui.
  list.mockResolvedValue([command({ state: "running", exit_code: null, needs: "password", block: null })]);
  show([{ ...answer, seq: 7 }]);
  await screen.findByRole("button", { name: "Executar" });
  await act(async () => {});
  expect(panelState()).toBe("fechado 0");
});

test("com a preferência, todo comando mostra o terminal", async () => {
  show([answer], { openTerminalOnRun: true });
  await execute({});
  await waitFor(() => expect(panelState()).toBe("aberto 1"));
  expect(strip()!.textContent).toContain("Sem saída");
});

test("sem o daemon lembrar, vale o que o agent recebeu na conversa", async () => {
  const told = [{ command: "echo oi\n", cwd: "/p", status: "failed", exit_code: 2, output: "quebrou", truncated: false }];
  const text = `<command-results>\nIntrodução.\n${JSON.stringify(told)}\n</command-results>`;
  show([answer, { seq: 2, ts: "2026-12-01T00:01:00Z", type: "user_message", text }]);
  await screen.findByRole("button", { name: "Executar" });
  expect(strip()!.textContent).toBe("quebroufalhou com código 2enviado ao agent");
  // Outro bloco executou o mesmo comando, e o daemon ainda o guarda: o resultado é dele.
  list.mockResolvedValue([{ ...told[0]!, ...command({ block: null }) } as TaskCommand]);
  await act(() => refreshTaskCommands(client, task));
  await waitFor(() => expect(strip()).toBeNull());
});

test("o agent repetiu o comando: o resultado fica no bloco que foi executado", async () => {
  const told = [{ command: "echo oi\n", cwd: "/p", status: "succeeded", exit_code: 0, output: "oi", truncated: false }];
  const sent = { seq: 3, ts: "2026-12-01T00:01:00Z", type: "user_message", text: `<command-results>\nIntrodução.\n${JSON.stringify(told)}\n</command-results>` };
  show([answer, { seq: 2, ts: answer.ts, type: "user_message", text: "de novo?" }, { ...answer, seq: 2.5 }, sent]);
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Executar" })).toHaveLength(2));
  const [first, second] = [...document.querySelectorAll('[data-streamdown="code-block"]')];
  expect(first!.querySelector("[data-command-result]")).toBeNull();
  expect(second!.querySelector("[data-command-result]")).not.toBeNull();
});

test("um terminal que já fechou avisa em vez de abrir uma aba vazia", async () => {
  show();
  await execute({});
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  fireEvent.click(screen.getByRole("button", { name: "Mostrar no terminal" }));
  expect(await screen.findByText(/Este terminal já fechou/)).toBeTruthy();
  expect(panelState()).toBe("fechado 0");
});
