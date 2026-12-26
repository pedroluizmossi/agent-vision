import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ConversationLink, type Task } from "@/api";
import { TaskLinks } from "@/components/TaskLinks";
import i18n from "@/lib/i18n";
import * as links from "@/lib/links";
import { taskDefaults } from "@/test/fixtures";

const checks = { passed: 3, failed: 1, pending: 0, failing: [] };
const list: ConversationLink[] = [
  { kind: "pull", provider: "github", host: "github.com", owner: "acme", repo: "app", number: 202, origin: "created", title: "Corrige o GIF", state: "open", checks },
  { kind: "issue", provider: "github", host: "github.com", owner: "outro", repo: "lib", number: 7, origin: "closes", closed_by: 202, state: "open" },
  { kind: "issue", provider: "github", host: "github.com", owner: "acme", repo: "app", number: 9, origin: "cited" },
  { kind: "pull", provider: "github", host: "github.com", owner: "acme", repo: "app", number: 5, origin: "cited", hidden: true },
];
const task = (extra: Partial<Task> = {}) => ({ ...taskDefaults, id: "t1", links: list, ...extra }) as Task;
const show = (shown: Task) => render(<QueryClientProvider client={new QueryClient()}><TaskLinks task={shown} /></QueryClientProvider>);

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

test("mostra cada PR e issue com estado, CI, repositório e motivo, sem os que o usuário tirou", () => {
  const open = vi.spyOn(links, "openExternal").mockResolvedValue(undefined as never);
  show(task());
  const rows = within(screen.getByRole("list", { name: "PRs e issues" })).getAllByRole("listitem").map((row) => row.textContent);
  expect(rows).toEqual([
    "Pull request #202 Corrige o GIFaberto · 1 check falhou · acme/app · criado aqui",
    "Issue #7 outro/libaberta · outro/lib · fecha com o #202",
    "Issue #9 acme/appnão consultado · acme/app · citada por você",
  ]);
  fireEvent.click(screen.getByRole("button", { name: /#7 outro/ }));
  expect(open).toHaveBeenCalledWith("https://github.com/outro/lib/issues/7");
});

test("tirar, vincular outro e consultar vão ao daemon", async () => {
  const add = vi.spyOn(api, "addLink").mockResolvedValue(task());
  const remove = vi.spyOn(api, "removeLink").mockResolvedValue(task());
  const refresh = vi.spyOn(api, "refreshLinks").mockResolvedValue(task());
  show(task());
  fireEvent.click(screen.getByRole("button", { name: "Tirar acme/app#202 da conversa" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("t1", list[0]));
  await waitFor(() => expect((screen.getByRole("button", { name: "Consultar agora" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(screen.getByRole("button", { name: "Vincular outro" }));
  const field = screen.getByRole("textbox", { name: "Endereço do pull request ou da issue" });
  fireEvent.change(field, { target: { value: " https://github.com/a/b/issues/1 " } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(add).toHaveBeenLastCalledWith("t1", "https://github.com/a/b/issues/1"));
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Consultar agora" }));
  await waitFor(() => expect(refresh).toHaveBeenCalledWith("t1"));
});

test("o vínculo de um plugin que não existe mais não abre, mas pode ser tirado", async () => {
  const remove = vi.spyOn(api, "removeLink").mockResolvedValue(task());
  const link = { ...list[0]!, provider: "gitlab", host: "gitlab.com" };
  show(task({ links: [link] }));
  expect((screen.getByRole("button", { name: /#202 Corrige/ }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Tirar acme/app#202 da conversa" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("t1", link));
});

test("o PR da worktree não se repete, e sem vínculos o bloco some", () => {
  const pull = { host: "github.com", owner: "Acme", repo: "app", number: 202 } as Task["pull"];
  const { container } = show(task({ pull, links: [list[0]!] }));
  expect(container.textContent).toBe("");
});
