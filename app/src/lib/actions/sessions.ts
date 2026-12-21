import { ArrowRightLeftIcon, ClipboardCopyIcon, CopyIcon, DownloadIcon, ExternalLinkIcon, PlayIcon, SquareTerminalIcon } from "lucide-react";
import type { ActionContext, ActionDef } from "@/lib/actions";
import type { LocalSession } from "@/lib/sessions";

/**
 * As operações de uma sessão local das CLIs, declaradas uma vez. O alvo é só dado; quem executa é o
 * `SessionActionHost`, que também abre o diálogo de continuar. Sem a sessão carregada (só agent e id), só
 * abrir e copiar o id valem.
 */
export type SessionRef = Pick<LocalSession, "agent" | "id">;
export type SessionTarget = { kind: "session"; session: LocalSession | SessionRef; projectId?: string };

export function isSessionTarget(value: unknown): value is SessionTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "session"
    && "session" in value && !!value.session && typeof value.session === "object";
}

export const sessionOf = ({ payload }: Pick<ActionContext, "payload">) => isSessionTarget(payload) ? payload : undefined;

/** A sessão inteira (lida da pasta da CLI), não só a referência. */
export const fullSession = (session: LocalSession | SessionRef): session is LocalSession => "updated_at_ms" in session;

const session = (id: string, title: string, icon: ActionDef["icon"], [group, order]: [number, number],
  rule?: (target: SessionTarget & { session: LocalSession }) => boolean): ActionDef => ({
  id, title, icon, category: "view", contextual: true,
  menu: { kind: "session", group, order },
  visible: (ctx) => {
    const target = sessionOf(ctx);
    if (!target) return false;
    if (!rule) return true;
    return fullSession(target.session) && rule({ ...target, session: target.session });
  },
});

export const SESSION_ACTIONS: ActionDef[] = [
  session("session.open", "board.open", ExternalLinkIcon, [0, 0]),
  // Continuar numa tarefa nova precisa da pasta e de um projeto cadastrado que a contenha.
  session("session.resume", "session.continue", PlayIcon, [0, 1], (x) => !!x.session.cwd && !!x.projectId),
  // A sessão parou (cota, login): segue noutra CLI, com o histórico como contexto (ADR 0049).
  session("session.handoff", "session.handoff", ArrowRightLeftIcon, [0, 2], (x) => !!x.session.cwd && !!x.projectId),
  session("session.copyMarkdown", "export.copy", ClipboardCopyIcon, [1, 0], () => true),
  session("session.export", "export.download", DownloadIcon, [1, 1], () => true),
  session("session.openTerminal", "terminal.open", SquareTerminalIcon, [1, 2], (x) => !!x.session.cwd),
  session("session.copyId", "contextMenu.copyId", CopyIcon, [1, 3]),
];
