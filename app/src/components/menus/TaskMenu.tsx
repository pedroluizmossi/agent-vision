import { MenuContent, MenuItem } from "@ui-sdk/react/menu";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Task } from "@/api";
import { useTask } from "@/lib/daemon";
import { ActionContent, ContextRoot } from "./ActionMenu";

export function TaskByIdMenu({ id, children, extra }: { id: string; children: ReactNode; extra?: ReactNode }) {
  return <ContextRoot content={(open) => <Lookup id={id} open={open} extra={extra} />}>{children}</ContextRoot>;
}

function Lookup({ id, open, extra }: { id: string; open: boolean; extra?: ReactNode }) {
  const query = useTask(id);
  const { t } = useTranslation();
  return query.data ? <ActionContent target={{ kind: "task", task: query.data }} open={open} extra={extra} /> :
    <MenuContent><MenuItem disabled>{t(query.isPending ? "review.loading" : "contextMenu.missing")}</MenuItem>{extra}</MenuContent>;
}

/** O menu de contexto de uma tarefa: as ações de tarefa do catálogo (`lib/actions/tasks.ts`) e as dos plugins. */
export function TaskMenu({ task, extra, children }: { task: Task; extra?: ReactNode; children: ReactNode }) {
  return <ContextRoot content={(open) =>
    <ActionContent target={{ kind: "task", task }} open={open} extra={extra} />}>{children}</ContextRoot>;
}
