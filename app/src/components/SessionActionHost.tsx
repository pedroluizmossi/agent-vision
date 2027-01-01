import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { invalidateActions, useActionHandler, type ActionContext } from "@/lib/actions";
import { fullSession, sessionOf } from "@/lib/actions/sessions";
import type { LocalSession } from "@/lib/sessions";
import { closeHandoff, openHandoff, useHandoffRequest } from "@/lib/handoff";
import { useOpenTerminal } from "@/lib/terminals";
import { ContinueSessionDialog } from "./ContinueSessionDialog";
import { copyText } from "./menus/ActionMenu";
import { useSessionExport } from "@/hooks/use-session-export";

/** Quem executa as ações de sessão (`lib/actions/sessions.ts`), montado uma vez no shell. */
export function SessionActionHost() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const terminal = useOpenTerminal();
  const exportSession = useSessionExport();
  const [resuming, setResuming] = useState<LocalSession>();
  const [opening, setOpening] = useState<string>();
  useEffect(() => { invalidateActions(); }, [opening]);

  // A lista abaixo é fixa: os hooks rodam sempre na mesma ordem.
  const handle = (id: string, run: (session: LocalSession) => unknown, enabled?: (ctx: ActionContext) => boolean) =>
    useActionHandler(id, (ctx) => {
      const session = sessionOf(ctx)?.session;
      if (!session || !fullSession(session)) return false;
      void run(session);
    }, enabled);

  useActionHandler("session.open", (ctx) => {
    const session = sessionOf(ctx)?.session;
    if (!session) return false;
    void navigate({ to: "/sessions/$agent/$sessionId", params: { agent: session.agent, sessionId: session.id }, search: (s) => s });
  });
  useActionHandler("session.copyId", (ctx) => {
    const session = sessionOf(ctx)?.session;
    if (!session) return false;
    void copyText(session.id);
  });
  handle("session.resume", setResuming);
  handle("session.handoff", (session) => session.cwd && openHandoff({ agent: session.agent, sessionId: session.id, cwd: session.cwd }));
  const handoff = useHandoffRequest();
  handle("session.copyMarkdown", (session) => exportSession(session, "copy"));
  handle("session.export", (session) => exportSession(session, "download"));
  handle("session.openTerminal", (session) => {
    if (!session.cwd) return;
    setOpening(session.id);
    return terminal.mutateAsync({ agent: session.agent, cwd: session.cwd, session_id: session.id })
      .catch((e: Error) => void toast.error(t("terminal.openError"), { description: e.message }))
      .finally(() => setOpening(undefined));
  }, (ctx) => sessionOf(ctx)?.session.id !== opening);

  if (handoff) return <ContinueSessionDialog key={`handoff:${handoff.sessionId}`} handoff agent={handoff.agent}
    sessionId={handoff.sessionId} cwd={handoff.cwd} background={handoff.background} onDismiss={closeHandoff} />;
  return resuming?.cwd && <ContinueSessionDialog key={resuming.id} agent={resuming.agent} sessionId={resuming.id}
    cwd={resuming.cwd} onDismiss={() => setResuming(undefined)} />;
}
