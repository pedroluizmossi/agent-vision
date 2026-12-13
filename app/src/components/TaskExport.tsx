import { Fragment } from "react";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import type { TFunction } from "i18next";
import { FileTextIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { shortId } from "@/lib/format";
import { ActionMenuItem } from "./ActionButton";

export type ExportAction = "copy" | "copy-chat" | "download" | "link";

const EXPORT_ITEMS: { id: string; separated?: boolean }[] = [
  { id: "task.copyMarkdown" }, { id: "task.copyChat" }, { id: "task.export" }, { id: "task.copyLink", separated: true },
];

/** Endereço completo da tarefa no app, para colar em outro lugar e voltar a ela. */
export function taskLink(id: string, location: Pick<Location, "origin" | "pathname"> = window.location): string {
  return `${location.origin}${location.pathname}#/tasks/${id}`;
}

/** Exporta a conversa da tarefa em Markdown (copiar, com ou sem ferramentas, ou baixar) e copia o link dela. */
export async function exportTask(task: Pick<Task, "id">, action: ExportAction, t: TFunction) {
  try {
    if (action === "link") {
      await navigator.clipboard.writeText(taskLink(task.id));
      toast.success(t("export.linkCopied"));
      return;
    }
    const markdown = await api.exportTask(task.id, action !== "copy-chat");
    if (action === "download") {
      const url = URL.createObjectURL(new Blob([markdown], { type: "text/markdown" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = `tarefa-${shortId(task.id)}.md`;
      link.click();
      URL.revokeObjectURL(url);
    } else {
      await navigator.clipboard.writeText(markdown);
      toast.success(t("export.copied"));
    }
  } catch (e) {
    toast.error(t(action === "link" ? "export.linkError" : "export.error"), { description: e instanceof Error ? e.message : undefined });
  }
}

/** As exportações como itens de menu (o menu Exportar e o submenu do "Mais"). */
export function ExportItems({ task }: { task: Task }) {
  const target = { kind: "task" as const, task };
  return EXPORT_ITEMS.map(({ id, separated }) => (
    <Fragment key={id}>
      {separated && <MenuSeparator />}
      <ActionMenuItem id={id} target={target} />
    </Fragment>
  ));
}

export function ExportMenu({ task }: { task: Task }) {
  const { t } = useTranslation();
  return (
    <Menu>
      <MenuTrigger>
        <FileTextIcon aria-hidden /> {t("export.menu")}
      </MenuTrigger>
      <MenuContent className="min-w-56">
        <ExportItems task={task} />
      </MenuContent>
    </Menu>
  );
}
