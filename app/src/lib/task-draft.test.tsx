import { act, render } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { openFile, returnToDraft, TaskWorkspaceProvider, useTaskDraft, useTaskWorkspace, useTaskWorkspaceUpdate } from "./task-workspace";

test("a mensagem volta antes ou depois do que estava escrito, com os chips, que o rascunho guarda", () => {
  const task = { id: "volta", worktree: null } as Task;
  const reference = { type: "reference", target: { kind: "git" }, kind: "git", label: "", text: "Branch: main" } as const;
  let draft!: ReturnType<typeof useTaskDraft>;
  let update!: ReturnType<typeof useTaskWorkspaceUpdate>;
  function Field() {
    draft = useTaskDraft(task);
    update = useTaskWorkspaceUpdate(task);
    return null;
  }
  const open = () => render(<TaskWorkspaceProvider><Field /></TaskWorkspaceProvider>);
  let view = open();
  act(() => draft.setText("meio"));
  act(() => update((state) => returnToDraft(state, { text: "e isto?", parts: [reference] }, "before")));
  // A mesma referência não entra duas vezes, e um aviso nunca volta ao campo.
  act(() => update((state) => returnToDraft(state, { text: "fim", parts: [reference, { type: "notice", kind: "denied", subject: "x" }] }, "after")));
  expect(draft.text).toBe("e isto?\n\nmeio\n\nfim");
  view.unmount();
  view = open();
  expect(draft.parts.items).toEqual([{ kind: "part", part: reference }]);
  act(() => draft.parts.change(() => []));
  expect(draft.parts.items).toEqual([]);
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
