import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type ProjectRepoStatus, type RepoStatus } from "@/api";
import { needsAttention } from "@/lib/repo-status";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const noRemoteData = {
  default_branch: null, pushed_at: null, ci: "none" as const,
  open_prs: 0, my_prs: 0, my_prs_failing: 0, review_requested: 0, open_issues: 0,
};

function repo(id: string, name: string, remote: Partial<RepoStatus> = {}): ProjectRepoStatus {
  const page = (path: string, q: string) => `https://github.example.com/acme/${id}/${path}?${new URLSearchParams({ q })}`;
  return {
    project: { id, name, path: `/projetos/${id}`, created_at: "2026-11-24T00:00:00Z" },
    git: null,
    remote: {
      project_id: id, repo: `acme/${id}`, url: `https://github.example.com/acme/${id}`,
      default_branch: "main", ci: "success", ci_url: null, pushed_at: null,
      open_prs: 2, my_prs: 1, my_prs_failing: 0, review_requested: 0, open_issues: 3, error: null,
      links: {
        open_prs: page("pulls", "is:pr is:open"), my_prs: page("pulls", "is:pr is:open author:@me"),
        my_prs_failing: page("pulls", "is:pr is:open author:@me status:failure"),
        review_requested: page("pulls", "is:pr is:open review-requested:@me"), open_issues: page("issues", "is:issue is:open"),
      },
      ...remote,
    },
  };
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

async function block() {
  return within(await screen.findByRole("region", { name: "Repositórios" }));
}

test("o filtro padrão mostra o que precisa de atenção e mantém erros visíveis", async () => {
  const healthy = repo("healthy", "Saudável", { ci: "pending" });
  const red = repo("red", "CI vermelho", { ci: "failure" });
  const failing = repo("failing", "Meu PR falhou", { my_prs_failing: 1 });
  const review = repo("review", "Pedido de revisão", { review_requested: 1 });
  const local = repo("local", "Commits locais");
  local.git = {
    root: local.project.path, branch: "feat/local", head: null, upstream: "origin/feat/local",
    staged: 1, unstaged: 0, untracked: 0, conflicted: 0, ahead: 2, behind: 1,
  };
  const auth = repo("auth", "Repositório privado", { ...noRemoteData, error: "HTTP 401: Bad credentials" });
  const rows = [healthy, red, failing, review, local, auth];
  vi.spyOn(api, "projects").mockResolvedValue(rows.map(({ project }) => project));
  vi.spyOn(api, "repoStatus").mockResolvedValue(rows);
  renderApp();

  const repos = await block();
  await repos.findByRole("link", { name: "CI vermelho" });
  for (const { project } of rows.slice(1)) expect(repos.getByRole("link", { name: project.name })).toBeTruthy();
  expect(repos.queryByRole("link", { name: "Saudável" })).toBeNull();
  expect(repos.getByRole("alert").textContent).toContain("Bad credentials");
  expect(repos.getByText("feat/local")).toBeTruthy();
  expect(repos.getByText("±1")).toBeTruthy();
  expect(repos.getByText("↑2")).toBeTruthy();
  expect(repos.getByText("↓1")).toBeTruthy();
  expect(needsAttention(auth)).toBe(false);


});

test("exibe CI e contagens disponíveis junto do aviso de dados parciais", async () => {
  const partial = repo("partial", "Projeto com dados parciais", {
    ...noRemoteData,
    ci: "failure",
    ci_url: "https://github.example.com/acme/partial/actions/runs/42",
    open_prs: 2,
    my_prs_failing: 1,
    error: "Consulta de revisões falhou",
  });
  const branchOnly = repo("branch-only", "Projeto com branch", {
    ...noRemoteData, default_branch: "main", error: partial.remote.error,
  });
  vi.spyOn(api, "projects").mockResolvedValue([partial.project, branchOnly.project]);
  vi.spyOn(api, "repoStatus").mockResolvedValue([partial, branchOnly]);
  renderApp();

  const repos = await block();
  const row = within((await repos.findByRole("link", { name: partial.project.name })).closest("li")!);
  expect(row.getByRole("alert").textContent).toContain(partial.remote.error);
  expect(row.getByRole("link", { name: "CI falhou" }).getAttribute("href")).toBe(partial.remote.ci_url);
  expect(row.getByRole("link", { name: "2 PRs abertos" })).toBeTruthy();
  expect(row.getByRole("link", { name: "1 PR seu com falha no CI" })).toBeTruthy();
  expect(row.queryByRole("link", { name: /revisões pedidas/ })).toBeNull();

  const branchRow = within(repos.getByRole("link", { name: branchOnly.project.name }).closest("li")!);
  expect(branchRow.getByRole("alert").textContent).toContain("Alguns dados do repositório estão indisponíveis.");
  expect(branchRow.queryByText("Sem CI")).toBeNull();
  expect(branchRow.getAllByRole("link")).toHaveLength(1);
});

test("valida links de repositórios com pendências e abre links HTTPS no GitHub Enterprise", async () => {

  const healthy = repo("healthy", "Saudável", { review_requested: 1 });
  const unsafe = repo("unsafe", "URL inválida", { my_prs_failing: 1, ci_url: "javascript:alert(1)", url: "https://user:pass@github.example.com/acme/unsafe",
    links: { open_prs: "https://user:pass@github.example.com/x", my_prs: null, my_prs_failing: "javascript:alert(1)", review_requested: "http://x.com", open_issues: null } });
  vi.spyOn(api, "projects").mockResolvedValue([healthy.project, unsafe.project]);
  vi.spyOn(api, "repoStatus").mockResolvedValue([healthy, unsafe]);
  const open = vi.spyOn(window, "open").mockImplementation(() => null);
  renderApp();

  const repos = await block();
  const healthyRow = within((await repos.findByRole("link", { name: "Saudável" })).closest("li")!);
  const issues = healthyRow.getByRole("link", { name: "3 issues abertas" });
  const issuesUrl = new URL(issues.getAttribute("href")!);
  expect(issuesUrl.origin + issuesUrl.pathname).toBe("https://github.example.com/acme/healthy/issues");
  expect(issuesUrl.searchParams.get("q")).toBe("is:issue is:open");
  fireEvent.click(issues);
  expect(open).toHaveBeenCalledWith(issuesUrl.href, "_blank", "noopener,noreferrer");
  const unsafeRow = within(repos.getByRole("link", { name: "URL inválida" }).closest("li")!);
  expect(unsafeRow.getAllByRole("link")).toHaveLength(1);
  const ci = unsafeRow.getByText("CI passou");
  expect(ci.classList.contains("text-completed")).toBe(true);
  expect(ci.querySelector('[aria-hidden="true"].rounded-pill.bg-current')).toBeTruthy();
});

test("a atualização força a API e o link do projeto reutiliza o resumo atualizado do cache", async () => {
  const first = repo("app", "Meu app", { ci: "failure", ci_url: "https://github.example.com/acme/app/actions/runs/42" });
  const updated = { ...first, remote: { ...first.remote, ci: "pending" as const, review_requested: 2 } };
  const status = vi.spyOn(api, "repoStatus").mockResolvedValueOnce([first]).mockResolvedValue([updated]);
  vi.spyOn(api, "projects").mockResolvedValue([first.project]);
  const open = vi.spyOn(window, "open").mockImplementation(() => null);
  const router = renderApp();

  const repos = await block();
  const failedCi = await repos.findByRole("link", { name: "CI falhou" });
  expect(failedCi.getAttribute("href")).toBe(first.remote.ci_url);
  expect(failedCi.classList.contains("text-failed")).toBe(true);
  expect(failedCi.querySelector('[aria-hidden="true"].rounded-pill.bg-current')).toBeTruthy();
  fireEvent.click(failedCi);
  expect(open).toHaveBeenCalledWith(first.remote.ci_url, "_blank", "noopener,noreferrer");
  {
    const result = await agent.act({ steps: [{ ref: "Atualizar repositórios", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await repos.findByRole("link", { name: "CI pendente" });
  expect(status.mock.calls).toEqual([[], [true]]);
  const projectLink = repos.getByRole("link", { name: "Meu app" });
  expect(projectLink.getAttribute("href")).toBe("/projects/app");
  fireEvent.click(projectLink);
  const heading = await screen.findByRole("heading", { name: "Meu app" });
  expect(router.state.location.pathname).toBe("/projects/app");
  const header = within(heading.closest("header")!);
  expect(header.getByRole("link", { name: "2 revisões pedidas a você" })).toBeTruthy();
  expect(header.getByRole("link", { name: "CI pendente" }).classList.contains("text-running")).toBe(true);
  expect(status).toHaveBeenCalledTimes(2);
});

test("a lista é atualizada depois de adicionar e remover projetos", async () => {
  const added = repo("added", "Projeto novo", { ci: "failure" });
  const existing = repo("local", "Projeto sem GitHub").project;
  const projects = vi.spyOn(api, "projects").mockResolvedValue([existing]);
  const status = vi.spyOn(api, "repoStatus").mockResolvedValue([]);
  const addProject = vi.spyOn(api, "addProject").mockImplementation(async () => {
    projects.mockResolvedValue([existing, added.project]);
    status.mockResolvedValue([added]);
    return added.project;
  });
  vi.spyOn(api, "removeProject").mockImplementation(async () => {
    projects.mockResolvedValue([existing]);
    status.mockResolvedValue([]);
  });
  renderApp();

  await waitFor(() => expect(status).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Repositórios" })).toBeNull();
  fireEvent.click(screen.getAllByRole("button", { name: "Adicionar projeto" })[0]!);
  await screen.findByRole("dialog", { name: "Adicionar projeto" });
  for (const step of [
    { ref: "Diretório do projeto", action: "setValue", args: [added.project.path] },
    { ref: "Salvar projeto", action: "press" },
  ] satisfies Parameters<typeof agent.act>[0]["steps"]) {
    {
      const result = await agent.act({ steps: [step] });
      expect(result.ok, result.error?.message).toBe(true);
    }
  }
  expect(addProject).toHaveBeenCalledWith(added.project.path);
  await (await block()).findByRole("link", { name: added.project.name });

  fireEvent.contextMenu(await screen.findByRole("button", { name: `Projeto ${added.project.name}` }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Remover projeto" }));
  const remove = within(await screen.findByRole("alertdialog", { name: `Remover ${added.project.name}?` }));
  fireEvent.click(remove.getByRole("button", { name: "Remover projeto" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Repositórios" })).toBeNull());
});

test("mostra carregamento e permite recuperar de erro na consulta", async () => {
  const privateRepo = repo("private", "Projeto privado");
  vi.spyOn(api, "projects").mockResolvedValue([privateRepo.project]);
  let reject!: (reason: Error) => void;
  const request = new Promise<ProjectRepoStatus[]>((_, fail) => { reject = fail; });
  vi.spyOn(api, "repoStatus").mockReturnValueOnce(request).mockResolvedValue([]);
  renderApp();

  await waitFor(() => expect(api.repoStatus).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Repositórios" })).toBeNull();
  reject(new ApiError("GitHub rejected the request", 401));
  const repos = await block();
  expect((await repos.findByRole("alert")).textContent).toContain("GitHub rejected the request");
  fireEvent.click(repos.getByRole("button", { name: "Atualizar repositórios" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Repositórios" })).toBeNull());
});

test("mantém a instrução de login do daemon para o host do GitHub Enterprise", async () => {
  const command = "gh auth login --hostname github.example.com";
  const privateRepo = repo("private", "Projeto privado", { ...noRemoteData, error: `Authentication required. Run: ${command}` });
  vi.spyOn(api, "projects").mockResolvedValue([privateRepo.project]);
  vi.spyOn(api, "repoStatus").mockResolvedValue([privateRepo]);
  renderApp();

  const repos = await block();
  const alert = await repos.findByRole("alert");
  expect(alert.textContent).toContain(command);
  expect(alert.textContent?.match(/gh auth login/g)).toHaveLength(1);
  expect(alert.textContent).toContain("Não foi possível ler o estado do repositório.");
  expect(repos.queryByText("Sem CI")).toBeNull();
  expect(repos.getAllByRole("link")).toHaveLength(1);
});
