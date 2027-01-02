import type { ReactNode } from "react";
import type { Task } from "@/api";
import { PartScope } from "@/components/transcript/PartCard";
import { useProjects } from "@/lib/daemon";
import { fits, NO_PARTS } from "@/lib/draft-parts";
import { returnToDraft, useWorkspaceStore, type WorkspaceUpdate } from "@/lib/task-workspace";
import type { MessagePart } from "@/bindings/core";
import { projectOf } from "@/lib/projects";

/** As partes das mensagens de uma tarefa: leem o projeto dela e voltam ao campo dela. Sem `update`, a conversa não aceita mensagem. */
export function TaskParts({ task, update, children }: { task: Task; update?: WorkspaceUpdate; children: ReactNode }) {
  const project = projectOf(task.origin_dir ?? task.cwd, useProjects().data ?? []);
  const store = useWorkspaceStore();
  const cite = (part: MessagePart) => {
    const room = fits(store.get(task.id)?.parts ?? NO_PARTS, part);
    if (room) update?.((state) => returnToDraft(state, { text: "", parts: [part] }, "after"));
    return room;
  };
  return (
    <PartScope projectId={project?.id} taskId={task.id} cite={update && cite}>
      {children}
    </PartScope>
  );
}
