import { Suspense, lazy, useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { RemoteTask } from "@/api";
import { AnswerQuestion } from "@/components/AnswerQuestion";
import { useRemoteAction, useRemoteEvents } from "@/lib/daemon";
import { RemoteConversation } from "@/lib/daemon/remote-conversation";
import { questionsThere, remoteBlock, taskOf } from "@/lib/remote-tasks";
import { eventsToMessages, openPermission } from "@/lib/transcript";
import { RemotePending } from "./RemotePending";

// Traz o realce de código: só carrega quando um agent pergunta.
const PermissionCard = lazy(() => import("@/components/PermissionCard").then((m) => ({ default: m.PermissionCard })));

/** O que uma tarefa de outra máquina pergunta, fora da conversa dela: os mesmos cartões, e o que já foi pedido e espera a máquina. */
export function RemoteAsks({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const act = useRemoteAction(remote.id);
  const task = taskOf(remote);
  const block = remoteBlock(remote, "answer");
  return (
    <RemoteConversation value={act.mutateAsync}>
      <RemotePending remote={remote} />
      {questionsThere(remote).map((question) => (
        <div key={question.number ?? "end"} className="border-waiting/50 flex flex-col gap-1.5 rounded-md border p-2">
          {block
            ? <><p className="text-sm break-words">{question.asked.question}</p><p className="text-muted-fg text-xs">{t(block, { machine: remote.machine_name })}</p></>
            : <AnswerQuestion task={task} question={question} />}
        </div>
      ))}
      {task.waiting === "permission" && <RemotePermission remote={remote} />}
    </RemoteConversation>
  );
}

/** O pedido no meio do turno: o que o agent quer está nos eventos da conversa. */
function RemotePermission({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const events = useRemoteEvents(remote).data;
  const entry = useMemo(() => (events ? openPermission(eventsToMessages(taskOf(remote), events)) : null), [events, remote]);
  const block = remoteBlock(remote, "permission");
  if (!entry) return null;
  if (block) return <p role="status" className="text-waiting text-sm">{t("remote.permissionBlocked", { tool: entry.tool })} {t(block, { machine: remote.machine_name })}</p>;
  return <Suspense><PermissionCard key={entry.requestId} entry={entry} taskId={remote.id} /></Suspense>;
}
