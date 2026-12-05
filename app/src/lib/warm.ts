import { useCallback, useRef } from "react";
import { api, type Task } from "@/api";

/**
 * A chave de um aquecimento (ADR 0028, fase 3): a tarefa e o fim do último turno. Uma por turno; `null` onde não se
 * aquece: outro agent, tarefa rodando ou na fila, sem sessão para retomar.
 */
export function warmKey(task: Pick<Task, "id" | "agent" | "status" | "session_id" | "finished_at">): string | null {
  if (task.agent !== "claude_code" || !task.session_id) return null;
  if (task.status === "running" || task.status === "queued") return null;
  return `${task.id}:${task.finished_at ?? ""}`;
}

/**
 * Abre o processo vivo da tarefa enquanto o usuário escreve, para a mensagem não esperar a CLI subir. Chame a
 * função devolvida a cada mudança do texto: ela pede `POST /tasks/{id}/warm` uma vez por turno, em silêncio (o
 * resultado e as falhas não aparecem; o envio abre o processo de qualquer jeito).
 */
export function useWarmOnTyping(task: Pick<Task, "id" | "agent" | "status" | "session_id" | "finished_at">, enabled: boolean) {
  const sent = useRef<string | null>(null);
  const key = enabled ? warmKey(task) : null;
  const id = task.id;
  return useCallback(() => {
    if (!key || sent.current === key) return;
    sent.current = key;
    void api.warmTask(id).catch(() => {});
  }, [key, id]);
}
