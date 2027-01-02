import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentKind, type CompactionSetting, type Task } from "@/api";
import { ContextMeter } from "@/components/DetailSections";
import { CompactionLine } from "@/components/settings/CompactionLine";
import * as actions from "@/lib/actions";
import i18n from "@/lib/i18n";

const row = (agent: AgentKind, rest: Partial<CompactionSetting> = {}): CompactionSetting =>
  ({ agent, tokens: null, inherited: [], min: 100_000, max: 10_000_000, ...rest });
const claude = { inherited: [{ tokens: 600_000, model: "claude-opus-5-5", account: "claude", source: "/home/u/.claude/settings.json" }] };

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

const show = (...agents: AgentKind[]) => render(
  <QueryClientProvider client={new QueryClient()}>{agents.map((agent) => <CompactionLine key={agent} agent={agent} />)}</QueryClientProvider>,
);
async function pick(cli: string, option: RegExp) {
  fireEvent.click(screen.getByRole("combobox", { name: `Limite de compactação do ${cli}` }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

test("cada CLI herda por padrão e mostra o que está em uso e de onde veio", async () => {
  vi.spyOn(api, "compaction").mockResolvedValue([row("claude_code", claude), row("codex"), row("omp", { inherited: [{ percent: 70, source: "config.yml" }] })]);
  show("claude_code", "codex", "omp");
  const used = within(await screen.findByRole("list", { name: "Em uso no Claude Code" }));
  expect(used.getByText("600 mil tokens")).toBeTruthy();
  expect(used.getByText("claude-opus-5-5")).toBeTruthy();
  expect(used.getByRole("listitem").title).toBe("/home/u/.claude/settings.json");
  expect(screen.queryByRole("list", { name: "Em uso no Codex" })).toBeNull();
  expect(screen.getByText("70% da janela")).toBeTruthy();
  expect(screen.getByRole("combobox", { name: "Limite de compactação do Codex" }).textContent).toContain("Herdar da CLI");
});

test("com mais de uma conta, cada limite diz de qual é", async () => {
  const work = { ...claude.inherited[0]!, tokens: 300_000, account: "claude-work", source: "/home/u/.claude-work/settings.json" };
  vi.spyOn(api, "compaction").mockResolvedValue([row("claude_code", { inherited: [...claude.inherited, work] })]);
  show("claude_code");
  expect(await screen.findByText("claude-opus-5-5 · claude")).toBeTruthy();
  expect(screen.getByText("claude-opus-5-5 · claude-work")).toBeTruthy();
});

test("escolher grava na hora, avisa o que substitui, e herdar desfaz", async () => {
  vi.spyOn(api, "compaction").mockResolvedValue([row("claude_code", claude)]);
  const save = vi.spyOn(api, "setCompaction").mockImplementation(async (agent, tokens) => [row(agent, { ...claude, tokens })]);
  show("claude_code");
  await screen.findByRole("list", { name: "Em uso no Claude Code" });
  await pick("Claude Code", /^300\smil tokens$/);
  await waitFor(() => expect(save).toHaveBeenCalledWith("claude_code", 300_000));
  expect(await screen.findByText(/no lugar dos limites por modelo/)).toBeTruthy();
  await pick("Claude Code", /^Herdar da CLI$/);
  await waitFor(() => expect(save).toHaveBeenLastCalledWith("claude_code", null));
  expect(await screen.findByRole("list", { name: "Em uso no Claude Code" })).toBeTruthy();
});

test("a recusa do daemon aparece e o valor fica como estava", async () => {
  vi.spyOn(api, "compaction").mockResolvedValue([row("codex")]);
  vi.spyOn(api, "setCompaction").mockRejectedValue(new Error("fora da faixa"));
  show("codex");
  await screen.findByRole("combobox", { name: "Limite de compactação do Codex" });
  await pick("Codex", /^200\smil tokens$/);
  expect((await screen.findByRole("alert")).textContent).toBe("fora da faixa");
  expect(screen.getByRole("combobox", { name: "Limite de compactação do Codex" }).textContent).toContain("Herdar da CLI");
});

test("o medidor conta até o limite, diz a origem e leva à configuração", () => {
  const open = vi.spyOn(actions, "runAction").mockReturnValue(true as never);
  const task = (context: Task["context"]) => ({ agent: "claude_code" as const, context });
  const view = render(<ContextMeter task={task({ used: 300_000, window: 1_000_000, limit: { tokens: 600_000, inherited: true } })} />);
  expect(screen.getByRole("meter").getAttribute("aria-valuenow")).toBe("50");
  expect(screen.getByText("Compacta em 600 mil").title).toMatch(/^Compacta em 600\smil · herdado do Claude Code$/);
  fireEvent.click(screen.getByRole("button", { name: "Mudar" }));
  expect(open).toHaveBeenCalledWith("app.settings", { field: "compaction", agent: "claude_code", solo: true });

  view.rerender(<ContextMeter task={task({ used: 300_000, window: 1_000_000, limit: { tokens: 400_000, inherited: false } })} />);
  expect(screen.getByText("Compacta em 400 mil").title).toMatch(/^Compacta em 400\smil · definido no agent-vision$/);
  // O padrão da CLI não é conhecido: vale a janela.
  view.rerender(<ContextMeter task={task({ used: 300_000, window: 1_000_000 })} />);
  expect(screen.getByRole("meter").getAttribute("aria-valuenow")).toBe("30");
  expect(screen.getByText("Porcentagem da janela de contexto do modelo.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Mudar" })).toBeNull();
});

test("perto do limite e quase cheio, o medidor avisa por escrito, com o corte no número que ele mostra", () => {
  const show = (used: number, limit = true, settings?: object) => {
    if (settings) localStorage.setItem("av.settings", JSON.stringify(settings));
    const context = { used, window: 1_000, ...(limit && { limit: { tokens: 1_000, inherited: true } }) };
    const view = render(<ContextMeter task={{ agent: "claude_code", context }} />);
    const text = view.container.textContent!;
    view.unmount();
    return text;
  };
  expect(show(794)).not.toContain("limite.");
  expect(show(795)).toContain("Perto do limite. O Claude Code compacta sozinho quando chegar lá.");
  expect(show(950)).toContain("Quase cheio. O Claude Code deve compactar já na próxima resposta.");
  expect(show(950, false)).toContain("Quase cheio. Resta pouco da janela do modelo.");
});
