import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Service, type TaskService } from "@/api";
import { ChatServers } from "@/components/ChatServers";
import "@/lib/app-actions";
import i18n from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";

const service: Service = {
  id: "s1", project_id: "p1", name: "Front", command: "pnpm dev", cwd: "app", env: { PORT: "{port:1420}" },
  created_at: "2026-12-14T00:00:00Z", updated_at: "2026-12-14T00:00:00Z",
  status: "ready", exit_code: null, pid: 10, port: 1420, started_at: "2026-12-14T10:00:00Z", started_by: null,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

async function show(worktreeOpen: boolean) {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, detailRemember: false }}>
        <ChatServers projectId="p1" taskId="t1" worktreeOpen={worktreeOpen} />
      </UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: /^Servidores(?! MCP)/ }));
}

test("tarefa isolada sobe a própria versão do serviço ao lado da do projeto", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service]);
  const stopped: TaskService = { ...service, status: "stopped", pid: null, port: null, started_at: null, task_id: "t1" };
  const running: TaskService = { ...stopped, status: "running", pid: 20, port: 41873, started_at: "2026-12-14T11:00:00Z" };
  // Depois de subir, a lista é relida e já traz a porta que o daemon deu.
  const list = vi.spyOn(api, "taskServices").mockResolvedValueOnce([stopped]).mockResolvedValue([running]);
  const run = vi.spyOn(api, "runTaskService").mockResolvedValue(running);
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  await show(true);

  const mine = within(await screen.findByRole("list", { name: "Serviços na worktree da tarefa" }));
  expect(screen.getByText("Versão desta tarefa")).toBeTruthy();
  // A do projeto continua na lista de baixo, com a porta do cadastro.
  const project = within(screen.getByRole("list", { name: "Serviços do projeto" }));
  expect(project.getByRole("button", { name: "Abrir http://localhost:1420 no navegador" })).toBeTruthy();
  expect(mine.queryByRole("button", { name: /Abrir http/ })).toBeNull();

  fireEvent.click(mine.getByRole("button", { name: "Rodar Front" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("t1", "s1", "start"));
  expect(await mine.findByRole("button", { name: "Abrir http://localhost:41873 no navegador" })).toBeTruthy();
  expect(list).toHaveBeenCalledWith("t1");
  open.mockRestore();
});

test("sem worktree aberta, só os serviços do projeto aparecem", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service]);
  const list = vi.spyOn(api, "taskServices").mockResolvedValue([]);
  await show(false);
  expect(await screen.findByRole("list", { name: "Serviços do projeto" })).toBeTruthy();
  expect(screen.queryByText("Versão desta tarefa")).toBeNull();
  expect(list).not.toHaveBeenCalled();
});
