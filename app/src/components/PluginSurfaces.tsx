import { NewChatForm } from "./NewChatForm";
import { panel } from "@/lib/bottom-panel";
import { projectOf } from "@/lib/projects";
import { useProjects } from "@/lib/daemon";
import { createContext, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { MenuItem } from "@ui-sdk/react/menu";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { Drawer, DrawerBackdrop, DrawerClose, DrawerContent, DrawerTitle, DrawerTrigger } from "@ui-sdk/react/drawer";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { api } from "@/api";
import { count } from "@/lib/format";
import { cx } from "@/lib/cx";
import type { WorkspaceUpdate } from "@/lib/task-workspace";
import { usePlugins } from "@/lib/plugins";
import { PluginPanel, surfaceKey, type PanelContext } from "./PluginActions";
import { ComposeContext, type ComposeTarget } from "./PluginCompose";
import { pluginIcons } from "./PluginWindows";

export function useContributions(location: "chat" | "dashboard" | "message", enabled = true) {
  const plugins = usePlugins(enabled);
  return useMemo(() => (enabled ? plugins.data ?? [] : []).flatMap((p) => p.status !== "enabled" ? [] :
    (p.actions ?? []).filter((a) => a.location === location).map((a) => ({
      ...a, plugin: p.id, key: `plugin.${p.id}/${a.id}` as const, Icon: pluginIcons[a.icon ?? "puzzle"],
      screen: p.actions?.find((s) => s.location === "screen")?.id,
    }))), [plugins.data, enabled, location]);
}

type Item = ReturnType<typeof useContributions>[number];

function useSurface(item: Item, context: PanelContext, task?: string, open = true, inline = false) {
  return useQuery({
    queryKey: surfaceKey(item.plugin, item.id, task, context.project_id),
    queryFn: () => api.pluginAction(item.plugin, item.id, task, true, undefined, context),
    enabled: open || !!item.badge,
    // O painel aberto por cima não se atualiza sozinho; o que fica sempre à vista, sim.
    refetchInterval: open && context.surface === "chat" && !inline ? false : 30_000,
    refetchOnWindowFocus: context.surface === "dashboard" || !open,
    retry: false, gcTime: 0,
  });
}

export function PluginWidget({ item }: { item: Item }) {
  const { t } = useTranslation();
  const panel = useSurface(item, { surface: "dashboard" });
  return <section aria-label={item.label} className="min-w-0 space-y-3 rounded-lg border border-line bg-surface p-4">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h2 className="flex min-w-0 items-center gap-2 text-base font-semibold">
        <item.Icon aria-hidden className="size-4 shrink-0 text-primary" />{item.label}
      </h2>
      {item.screen && <Link className="text-xs text-primary" to="/plugins/$pluginId/$screenId"
        params={{ pluginId: item.plugin, screenId: item.screen }}>{t("plugins.seeAll")}</Link>}
    </div>
    {panel.data && <PluginPanel plugin={item.plugin} action={item.id} data={panel.data} screen context={{ surface: "dashboard" }} />}
    {panel.isError && <p className="text-failed">{panel.error.message || t("plugins.loadError")}</p>}
  </section>;
}

type ChatProps = ComposeTarget & { task?: string; project?: string };
export function PluginChat(props: ChatProps) {
  const items = useContributions("chat");
  return items.map((item) => <ChatPanel key={item.key} item={item} {...props} />);
}

/** A peça de um plugin na conversa: um botão que abre o painel ou, acima do campo, o painel aberto ali mesmo. */
export function PluginChatPiece({ id, inline, ...props }: ChatProps & { id: string; inline: boolean }) {
  const item = useContributions("chat").find((other) => other.key === id);
  if (!item) return null;
  return inline ? <InlinePanel item={item} {...props} /> : <ChatPanel item={item} {...props} />;
}

function InlinePanel({ item, task, project, insert, submit }: ChatProps & { item: Item }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(true);
  const context = { surface: "chat", project_id: project } as const;
  const panel = useSurface(item, context, task, open, true);
  const badge = item.badge ? panel.data?.badge : null;
  // `data-plugin-panel`: Esc e os atalhos do campo não valem com o foco num controle do plugin.
  return <section aria-label={item.label} data-plugin-panel className="border-line rounded-md border text-sm">
    <Collapsible open={open} onOpenChange={setOpen}>
      <CollapsibleTrigger className="w-full px-3 py-1.5 text-xs">
        <item.Icon aria-hidden className="size-3.5 shrink-0 text-primary" />
        <span className="min-w-0 flex-1 truncate text-left">{item.label}</span>
        {badge != null && <span className="rounded-pill bg-primary/10 px-1.5 text-primary tabular-nums">{count(badge)}</span>}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="max-h-56 overflow-y-auto overscroll-y-contain px-3 pb-3">
          {panel.isError && <p className="text-failed">{panel.error.message || t("plugins.loadError")}</p>}
          {panel.data && <ComposeContext.Provider value={{ insert, submit }}>
            <PluginPanel plugin={item.plugin} action={item.id} task={task} data={panel.data} screen context={context} />
          </ComposeContext.Provider>}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  </section>;
}

function ChatPanel({ item, task, project, insert, submit }: ChatProps & { item: Item }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const context = { surface: "chat", project_id: project } as const;
  const panel = useSurface(item, context, task, open);
  const badge = item.badge ? panel.data?.badge : null;
  return <Drawer side="right" open={open} onOpenChange={setOpen}>
    <DrawerTrigger type="button" title={item.label} aria-label={item.label}
      className={cx("flex max-w-full items-center gap-1.5 text-sm", (!task || badge != null) && "w-fit px-3")}>
      <item.Icon aria-hidden className="size-4 shrink-0 text-primary" />
      {!task && <span className="truncate">{item.label}</span>}
      {badge != null && <span className="shrink-0 rounded-pill bg-primary/10 px-1.5 text-xs text-primary tabular-nums">{count(badge)}</span>}
    </DrawerTrigger>
    <DrawerBackdrop className="bg-fg/15" />
    <DrawerContent className="h-dvh w-[min(100vw,26rem)] max-w-full overflow-x-hidden overflow-y-auto bg-bg p-4 text-left text-fg">
      <div className="mb-4 flex items-center justify-between gap-2">
        <DrawerTitle>{item.label}</DrawerTitle>
        <DrawerClose>{t("shortcuts.close")}</DrawerClose>
      </div>
      {panel.isError && <p className="text-failed">{panel.error.message || t("plugins.loadError")}</p>}
      {panel.data && <ComposeContext.Provider value={{ insert: (value) => { insert(value); setOpen(false); }, submit }}>
        <PluginPanel plugin={item.plugin} action={item.id} task={task} data={panel.data} screen context={context}
          dismiss={() => setOpen(false)} />
      </ComposeContext.Provider>}
    </DrawerContent>
  </Drawer>;
}

type Capture = { item: Item; text: string };
const Messages = createContext<{ items: Item[]; capture: (value: Capture) => void } | null>(null);

const Draft = createContext<{ cwd: string; quote?: (text: string) => void }>({ cwd: "" });

// Não invalida as mensagens já renderizadas a cada tecla no campo de resposta.
export function MessageDraft({ cwd, update, children }: {
  cwd: string; update?: WorkspaceUpdate; children: ReactNode;
}) {
  const latest = useRef(update);
  latest.current = update;
  const editable = !!update;
  const value = useMemo(() => ({
    cwd,
    quote: editable ? (text: string) => latest.current?.((state) => ({
      ...state, message: [state.message.trimEnd(), text.replace(/^/gm, "> ")].filter(Boolean).join("\n\n") + "\n\n",
    })) : undefined,
  }), [cwd, editable]);
  return <Draft.Provider value={value}>{children}</Draft.Provider>;
}

export function MessageMenu({ text, children }: { text: string; children: ReactNode }) {
  const actions = useContext(Messages);
  const draft = useContext(Draft);
  const [chat, setChat] = useState<string>();
  return <>
    {chat !== undefined && <ChatFromMessage text={chat} cwd={draft.cwd} close={() => setChat(undefined)} />}
    <ActionMenu target={{ kind: "message", text, ...draft, copy: copyText, chat: () => setChat(text) }}
      extra={actions?.items.map((item) => <MenuItem key={item.key} onSelect={() => actions.capture({ item, text })}>
        <item.Icon aria-hidden className="size-3.5" />{item.label}
      </MenuItem>)}>
      {children}
    </ActionMenu>
  </>;
}

function ChatFromMessage({ text, cwd, close }: { text: string; cwd: string; close: () => void }) {
  const { t } = useTranslation();
  const [prompt, setPrompt] = useState(text);
  const project = projectOf(cwd, useProjects().data ?? []);
  return <Dialog open onOpenChange={(next) => { if (!next) close(); }}>
    <DialogBackdrop />
    <DialogContent className="modal-lg">
      <DialogTitle>{t("contextMenu.chat")}</DialogTitle>
      <NewChatForm input={{ prompt, setPrompt }} projectId={project?.id}
        onStarted={(task) => { close(); panel.openChat(task.id); }} />
    </DialogContent>
  </Dialog>;
}

export function MessageButtons({ text }: { text: string }) {
  const actions = useContext(Messages);
  return actions?.items.map((item) => <Button key={item.key} aria-label={item.label} title={item.label}
    className="size-7 border-transparent bg-transparent p-0 text-muted-fg shadow-none hover:text-primary"
    onClick={() => actions.capture({ item, text })}><item.Icon aria-hidden className="size-3.5" /></Button>);
}

export function MessageActions({ task, children }: { task?: string; children: ReactNode }) {
  const items = useContributions("message", !!task);
  const [draft, setDraft] = useState<Capture>();
  const value = useMemo(() => items.length ? { items, capture: setDraft } : null, [items]);
  return <Messages.Provider value={value}>
    {children}
    {task && draft && items.some((i) => i.key === draft.item.key) &&
      <CaptureDialog {...draft} task={task} close={() => setDraft(undefined)} />}
  </Messages.Provider>;
}

function CaptureDialog({ item, text, task, close }: Capture & { task: string; close: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [title, setTitle] = useState(Array.from(text.trim().split("\n")[0].replace(/\p{Cc}/gu, " ")).slice(0, 32).join(""));
  const [description, setDescription] = useState(text.slice(0, 1024));
  const tooLong = new TextEncoder().encode(title.trim()).length > 128;
  const save = useMutation({
    mutationFn: () => api.pluginAction(item.plugin, item.id, task, false,
      { id: "capture", values: { title, description } }, { surface: "message" }),
    onSuccess: (panel) => {
      for (const name of ["plugin-screen", "plugin-surface", "plugin-badge"])
        void client.invalidateQueries({ queryKey: [name, item.plugin] });
      toast.success(panel.text || t("plugins.captured"));
      close();
    },
  });
  return <Dialog open onOpenChange={(open) => { if (!open) close(); }}>
    <DialogBackdrop />
    <DialogContent className="modal-md max-h-[90dvh] space-y-3 overflow-y-auto">
      <DialogTitle>{item.label}</DialogTitle>
      <label className="grid gap-1">{t("plugins.captureTitle")}
        <Input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={128} />
      </label>
      <label className="grid gap-1">{t("plugins.captureExcerpt", { plugin: item.plugin })}
        <Textarea value={description} onChange={(e) => setDescription(e.target.value)} rows={6} maxLength={1024} />
      </label>
      {tooLong && <p role="alert" className="text-failed">{t("plugins.titleLimit")}</p>}
      {save.isError && <p role="alert" className="text-failed">{save.error.message}</p>}
      <div className="flex justify-end gap-2">
        <DialogClose>{t("shortcuts.close")}</DialogClose>
        <Button className="bg-primary text-primary-fg"
          onClick={() => save.mutate()} disabled={save.isPending || tooLong || !title.trim()}>{t("plugins.captureSave")}</Button>
      </div>
    </DialogContent>
  </Dialog>;
}
