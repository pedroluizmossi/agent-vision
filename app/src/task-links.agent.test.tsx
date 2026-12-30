import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ConversationLink, type Task } from "@/api";
import { TaskLinks } from "@/components/TaskLinks";
import i18n from "@/lib/i18n";
import * as links from "@/lib/links";
import { taskDefaults } from "@/test/fixtures";

const checks = { passed: 3, failed: 1, pending: 0, failing: [{ name: "CI / test", url: "https://ci/1" }] };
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
  const rows = Array.from(screen.getByRole("list", { name: "PRs e issues" }).children, (row) => row.textContent);
  expect(rows).toEqual([
    "Pull request #202 Corrige o GIFaberto · CI falhou · appCI / test",
    "Issue #7 outro/libaberta · lib · fecha com o #202",
    "Issue #9 acme/appnão consultado · app",
  ]);
  expect(screen.getByRole("button", { name: /#202 Corrige/ }).title).toBe("acme/app#202 · Corrige o GIF · criado aqui");
  fireEvent.click(screen.getByRole("button", { name: "CI / test" }));
  expect(open).toHaveBeenCalledWith("https://ci/1");
  fireEvent.click(screen.getByRole("button", { name: /#7 outro/ }));
  expect(open).toHaveBeenCalledWith("https://github.com/outro/lib/issues/7");
});

test("num PR aberto a linha diz o que falta para mesclar", () => {
  const facts = (extra: Partial<ConversationLink>) => {
    const { container, unmount } = show(task({ links: [{ ...list[0]!, checks: undefined, ...extra }] }));
    const text = container.querySelector("li p")!.textContent;
    unmount();
    return text;
  };
  const passed = { passed: 2, failed: 0, pending: 0, failing: [] };
  expect(facts({ checks: passed, standing: { draft: false, merge: "ready", review: "approved" } })).toBe("pronto para mesclar · CI passou · aprovado · app");
  expect(facts({ checks: { ...passed, pending: 1 }, standing: { draft: true, review: "not_reviewed" } })).toBe("rascunho · CI rodando · sem revisão · app");
  expect(facts({ standing: { draft: false, merge: "conflict", review: "changes_requested" } })).toBe("aberto · conflito com a branch de destino · mudanças pedidas · app");
  expect(facts({})).toBe("aberto · app");
  expect(facts({ size: { additions: 2119, deletions: 606, files: 30 } })).toBe("abertoapp · +2.119 −606 em 30 arquivos");
});

test("o PR mesclado diz se entrou com o CI passando, e o fechado não", () => {
  const facts = (extra: Partial<ConversationLink>) => {
    const { container, unmount } = show(task({ links: [{ ...list[0]!, checks: undefined, state: "merged", ...extra }] }));
    const text = container.querySelector("li")!.textContent!.replace("Pull request #202 Corrige o GIF", "");
    unmount();
    return text;
  };
  const passed = { passed: 2, failed: 0, pending: 0, failing: [] };
  // A revisão e os conflitos já não importam depois do merge.
  expect(facts({ checks: passed, standing: { draft: false, review: "approved" } })).toBe("mesclado · CI passou · app");
  expect(facts({ checks: { ...passed, pending: 1 } })).toBe("mesclado · CI rodando · app");
  expect(facts({ checks })).toBe("mesclado · CI falhou · appCI / test");
  expect(facts({})).toBe("mesclado · app");
  expect(facts({ checks: { passed: 0, failed: 0, pending: 0, failing: [] } })).toBe("mesclado · app");
  expect(facts({ state: "closed", checks })).toBe("fechado · app");
});

test("os checks com falha têm teto na linha", () => {
  const failing = ["a", "b", "c", "d"].map((name) => ({ name }));
  show(task({ links: [{ ...list[0]!, checks: { passed: 0, failed: 25, pending: 0, failing } }] }));
  const rows = within(screen.getByRole("list", { name: "Checks que falharam" })).getAllByRole("listitem").map((row) => row.textContent);
  expect(rows).toEqual(["a", "b", "c", "+22 checks"]);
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
