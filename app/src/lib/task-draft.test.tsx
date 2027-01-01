import { act, render } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { openFile, returnToDraft, TaskWorkspaceProvider, useHeldScreen, useTaskDraft, useTaskWorkspace, useTaskWorkspaceUpdate } from "./task-workspace";

test("a linha da tela que voltou ao campo segue só com o texto dela", () => {
  const task = { id: "volta", worktree: null } as Task;
  const line = "[Tela atual: Início (/)]";
  let draft!: ReturnType<typeof useTaskDraft>;
  let held!: ReturnType<typeof useHeldScreen>;
  let update!: ReturnType<typeof useTaskWorkspaceUpdate>;
  function Field() {
    draft = useTaskDraft(task);
    held = useHeldScreen(task);
    update = useTaskWorkspaceUpdate(task);
    return null;
  }
  const view = render(<TaskWorkspaceProvider><Field /></TaskWorkspaceProvider>);
  const back = () => act(() => update((state) => returnToDraft({ ...state, message: "" }, `e isto?\n\n${line}`, "before")));
  const write = (text: string) => act(() => draft.setText(text));
  const take = (text: string) => { let got: string | null = null; act(() => { got = held.take(text); }); return got; };

  back();
  expect(draft.text).toBe("e isto?");
  write("e isto aqui?");
  // Ainda no campo: outro envio (repetir o pedido, um plugin) não a leva.
  expect(take("outra coisa")).toBeNull();
  write("");
  expect(take("e isto aqui?")).toBe(line);
  expect(take("e isto aqui?")).toBeNull();

  // O envio falhou: a linha volta com o texto.
  act(() => held.keep(line, "e isto aqui?"));
  write("e isto aqui?");
  write("");
  expect(take("e isto aqui?\n\nReferências")).toBe(line);

  // Apagou e começou outra mensagem: a tela antiga não vai.
  back();
  write("");
  write("outro assunto");
  write("");
  expect(take("outro assunto")).toBeNull();
  view.unmount();
  localStorage.clear();
});

test("digitar só atualiza o campo e abrir arquivo preserva o rascunho", () => {
  const task = { id: "rascunho", worktree: null } as Task;
  const rendered = vi.fn();
  let draft: ReturnType<typeof useTaskDraft>;
  let panel: ReturnType<typeof useTaskWorkspace>;
  function Field() {
    draft = useTaskDraft(task);
    return null;
  }
  function Conversation() {
    panel = useTaskWorkspace(task);
    rendered();
    return <Field />;
  }
  const view = render(<TaskWorkspaceProvider><Conversation /></TaskWorkspaceProvider>);
  rendered.mockClear();
  for (const text of ["a", "ab", "abc"]) act(() => draft.setText(text));
  expect(rendered).not.toHaveBeenCalled();
  act(() => panel.update((state) => openFile(state, "a.ts", "view")));
  expect(panel!.workspace.active).toBe("a.ts");
  expect(draft!.text).toBe("abc");
  view.unmount();
  localStorage.clear();
});
