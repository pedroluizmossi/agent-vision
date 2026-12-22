import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Autonomy, type Project } from "@/api";
import i18n from "@/lib/i18n";
import { ProjectTerminalDelegation } from "@/components/ProjectTerminalDelegation";

const project: Project = { id: "p1", name: "app", path: "/p", created_at: "2026-11-24T00:00:00Z" };

afterEach(() => vi.restoreAllMocks());

async function setup() {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ProjectTerminalDelegation project={project} /></QueryClientProvider>);
  return screen.findByRole("switch", { name: "Deixar os terminais delegarem" });
}

const press = (toggle: HTMLElement) => fireEvent.click(toggle);

test("mostra o padrão do daemon (ligada), desliga e liga de novo em total", async () => {
  vi.spyOn(api, "terminalDelegation").mockResolvedValue({ p1: "full" });
  const set = vi.spyOn(api, "setTerminalDelegation").mockImplementation(async (_, autonomy): Promise<Record<string, Autonomy | null>> => ({ p1: autonomy }));
  const toggle = await setup();
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  press(toggle);
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", null));
  await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("false"));
  press(toggle);
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", "full"));
});

test("o limite antigo de só leitura aparece com a saída", async () => {
  vi.spyOn(api, "terminalDelegation").mockResolvedValue({ p1: "read_only" });
  const toggle = await setup();
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText(/limitado a tarefas de somente leitura/)).toBeTruthy();
});

test("erro ao gravar aparece e o valor não muda", async () => {
  vi.spyOn(api, "terminalDelegation").mockResolvedValue({ p1: "full" });
  vi.spyOn(api, "setTerminalDelegation").mockRejectedValue(new Error("sem permissão"));
  const toggle = await setup();
  press(toggle);
  expect((await screen.findByRole("alert")).textContent).toContain("sem permissão");
  expect(toggle.getAttribute("aria-checked")).toBe("true");
});
