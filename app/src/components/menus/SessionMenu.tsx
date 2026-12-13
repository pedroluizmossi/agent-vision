import type { ReactNode } from "react";
import { useProjects } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { useLocalSession, type LocalSession } from "@/lib/sessions";
import type { SessionRef } from "@/lib/actions/sessions";
import { ActionContent, ContextRoot } from "./ActionMenu";

/** O menu de contexto de uma sessão: as ações de sessão do catálogo (`lib/actions/sessions.ts`) e as dos plugins. */
export function SessionMenu({ session, children }: { session: LocalSession | SessionRef; children: ReactNode }) {
  return <ContextRoot content={(open) => "updated_at_ms" in session
    ? <SessionActions session={session} open={open} />
    : <SessionLookup {...session} open={open} />}>{children}</ContextRoot>;
}

function SessionLookup({ agent, id, open }: SessionRef & { open: boolean }) {
  const { session } = useLocalSession(agent, id);
  return session ? <SessionActions session={session} open={open} />
    : <ActionContent open={open} target={{ kind: "session", session: { agent, id } }} />;
}

function SessionActions({ session, open }: { session: LocalSession; open: boolean }) {
  const project = projectOf(session.cwd, useProjects().data ?? []);
  return <ActionContent open={open} target={{ kind: "session", session, projectId: project?.id }} />;
}
