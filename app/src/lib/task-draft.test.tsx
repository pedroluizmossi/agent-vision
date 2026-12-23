import { act, render } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { openFile, TaskWorkspaceProvider, useTaskDraft, useTaskWorkspace } from "./task-workspace";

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
