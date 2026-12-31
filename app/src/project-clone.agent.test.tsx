import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Job, type Project } from "@/api";
import { AddProjectForm } from "@/components/AddProjectDialog";
import { ProjectStep } from "@/components/setup/ProjectStep";
import { PROJECT_ACTIONS } from "@/lib/actions/projects";
import { upsertJob } from "@/lib/jobs";
import { pullDetail } from "@/lib/project-clone";
import i18n from "@/lib/i18n";

const plain: Project = { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-12-01T00:00:00Z" };
const cloned: Project = { ...plain, origin: { url: "https://github.com/acme/app", recent: false, fetched_at: "2026-12-01T00:00:00Z" } };
const job = (over: Partial<Job> = {}): Job => ({
  id: "j1", kind: "projects.clone", target: "/dados/projects/app", subject: "app", status: "running",
  started_at: new Date().toISOString(), cancellable: true, cancel_requested: false, ...over,
} as Job);

let qc: QueryClient;
beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ projects_dir: "/dados/projects" } as Awaited<ReturnType<typeof api.system>>);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

/** Como o daemon: o job que a rota devolve já está na lista. */
const startClone = () => vi.spyOn(api, "cloneProject").mockImplementation(async () => {
  vi.mocked(api.jobs).mockResolvedValue([job()]);
  return job();
});

const show = (node: React.ReactNode) => render(<QueryClientProvider client={qc}>{node}</QueryClientProvider>);

test("clona pelo endereço, mostra o andamento e entrega o projeto", async () => {
  const clone = startClone();
  vi.spyOn(api, "projects").mockResolvedValue([cloned]);
  const onAdded = vi.fn();
  show(<AddProjectForm onAdded={onAdded} />);
  fireEvent.click(screen.getByRole("radio", { name: "Git" }));
  expect(await screen.findByPlaceholderText("/dados/projects")).toBeTruthy();
  fireEvent.input(screen.getByLabelText("Endereço do repositório"), { target: { value: "https://github.com/acme/app" } });
  fireEvent.click(screen.getByRole("checkbox", { name: /Só o histórico recente/ }));
  fireEvent.click(screen.getByRole("button", { name: "Clonar" }));
  expect((await screen.findByRole("status")).textContent).toContain("Clonando");
  expect(clone).toHaveBeenCalledWith({ url: "https://github.com/acme/app", name: "", branch: "", into: "", recent: true });
  expect(onAdded).not.toHaveBeenCalled();
  upsertJob(qc, job({ status: "done", result: { project_id: "p1", path: cloned.path } }));
  await waitFor(() => expect(onAdded).toHaveBeenCalledWith(cloned));
});

test("a falha do clone fica no formulário, pronta para tentar de novo", async () => {
  startClone();
  show(<AddProjectForm />);
  fireEvent.click(screen.getByRole("radio", { name: "Git" }));
  fireEvent.input(screen.getByLabelText("Endereço do repositório"), { target: { value: "https://github.com/acme/nada" } });
  fireEvent.click(screen.getByRole("button", { name: "Clonar" }));
  await screen.findByRole("status");
  upsertJob(qc, job({ status: "failed", error: "repositório não encontrado" }));
  expect(await screen.findByText(/repositório não encontrado/)).toBeTruthy();
  expect((screen.getByRole("button", { name: "Clonar" }) as HTMLButtonElement).disabled).toBe(false);
});

test("buscar do remoto só aparece no que foi clonado", () => {
  const fetch = PROJECT_ACTIONS.find((action) => action.id === "project.fetch")!;
  const visible = (project: Project) => fetch.visible!({ payload: { kind: "project", project, cwd: project.path } } as never);
  expect([visible(cloned), visible(plain)]).toEqual([true, false]);
});

test("o resultado da busca diz por que a branch não mudou", () => {
  const detail = (result: object) => pullDetail({ kind: "projects.fetch", status: "done", result });
  expect(detail({ branch: "main", updated: true, kept: null, ahead: 0, behind: 0 })).toBe("main foi atualizada");
  expect(detail({ branch: "main", updated: false, kept: "local_changes", ahead: 0, behind: 2 }))
    .toBe("2 commits novos em origin/main. main não mudou porque há mudanças locais");
  expect(pullDetail({ kind: "sessions.scan", status: "done", result: {} })).toBeUndefined();
});

async function fillClone(onAdded = vi.fn()) {
  const view = show(<AddProjectForm onAdded={onAdded} />);
  fireEvent.click(screen.getByRole("radio", { name: "Git" }));
  fireEvent.input(screen.getByLabelText("Endereço do repositório"), { target: { value: "https://github.com/acme/app" } });
  return { view, onAdded };
}

test("um segundo clique antes de o job nascer não pede outro clone", async () => {
  const clone = vi.spyOn(api, "cloneProject").mockReturnValue(new Promise(() => {}));
  await fillClone();
  const button = screen.getByRole("button", { name: "Clonar" });
  fireEvent.click(button);
  fireEvent.click(button);
  expect(clone).toHaveBeenCalledTimes(1);
});

test("o fim de um clone cujo formulário já fechou não mexe na tela de quem o pediu", async () => {
  vi.spyOn(api, "cloneProject").mockResolvedValue(job());
  const projects = vi.spyOn(api, "projects").mockResolvedValue([cloned]);
  const { view, onAdded } = await fillClone();
  fireEvent.click(screen.getByRole("button", { name: "Clonar" }));
  await screen.findByRole("status");
  view.unmount();
  projects.mockClear();
  upsertJob(qc, job({ status: "done", result: { project_id: "p1", path: cloned.path } }));
  await waitFor(() => expect(projects).toHaveBeenCalled());
  await Promise.resolve();
  expect(onAdded).not.toHaveBeenCalled();
});

test("no assistente, não conseguir ler as fontes não vira projeto sem remoto", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([plain]);
  vi.spyOn(api, "projectIntegrations").mockRejectedValue(new Error("fora do ar"));
  show(<ProjectStep chosen={plain} onChoose={() => {}} />);
  expect(await screen.findByText("Não deu para ler as fontes do projeto.")).toBeTruthy();
});

test("o clone que o daemon perdeu mostra o motivo e solta o formulário", async () => {
  startClone();
  await fillClone();
  fireEvent.click(screen.getByRole("button", { name: "Clonar" }));
  await screen.findByRole("status");
  vi.mocked(api.jobs).mockResolvedValue([]);
  qc.setQueryData(["jobs"], []);
  expect(await screen.findByText(/perdeu esta operação/)).toBeTruthy();
  await waitFor(() => expect((screen.getByRole("button", { name: "Clonar" }) as HTMLButtonElement).disabled).toBe(false));
});
