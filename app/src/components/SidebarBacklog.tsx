import { WorkReplyProvider } from "./board/plan/WorkReply";
import { WorkMenu } from "./board/plan/WorkActions";
// Seção Backlog de um projeto na barra lateral: épicos, features e tarefas planejadas, com o
// estado de cada item. Escolher um item abre o Plano do projeto com ele no detalhe.
import { useMemo, useState } from "react";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Tree, TreeGroup, TreeItem, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import type { PlannedWorkItem } from "@/api";
import { cx } from "@/lib/cx";
import { useWorkIndex, workTree, type WorkTreeNode } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { WORK_KIND_ICON, WORK_STATUS_TEXT } from "./WorkTrail";

interface Node {
  value: string;
  label: string;
  item: PlannedWorkItem;
  children?: Node[];
}

const toNodes = (tree: WorkTreeNode[]): Node[] =>
  tree.map(({ item, children }) => ({
    value: item.id,
    label: item.title,
    item,
    ...(children.length ? { children: toNodes(children) } : {}),
  }));

/** A árvore do projeto conforme as opções, e quantos itens ainda não foram aceitos. */
export function useSidebarBacklog(projectId: string) {
  const settings = useUserSettings();
  const index = useWorkIndex(settings.sidebarBacklog);
  return useMemo(() => {
    const nodes = toNodes(workTree(index.items, projectId, { accepted: settings.sidebarBacklogAccepted }));
    const open = index.items.filter((item) => item.project_id === projectId && item.status !== "accepted").length;
    return { nodes, open };
  }, [index.items, projectId, settings.sidebarBacklogAccepted]);
}

function Rows({ nodes, index, onItem }: { nodes: Node[]; index: ReturnType<typeof useWorkIndex>; onItem: (id: string) => void }) {
  const { t } = useTranslation();
  return nodes.map(({ value, item, children }) => {
    const Icon = WORK_KIND_ICON[item.kind];
    return (
      <TreeItem key={value} value={value}>
        <WorkMenu item={item} index={index} onItem={onItem}><TreeItemLabel className="min-w-0 gap-1.5 text-xs">
          {children ? (
            <TreeItemIndicator />
          ) : (
            <span aria-hidden className="size-4 shrink-0" />
          )}
          <Icon aria-hidden className="text-muted-fg size-3 shrink-0" />
          <span className="sr-only">{t(`plannedWork.kind.${item.kind}`)}: </span>
          <span className="min-w-0 flex-1 truncate" title={item.title}>{item.title}</span>
          <span className={cx("shrink-0", WORK_STATUS_TEXT[item.status])}>{t(`plannedWork.status.${item.status}`)}</span>
        </TreeItemLabel></WorkMenu>
        {children && <TreeGroup><Rows nodes={children} index={index} onItem={onItem} /></TreeGroup>}
      </TreeItem>
    );
  });
}

export function SidebarBacklogTree({ projectId, nodes, label }: { projectId: string; nodes: Node[]; label: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const index = useWorkIndex();
  const onItem = (id: string) => void navigate({ to: "/board/$projectId", params: { projectId }, search: (s) => ({ ...s, view: "plan", item: id }) });
  const params = useParams({ strict: false });
  const search = useSearch({ strict: false }) as { item?: string };
  // Épicos abertos de saída; as features abrem quando o usuário pede.
  const [expanded, setExpanded] = useState(() => nodes.filter((n) => n.item.kind === "epic").map((n) => n.value));
  const value = params.projectId === projectId && typeof search.item === "string" ? search.item : null;
  return (
    <WorkReplyProvider><Tree
      aria-label={t("sidebar.projectBacklog", { name: label })}
      items={nodes}
      value={value}
      onValueChange={(id) => {
        if (typeof id !== "string") return;
        onItem(id);
      }}
      expanded={expanded}
      onExpandedChange={setExpanded}
      expandOnPress={false}
      className="w-full"
    >
      <Rows nodes={nodes} index={index} onItem={onItem} />
    </Tree></WorkReplyProvider>
  );
}
