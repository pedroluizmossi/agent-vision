import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Autonomy, type Project } from "@/api";
import i18n from "@/lib/i18n";
import { ProjectTerminalDelegation } from "@/components/ProjectTerminalDelegation";

const agent = createAgent();
const project: Project = { id: "p1", name: "app", path: "/p", created_at: "2026-11-24T00:00:00Z" };

afterEach(() => vi.restoreAllMocks());

async function setup() {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ProjectTerminalDelegation project={project} /></QueryClientProvider>);
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Permissão máxima" })).toHaveProperty("disabled", false));
}

const choose = async (value: string) => {
  const result = await agent.act({ steps: [{ ref: "Permissão máxima", action: "setValue", args: [value] }] });
  expect(result.ok, result.error?.message).toBe(true);
};

test("mostra o padrão do daemon (total, com aviso), desliga e liga de novo", async () => {
  vi.spyOn(api, "terminalDelegation").mockResolvedValue({ p1: "full" });
  const set = vi.spyOn(api, "setTerminalDelegation").mockImplementation(async (_, autonomy): Promise<Record<string, Autonomy | null>> => ({ p1: autonomy }));
  await setup();
  expect(screen.getByRole("combobox", { name: "Permissão máxima" }).textContent).toContain("Total");
  expect(screen.getByText(/sem sandbox nem aprovações/)).toBeTruthy();
  await choose("off");
  expect(set).toHaveBeenLastCalledWith("p1", null);
  await waitFor(() => expect(screen.queryByText(/sem sandbox nem aprovações/)).toBeNull());
  expect(screen.getByRole("combobox", { name: "Permissão máxima" }).textContent).toContain("Desligada");
  await choose("edit");
  expect(set).toHaveBeenLastCalledWith("p1", "edit");
});

test("erro ao gravar aparece e o valor não muda", async () => {
  vi.spyOn(api, "terminalDelegation").mockResolvedValue({ p1: "edit" });
  vi.spyOn(api, "setTerminalDelegation").mockRejectedValue(new Error("sem permissão"));
  await setup();
  // O valor não pega, e quem usa a tela pelo agent fica sabendo.
  expect((await agent.act({ steps: [{ ref: "Permissão máxima", action: "setValue", args: ["full"] }] })).ok).toBe(false);
  expect((await screen.findByRole("alert")).textContent).toContain("sem permissão");
  expect(screen.getByRole("combobox", { name: "Permissão máxima" }).textContent).toContain("Pode editar");
});
