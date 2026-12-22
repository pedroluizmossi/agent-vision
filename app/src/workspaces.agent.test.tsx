import i18n from "@/lib/i18n";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project, type Workspace } from "@/api";
import { WorkspacePicker, WorkspaceSource } from "@/components/WorkspacePicker";
import { effectiveProject, inScope, setProjectScope, useProjectScope } from "@/lib/workspaces";

const project: Project = { id: "front", name: "Front", path: "/front", created_at: "2026-12-14T00:00:00Z" };
const space: Workspace = {
  id: "loja", name: "Loja", projects: [project.id], primary_for: [project.id], revision: 1,
  instructions: "", connections: [], skills: [], shared_folders: false, paused: false, defaults: { isolated: true },
};

afterEach(() => {
  vi.restoreAllMocks();
  setProjectScope("all");
});

function setup(list: Workspace[]) {
  vi.spyOn(api, "workspaces").mockImplementation(async () => [...list]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "skills").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  function Scope() {
    return <output>{useProjectScope()}</output>;
  }
  render(<QueryClientProvider client={client}><WorkspacePicker /><WorkspaceSource project={project} /><Scope /></QueryClientProvider>);
}

test("criar, filtrar e excluir o espaço preserva o projeto", async () => {
  const list: Workspace[] = [];
  await i18n.changeLanguage("pt-BR");
  setup(list);
  const save = vi.spyOn(api, "saveWorkspace").mockImplementation(async () => {
    list.push(space);
    return space;
  });
  const remove = vi.spyOn(api, "deleteWorkspace").mockImplementation(async () => { list.pop(); });
  fireEvent.click(screen.getByRole("button", { name: /Espaço de trabalho · Todos/ }));
  const agent = createAgent();
  const result = await agent.act({ steps: [{ ref: "Criar espaço de trabalho", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  fireEvent.input(await screen.findByRole("textbox", { name: "Nome do espaço" }), { target: { value: "Loja" } });
  fireEvent.click(await screen.findByRole("checkbox", { name: /Front/ }));
  fireEvent.input(screen.getByRole("searchbox"), { target: { value: "api" } });
  expect(screen.queryByRole("checkbox", { name: /Front/ })).toBeNull();
  expect(screen.getByText("Selecionados: 1")).toBeTruthy();
  fireEvent.click(screen.getByRole("tab", { name: "Padrões" }));
  fireEvent.change(screen.getByLabelText("Instruções compartilhadas"), { target: { value: "Use português" } });
  fireEvent.click(screen.getByRole("tab", { name: "Projetos" }));
  fireEvent.click(screen.getByRole("button", { name: "Salvar espaço" }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("workspace:loja"));
  expect(save.mock.calls[0][0]).toMatchObject({ name: "Loja", projects: ["front"], instructions: "Use português" });
  fireEvent.click(await screen.findByRole("button", { name: "Espaço de trabalho · Loja" }));
  fireEvent.click(await screen.findByRole("button", { name: "Editar espaço de trabalho" }));
  fireEvent.click(await screen.findByRole("button", { name: "Excluir espaço" }));
  expect(remove).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Confirmar exclusão" }));
  await waitFor(() => expect(remove.mock.calls[0][0]).toBe("loja"));
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("all"));
});

test("o mesmo projeto aparece em dois espaços e só herda de um, preservando false local", () => {
  const list = [space, { ...space, id: "admin", primary_for: [], defaults: { isolated: false } }];
  expect(inScope("front", "workspace:loja", list)).toBe(true);
  expect(inScope("front", "workspace:admin", list)).toBe(true);
  expect(inScope("front", "unassigned", list)).toBe(false);
  expect(inScope(undefined, "unassigned", list)).toBe(false);
  expect(inScope(undefined, "none", list)).toBe(true);
  expect(inScope("front", "workspace:removido", list)).toBe(false);
  expect(effectiveProject(project, list).defaults?.isolated).toBe(true);
  expect(effectiveProject({ ...project, defaults: { isolated: false } }, list).defaults?.isolated).toBe(false);
});

test("dividir as pastas vem desligado, avisa o efeito e vai no salvar", async () => {
  await i18n.changeLanguage("pt-BR");
  setup([space]);
  const save = vi.spyOn(api, "saveWorkspace").mockResolvedValue({ ...space, shared_folders: true });
  setProjectScope("workspace:loja");
  fireEvent.click(await screen.findByRole("button", { name: "Espaço de trabalho · Loja" }));
  fireEvent.click(await screen.findByRole("button", { name: "Editar espaço de trabalho" }));
  const option = await screen.findByRole("checkbox", { name: "Agents leem e editam todos os projetos do espaço" });
  expect(option.getAttribute("aria-checked") ?? String((option as HTMLInputElement).checked)).toBe("false");
  expect(screen.getByText(/não entra na worktree nem na revisão/)).toBeTruthy();
  fireEvent.click(option);
  fireEvent.click(screen.getByRole("button", { name: "Salvar espaço" }));
  await waitFor(() => expect(save.mock.calls[0][0]).toMatchObject({ shared_folders: true }));
});

test("a busca de espaços filtra por nome e troca o recorte", async () => {
  await i18n.changeLanguage("pt-BR");
  setup([space]);
  fireEvent.click(screen.getByRole("button", { name: /Espaço de trabalho · Todos/ }));
  const search = await screen.findByRole("searchbox", { name: "Buscar espaço de trabalho" });
  fireEvent.change(search, { target: { value: "LOJ" } });
  expect(screen.queryByRole("button", { name: "Todos os projetos" })).toBeNull();
  fireEvent.click(await screen.findByRole("button", { name: "Loja 1" }));
  expect(screen.getByRole("status").textContent).toBe("workspace:loja");
  expect(screen.getByRole("button", { name: "Espaço de trabalho · Loja" })).toBeTruthy();
});
