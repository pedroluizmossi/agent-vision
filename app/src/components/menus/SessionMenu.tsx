import { useState, type ReactNode } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { MenuItem, MenuContent } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import type { AgentKind } from "@/api";
import { useProjects } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { useLocalSession, type LocalSession } from "@/lib/sessions";
import { useOpenTerminal } from "@/lib/terminals";
import { ContinueSessionDialog } from "../ContinueSessionDialog";
import { useSessionExport } from "../SessionExport";
import { ActionContent, ContextRoot, copyText } from "./ActionMenu";
import { defineControl } from "@/lib/control-actions";

const openAction = defineControl("sessionMenu.open", "board.open");
const copyIdAction = defineControl("sessionMenu.copyId", "contextMenu.copyId");


type Ref = Pick<LocalSession, "agent" | "id">;

export function SessionMenu({ session, children }: { session: LocalSession | Ref; children: ReactNode }) {
  return <ContextRoot content={(open) => "updated_at_ms" in session
    ? <SessionActions session={session} open={open} />
    : <SessionLookup {...session} open={open} />}>{children}</ContextRoot>;
}

function SessionLookup({ agent, id, open }: { agent: AgentKind; id: string; open: boolean }) {
  const { session } = useLocalSession(agent, id);
  const { t } = useTranslation();
  const navigate = useNavigate();
  return session ? <SessionActions session={session} open={open} /> : <MenuContent>
    <MenuItem {...openAction.item(() => void navigate({ to: "/sessions/$agent/$sessionId", params: { agent, sessionId: id } }))}>{t("board.open")}</MenuItem>
    <MenuItem {...copyIdAction.item(() => void copyText(id))}>{t("contextMenu.copyId")}</MenuItem>
  </MenuContent>;
}

function SessionActions({ session, open }: { session: LocalSession; open: boolean }) {
  const navigate = useNavigate();
  const { t } = useTranslation();
  const terminal = useOpenTerminal();
  const download = useSessionExport();
  const project = projectOf(session.cwd, useProjects().data ?? []);
  const [resume, setResume] = useState(false);
  return <>
    <ActionContent open={open} target={{
      kind: "session", session, projectId: project?.id, copy: copyText, download: () => void download(session, "download"),
      open: () => void navigate({ to: "/sessions/$agent/$sessionId", params: { agent: session.agent, sessionId: session.id }, search: (s) => s }),
      opening: terminal.isPending,
      terminal: () => session.cwd && terminal.mutate({ agent: session.agent, cwd: session.cwd, session_id: session.id }, {
        onError: (e) => toast.error(t("terminal.openError"), { description: e.message }),
      }),
      markdown: () => void download(session, "copy"),
      resume: () => setResume(true),
    }} />
    {resume && session.cwd && project && <ContinueSessionDialog agent={session.agent} sessionId={session.id}
      cwd={session.cwd} onDismiss={() => setResume(false)} />}
  </>;
}
