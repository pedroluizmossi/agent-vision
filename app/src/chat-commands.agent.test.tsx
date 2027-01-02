import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { useState } from "react";
import { api, type ChatCommand, type TaskEvent, type WorkflowRunDetail } from "@/api";
import { useSlashCommands } from "@/components/SlashCommandPicker";
import { Transcript } from "@/components/Transcript";
import { ReviewChecks } from "@/components/ReviewChecks";
import { commandTitle, menuCommand } from "@/lib/chat-commands";
import { queryClient } from "@/lib/daemon/cache";
import i18n from "@/lib/i18n";
import { groupCommands } from "@/lib/slash-commands";
import { createTranscript } from "@/lib/transcript";
import { runRequest } from "@/lib/workflows";

beforeEach(async () => void (await i18n.changeLanguage("pt-BR")));

afterEach(() => {
  queryClient.clear();
  localStorage.clear();
  vi.restoreAllMocks();
});

function show(ui: React.ReactNode) {
  const root = createRootRoute();
  const home = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const workflows = createRoute({ getParentRoute: () => root, path: "/workflows", component: () => null });
  const router = createRouter({ routeTree: root.addChildren([home, workflows]), history: createMemoryHistory() });
  return render(<QueryClientProvider client={queryClient}><RouterProvider router={router as never} /></QueryClientProvider>);
}

const command = (over: Partial<ChatCommand>): ChatCommand =>
  ({ name: "av:fix", title: "Corrigir", text: "optional", source: { kind: "app" }, access: "full", ...over });

test("os comandos do agent-vision têm um grupo próprio no menu, com o problema no lugar da descrição", async () => {
  vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(() => {});
  const ours = [
    command({}),
    command({ name: "jira:sync", title: "Sincronizar", description: "Traz os itens", source: { kind: "plugin", id: "jira", label: "Jira" } }),
    command({ name: "av:quebrado", title: "X", problem: "o workflow x tem erros", source: { kind: "workflow", name: "x" } }),
  ].map(menuCommand);
  const groups = groupCommands([...ours, { name: "compact", skill: false }, { name: "pdf", skill: true }], [], "");
  expect([groups.own.length, groups.commands.map((c) => c.name), groups.skills.map((c) => c.name)]).toEqual([3, ["compact"], ["pdf"]]);

  function Field() {
    const [text, setText] = useState("");
    const slash = useSlashCommands("codex", ours, text, setText, undefined, document.body);
    return <><button type="button" onClick={slash.show}>Comandos</button><output>{text}</output>{slash.picker}</>;
  }
  render(<Field />);
  fireEvent.click(screen.getByRole("button", { name: "Comandos" }));
  expect(await screen.findByText("agent-vision")).toBeTruthy();
  expect(screen.getByText(/Corrigir: reproduz o erro/)).toBeTruthy();
  expect(screen.getByText("Sincronizar: Traz os itens")).toBeTruthy();
  expect(screen.getByText("o workflow x tem erros")).toBeTruthy();
  fireEvent.click(screen.getByText("/av:fix"));
  await waitFor(() => expect(screen.getByRole("status", { hidden: true }).textContent).toBe("/av:fix "));
});

const at = "2027-01-01T12:00:00Z";
const event = (seq: number, kind: object) => ({ task_id: "t", seq, ts: at, ...kind }) as TaskEvent;

test("o comando aparece depois da última mensagem, com a execução ao vivo e a resposta do plugin", async () => {
  const detail = {
    run: { id: "r1", workflow: "av-fix", title: "Corrigir", status: "waiting_human", waiting_since: at, error: null },
    steps: [{ step: "corrigir", status: "succeeded" }, { step: "conferir", status: "running" }, { step: "conferir[0]", status: "running" }],
  } as unknown as WorkflowRunDetail;
  vi.spyOn(api, "workflowRun").mockResolvedValue(detail);
  const events = [
    event(1, { type: "user_message", text: "arruma a tela" }),
    event(2, { type: "message", text: "pronto" }),
    event(3, { type: "chat_command", command: "av:fix", text: "o login", title: "Corrigir", run: "r1" }),
    event(4, { type: "chat_command", command: "jira:sync", title: "Sincronizar", output: "**3** itens" }),
    event(5, { type: "user_message", text: "e agora" }),
  ];
  const messages = createTranscript().update(events as never);
  expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "user"]);
  expect(messages[1]!.metadata?.commandRuns?.map((line) => line.command)).toEqual(["av:fix", "jira:sync"]);

  show(<Transcript messages={messages} running={false} />);
  const fix = await screen.findByRole("region", { name: "Comando /av:fix" });
  expect(within(fix).getByText("o login")).toBeTruthy();
  expect(await within(fix).findByText("1 de 2 passos")).toBeTruthy();
  expect(within(fix).getByRole("link", { name: "Responder" }).getAttribute("href")).toContain("r1");
  // O texto de um plugin não é formatado como o do agent.
  expect(within(screen.getByRole("region", { name: "Comando /jira:sync" })).getByText("**3** itens")).toBeTruthy();
});

test("o título de um comando do app sai no idioma do app, e o de um workflow do usuário fica como ele escreveu", async () => {
  await i18n.changeLanguage("en");
  expect([commandTitle("av:fix", "Corrigir"), commandTitle("av:fix", "O meu")]).toEqual(["Fix", "O meu"]);
});

test("o fim da conversa que o comando leva não passa pelo pedido na lateral", () => {
  expect(runRequest({ conversa: "<data>\nUsuário: oi\n</data>", erro: " o login\nmais" })).toBe("o login");
  expect(runRequest({ conversa: "<data>\nUsuário: oi\n</data>", erro: "" })).toBeUndefined();
});

test("as conferências só são pedidas com um plugin que as faça", async () => {
  const ask = vi.spyOn(api, "reviewChecks").mockImplementation(async (_id, refresh) => [
    { provider: "regras", label: "Regras", summary: refresh ? "de novo" : "1 regra", findings: [{ severity: "high", problem: "segredo no código", file: "a.rs", line: 3, fix: null }] },
    { provider: "x", label: "Outro", findings: [], error: "fora do ar" },
  ]);
  const providers = vi.spyOn(api, "providers").mockResolvedValue([]);
  const first = show(<ReviewChecks taskId="t" enabled />);
  await waitFor(() => expect(providers).toHaveBeenCalled());
  expect(ask).not.toHaveBeenCalled();
  first.unmount();
  queryClient.clear();

  providers.mockResolvedValue([{ id: "regras", enabled: true, capabilities: ["review_checks"] }] as never);
  show(<ReviewChecks taskId="t" enabled />);
  expect(await screen.findByText("segredo no código")).toBeTruthy();
  expect(screen.getByText("a.rs:3")).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toBe("fora do ar");
  fireEvent.click(screen.getByRole("button", { name: "Conferir de novo" }));
  expect(await screen.findByText(/de novo/, { selector: "span" })).toBeTruthy();
  expect(ask).toHaveBeenLastCalledWith("t", true);
});
