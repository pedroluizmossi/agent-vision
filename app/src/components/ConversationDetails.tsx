import { Fragment, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { basename } from "@/lib/paths";
import { detailWidth, type DetailSection } from "@/lib/detail-layout";
import { useContextOpen } from "@/lib/context-details";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { DetailGroup } from "./DetailGroup";
import { DetailMenu } from "./DetailOptions";
import { FolderIcon, ChartPieIcon, XIcon } from "lucide-react";
import type { TaskWorktree } from "@/api";
import type { AgentFolder } from "@/bindings/core";
import { cx } from "@/lib/cx";
import { scaleOf } from "@/lib/scale";
import type { LedOrchestration } from "@/lib/led-orchestrations";
import { ChatServers } from "./ChatServers";
import { PluginTaskDetails, useContributions } from "./PluginSurfaces";
import { ConversationSubagents } from "./ConversationSubagents";
import { BranchMeta, ChangesSection, useFolderGit } from "./DetailSections";
import { Meta } from "./DetailMeta";

export function DetailsPanel({ id, label, closeLabel, onClose, width, resize, selector, children }: {
  id?: string;
  label: string;
  closeLabel?: string;
  onClose: () => void;
  width?: string;
  /** Um painel com largura própria, ajustada pela borda; sem ele, a do painel de detalhes. */
  resize?: { label: string; value: number; clamp: (width: number) => number; save: (width: number) => void };
  selector?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const [preview, setPreview] = useState<number>();
  const scale = useRef(1);
  const start = useRef<number | null>(null);
  const { value, clamp, save } = resize ?? { value: settings.detailWidth, clamp: detailWidth, save: (next: number) => update({ detailWidth: next }) };
  const size = preview ?? value;
  const close = closeLabel ?? t("task.closeDetails");
  return (
    <aside id={id} data-dragging={preview !== undefined ? "" : undefined} data-density={settings.detailDensity} data-reduce-motion={settings.detailMotion}
      style={width ? undefined : { width: size }} aria-label={label} className={cx(
      "av-details border-line absolute inset-y-0 end-0 z-10 flex flex-col border-s shadow-lg lg:relative lg:shadow-none",
      width ?? "max-w-full lg:max-w-[max(calc(280px/var(--av-pane-zoom,1)),60%)]",
    )}>
      {/* Não é o `Resizable`: em tela estreita o painel flutua sobre a conversa, sem um vizinho para dividir o espaço. */}
      {!width && <div role="separator" tabIndex={0} aria-orientation="vertical" aria-controls={id}
        aria-valuemin={clamp(0)} aria-valuemax={clamp(Infinity)} aria-valuenow={size}
        aria-label={resize?.label ?? t("details.resize")} title={resize?.label ?? t("details.resize")}
        className="hover:bg-primary/40 focus-visible:bg-primary/40 absolute inset-y-0 -start-1 z-10 hidden w-2 touch-none cursor-ew-resize lg:block"
        onKeyDown={e => {
          const next = { ArrowLeft: size + 8, ArrowRight: size - 8, Home: 0, End: Infinity }[e.key];
          if (next === undefined) return;
          e.preventDefault();
          save(clamp(next));
        }}
        onPointerDown={e => {
          if (e.button !== 0) return;
          const aside = e.currentTarget.parentElement!;
          scale.current = scaleOf(aside);
          start.current = e.clientX + aside.getBoundingClientRect().width;
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={e => { if (start.current !== null) setPreview(clamp((start.current - e.clientX) / scale.current)); }}
        onLostPointerCapture={() => {
          if (preview !== undefined) save(preview);
          setPreview(undefined);
          start.current = null;
        }}
      />}
      <div className="border-line grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-2 border-b px-3 py-2">
        {selector ?? <h2 className="text-sm font-medium">{label}</h2>}
        {!width && !resize && <DetailMenu />}
        <Button aria-label={close} title={close} onClick={onClose}
          className="text-muted-fg size-7 self-start border-transparent bg-transparent p-0 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain">{children}</div>
    </aside>
  );
}

export function ConversationDetails({ cwd, worktree, agentFolder, messages, taskId, led, running, subagentsAlive, stopSubagentsIn, identity, sections, environment, pull, usageLabel, usage, children }: {
  cwd: string | null;
  worktree?: TaskWorktree | null;
  /** A worktree em que o agent entrou no meio da conversa: o ambiente mostra a pasta e a branch dela. */
  agentFolder?: AgentFolder;
  messages: ReadonlyArray<UIMessage>;
  taskId?: string;
  /** As orquestrações que esta conversa do Assistente iniciou. */
  led?: LedOrchestration[];
  running?: boolean;
  /** Os ids dos subagentes em segundo plano agora, quando a CLI informa. */
  subagentsAlive?: ReadonlySet<string>;
  /** A tarefa em que dá para parar um subagente em segundo plano. */
  stopSubagentsIn?: string;
  identity?: ReactNode;
  sections?: Partial<Record<DetailSection, ReactNode>>;
  environment: ReactNode;
  /** O bloco do pull request da tarefa, embaixo do ambiente (a branch fica ali). */
  pull?: ReactNode;
  usageLabel?: string;
  usage: ReactNode;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const { project, git } = useFolderGit(cwd, worktree);
  const dir = agentFolder?.dir ?? cwd;
  const usageTitle = usageLabel ?? t("chat.contextCost");
  const { detailFullPath, detailLayout, detailIdentity } = useUserSettings();
  const content: Partial<Record<DetailSection, ReactNode>> = {
    ...sections,
    environment: (
      <DetailGroup id="environment" label={t("chat.env")} icon={FolderIcon}>
        <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
          <Meta label={t("task.directory")} value={dir ? (detailFullPath ? dir : basename(dir)) : t("session.noProject")} mono wide wrap={detailFullPath}
            copy={dir ? { text: dir, label: t("chat.copyDirectory") } : undefined} />
          {agentFolder ? <BranchMeta worktree={null} git={agentFolder} /> : <BranchMeta worktree={worktree ?? null} git={git} />}
          {environment}
        </dl>
        {pull}
      </DetailGroup>
    ),
    usage: <DetailGroup id="usage" label={usageTitle} icon={ChartPieIcon}>{usage}</DetailGroup>,
    changes: <ChangesSection key={taskId ?? cwd} messages={messages} git={git} projectId={project?.id}
      cwd={cwd} projectRoot={project?.path} taskId={taskId} led={led} worktree={worktree} roots={[worktree?.path, worktree?.repo, cwd]} />,
    servers: project && <ChatServers projectId={project.id} taskId={taskId} worktreeOpen={worktree?.state === "active"} />,
    subagents: <ConversationSubagents messages={messages} running={running} alive={subagentsAlive} stopIn={stopSubagentsIn} />,
  };
  const pluginDetails = useContributions("task_details", !!taskId);
  // "Ver detalhes" no anel mostra a seção mesmo para quem a escondeu, enquanto ela está aberta, sem mudar a preferência.
  // Só acompanha quem a escondeu: abrir a seção não redesenha o painel inteiro.
  const [contextOpen] = useContextOpen(detailLayout.hidden.includes("usage") ? taskId : undefined);
  const visible = detailLayout.order.filter(id => content[id] && (!detailLayout.hidden.includes(id) || (id === "usage" && contextOpen)));
  return (
    <div className="flex flex-col divide-y divide-[var(--av-border-subtle)] px-4 [&>*]:py-3">
      {detailIdentity && identity}
      {visible.map(id => <Fragment key={id}>{content[id]}</Fragment>)}
      {taskId && <PluginTaskDetails task={taskId} />}
      {!visible.length && !pluginDetails.length &&
        <p className="text-muted-fg text-xs">{t("details.empty")}</p>}
      {children}
    </div>
  );
}
