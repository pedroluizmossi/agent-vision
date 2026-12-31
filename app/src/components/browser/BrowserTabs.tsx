import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { CheckIcon, ChevronDownIcon, GlobeIcon, LoaderCircleIcon, PanelLeftCloseIcon, PanelLeftOpenIcon, PinIcon, PlusIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator } from "@ui-sdk/react/menu";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Tabs, TabsList, TabsTab } from "@ui-sdk/react/tabs";
import { PlainButton } from "@/components/PlainButton";
import { middleClickClose, TAB_BUTTON_CLASS, TAB_CLOSE_CLASS, wheelSideways } from "@/components/TabStrip";
import { useOverflow } from "@/hooks/use-overflow";
import { AGENT_BRAND } from "@/lib/brands";
import type { BrowserTabsPlace } from "@/lib/browser-address";
import { type BrowserTab, callBrowser, isBlank, useImageUrl } from "@/lib/browser-plugin";
import { browserTabs, groupTabs, nextAfter, ownerOf, type TabGroup, useBrowserArrangement } from "@/lib/browser-tabs";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { startTabDrag, type TabDrag } from "@/lib/tab-drag";
import { taskTitle } from "@/lib/task-actions";
import { useFlip } from "@/lib/use-flip";
import { usePointerDrag } from "@/lib/use-pointer-drag";

/** Botão de ícone da barra: sem borda, com fundo só sob o ponteiro. */
export const BAR_BUTTON =
  "text-muted-fg enabled:hover:text-fg enabled:hover:bg-[var(--av-hover-surface)] grid size-7 shrink-0 place-items-center border-0 bg-transparent p-0 shadow-none";

export function useTabName() {
  const { t } = useTranslation();
  return (tab: BrowserTab) => isBlank(tab) ? t("nativeBrowser.newTab") : tab.title || tab.url;
}

const firstLine = (text: string) => text.split("\n", 1)[0]!;

interface BrowserTabsProps {
  pluginId: string;
  tabs: BrowserTab[];
  loading: boolean;
  place: BrowserTabsPlace;
  onPlace: (place: BrowserTabsPlace) => void;
  onSelect: (id: string) => void;
  /** `next` é a que fica à vista, quando a atual fecha. */
  onClose: (ids: string[], next?: string) => void;
  onNewTab: (url?: string) => void;
}

/** As abas do Navegador, em cima ou numa coluna. As dos agents ficam depois das do usuário; na coluna, cada tarefa tem o seu grupo. */
export function BrowserTabs({ pluginId, tabs, loading, place, onPlace, onSelect, onClose, onNewTab }: BrowserTabsProps) {
  const { t } = useTranslation();
  const { order, pinned, closed } = useBrowserArrangement();
  const side = place !== "top";
  const listed = tabs.map((tab) => tab.id).join("\n");
  useEffect(() => browserTabs.see(listed ? listed.split("\n") : []), [listed]);
  const groups = groupTabs(tabs, order, pinned);
  const shown = groups.flatMap((group) => group.tabs);
  const ids = shown.map((tab) => tab.id);
  const active = shown.find((tab) => tab.active)?.id;

  const bar = useRef<HTMLDivElement | null>(null);
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const { ref: overflowRef, ...overflow } = useOverflow();
  const setBar = useCallback((el: HTMLDivElement | null) => {
    bar.current = el;
    flip(el);
    overflowRef(el);
    if (!side) wheelSideways(el);
  }, [flip, overflowRef, side]);
  useEffect(() => {
    bar.current?.querySelector("[role=tab][aria-selected=true]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active, side]);

  const close = (closing: BrowserTab[]) => {
    if (!closing.length) return;
    browserTabs.remember(closing);
    const gone = closing.map((tab) => tab.id);
    onClose(gone, nextAfter(shown, gone));
  };
  const reopen = () => {
    const last = browserTabs.takeClosed();
    if (last) onNewTab(last.url);
  };

  const dragging = useRef<TabDrag | null>(null);
  const finish = (commit: ((target: string) => void) | null) => {
    dragging.current?.end(commit);
    dragging.current = null;
  };
  const drag = usePointerDrag<string>({
    grab: (event) => {
      const handle = (event.target as Element).closest<HTMLElement>('[role="tab"]');
      const item = handle?.closest<HTMLElement>("[data-tab-key]")?.dataset.tabKey;
      return handle && item ? { handle, item } : null;
    },
    start: (id, point) => {
      // Cada aba anda só no próprio grupo: de quem ela é não muda com o arraste.
      const peers = groups.find((group) => group.tabs.some((tab) => tab.id === id))?.tabs.map((tab) => tab.id) ?? [];
      dragging.current = bar.current && startTabDrag(bar.current, id, peers, side ? point.fromY : point.fromX, side ? "y" : "x");
    },
    move: (_, point) => dragging.current?.move(side ? point.y : point.x),
    drop: (id) => finish((target) => browserTabs.move(ids, id, target)),
    cancel: () => finish(null),
  });
  // Uma aba abriu, fechou ou mudou de grupo no meio do arraste: as medidas não valem mais.
  const layout = place + "\n" + groups.map((group) => group.key + ":" + group.tabs.map((tab) => tab.id).join()).join("\n");
  const { cancel } = drag;
  useEffect(() => cancel, [layout]); // eslint-disable-line react-hooks/exhaustive-deps

  const slim = place === "icons";
  const hideSlim = slim ? "hidden" : side && "@max-[40rem]/browser:hidden";
  const item = (tab: BrowserTab, group: TabGroup) => (
    <TabItem key={tab.id} pluginId={pluginId} tab={tab} group={group} side={side} slim={slim} hideSlim={hideSlim} loading={!!tab.loading || (tab.active && loading)}
      shown={shown} pinned={pinned} canReopen={closed.length > 0} onClose={close} onReopen={reopen} />
  );
  const newTab = (
    <Button aria-label={t("nativeBrowser.newTab")} title={t("nativeBrowser.newTab")} className={BAR_BUTTON} onClick={() => onNewTab()}>
      <PlusIcon aria-hidden className="size-4" />
    </Button>
  );
  const firstTask = groups.findIndex((group) => group.task);

  return (
    <div className={side
      ? cx("flex shrink-0 flex-col border-e border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))]", slim ? "w-11" : "w-48 @max-[40rem]/browser:w-11")
      : "flex min-w-0 shrink-0 items-center gap-1 border-b border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))] px-2 py-1"}>
      {side && (
        <div className={cx("flex shrink-0 items-center gap-0.5 px-2 pt-1.5", slim ? "flex-col" : "@max-[40rem]/browser:flex-col")}>
          {/* Estreito, o painel já mostra só os ícones: o botão não faria nada. */}
          <Button aria-label={t(slim ? "nativeBrowser.expand" : "nativeBrowser.collapse")} title={t(slim ? "nativeBrowser.expand" : "nativeBrowser.collapse")}
            className={cx(BAR_BUTTON, "@max-[40rem]/browser:hidden")} onClick={() => onPlace(slim ? "side" : "icons")}>
            {slim ? <PanelLeftOpenIcon aria-hidden className="size-4" /> : <PanelLeftCloseIcon aria-hidden className="size-4" />}
          </Button>
          {newTab}
        </div>
      )}
      {/* As setas só movem o foco: escolher troca a página. */}
      <Tabs key={side ? "side" : "top"} value={active ?? null} activation="manual" orientation={side ? "vertical" : "horizontal"} className="contents"
        onValueChange={(id) => { if (id && id !== active) onSelect(id); }}>
        <TabsList ref={setBar} {...drag.props} aria-label={t("nativeBrowser.tabs")}
          data-more-start={!side && overflow.start ? "" : undefined} data-more-end={!side && overflow.end ? "" : undefined}
          className={side
            ? "flex min-h-0 flex-1 flex-col items-stretch gap-0.5 overflow-x-hidden overflow-y-auto border-0 px-1.5 py-1"
            : "av-tab-bar flex min-w-0 scroll-px-8 items-center gap-0.5 overflow-x-auto border-0 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"}>
          {groups.map((group, at) => side ? (
            <div key={group.key} role="presentation" className="flex flex-col gap-0.5">
              {/* Só ícones: no lugar do nome do grupo, uma linha. */}
              {at > 0 && <span aria-hidden className={cx("bg-line mx-1 my-1 h-px", slim ? "block" : "hidden @max-[40rem]/browser:block")} />}
              <GroupName group={group} className={hideSlim} />
              {group.tabs.map((tab) => item(tab, group))}
            </div>
          ) : (
            <div key={group.key} role="presentation" className="contents">
              {at > 0 && at === firstTask && <span aria-hidden className="bg-line mx-1 h-4 w-px shrink-0" />}
              {group.tabs.map((tab) => item(tab, group))}
            </div>
          ))}
        </TabsList>
      </Tabs>
      {!side && newTab}
      {!side && shown.length > 1 && <TabMenu pluginId={pluginId} tabs={shown} onPick={onSelect} />}
    </div>
  );
}

function GroupName({ group, className }: { group: TabGroup; className?: string | false }) {
  const { t } = useTranslation();
  const task = useTask(group.task ?? "").data;
  const name = group.task ? (task ? firstLine(taskTitle(task)) : group.task.slice(0, 8)) : t(group.key === "pinned" ? "nativeBrowser.pinned" : "nativeBrowser.mine");
  return <span aria-hidden title={name} className={cx("text-muted-fg truncate px-2 pt-1.5 pb-0.5 text-xs", className)}>{name}</span>;
}

interface TabItemProps {
  pluginId: string;
  tab: BrowserTab;
  group: TabGroup;
  side: boolean;
  slim: boolean;
  /** Esconde o que não cabe na coluna de ícones. */
  hideSlim?: string | false;
  loading: boolean;
  shown: BrowserTab[];
  pinned: readonly string[];
  canReopen: boolean;
  onClose: (tabs: BrowserTab[]) => void;
  onReopen: () => void;
}

function TabItem({ pluginId, tab, group, side, slim, hideSlim, loading, shown, pinned, canReopen, onClose, onReopen }: TabItemProps) {
  const { t } = useTranslation();
  const name = useTabName()(tab);
  const owner = ownerOf(tab);
  const isPinned = pinned.includes(tab.id);
  const small = isPinned && !side;
  const at = group.tabs.indexOf(tab);
  const free = (tabs: BrowserTab[]) => tabs.filter((other) => other.id !== tab.id && !pinned.includes(other.id));
  const others = free(shown);
  const after = free(shown.slice(shown.indexOf(tab) + 1));
  const step = (delta: -1 | 1) => {
    const target = group.tabs[at + delta];
    return (
      <MenuItem disabled={!target} onSelect={() => { if (target) browserTabs.move(shown.map((other) => other.id), tab.id, target.id); }}>
        {t(delta < 0 ? (side ? "nativeBrowser.moveUp" : "tabs.moveLeft") : (side ? "nativeBrowser.moveDown" : "tabs.moveRight"))}
      </MenuItem>
    );
  };
  return (
    <Menu>
      <MenuContextTrigger className="contents" aria-label={t("tabs.options", { title: name })}>
        <div data-tab-key={tab.id} data-flip-id={tab.id} {...(isPinned ? {} : middleClickClose(() => onClose([tab])))}
          className={cx("group/tab @container/tab relative flex items-center data-dragging:z-10 data-dragging:rounded-sm data-dragging:bg-[var(--av-surface,var(--ui-background))] data-dragging:shadow-md",
            side ? "w-full shrink-0" : small ? "w-8 shrink-0" : tab.active ? "w-40 min-w-28 shrink" : "w-40 min-w-8 shrink")}>
          <TabsTab value={tab.id} aria-label={name} title={name}
            className={cx(TAB_BUTTON_CLASS, "mb-0 h-7 w-full max-w-none min-w-0 shrink cursor-pointer justify-start border-0 py-0 font-normal select-none",
              // Só o ícone: o espaço do × o espremeria até sumir.
              small || slim ? "pe-2!" : side && "@max-[40rem]/browser:pe-2!",
              side && "aria-selected:shadow-[inset_2px_0_0_var(--ui-primary)] data-[selected]:shadow-[inset_2px_0_0_var(--ui-primary)]")}>
            {loading
              ? <LoaderCircleIcon aria-hidden className="size-4 shrink-0 animate-spin motion-reduce:animate-none" />
              : <SiteIcon pluginId={pluginId} tab={tab} />}
            {!small && <span className={cx("truncate", hideSlim)}>{name}</span>}
          </TabsTab>
          {owner && <TabOwner taskId={owner} />}
          {isPinned ? side && <PinIcon aria-hidden className={cx("text-muted-fg pointer-events-none absolute end-2 size-3", hideSlim)} /> : (
            <PlainButton aria-label={t("nativeBrowser.closeTab", { title: name })} title={t("tabs.close")} onClick={() => onClose([tab])}
              // Encolhida até o ícone, a aba não tem onde pôr o ×: um clique nela a fecharia sem querer.
              className={cx(TAB_CLOSE_CLASS, "size-5", !tab.active && "@max-[4rem]/tab:hidden", hideSlim)}>
              <XIcon aria-hidden className="size-3.5" />
            </PlainButton>
          )}
        </div>
      </MenuContextTrigger>
      <MenuContent className="min-w-48">
        <MenuItem onSelect={() => browserTabs.togglePin(tab.id)}>{t(isPinned ? "tabs.unpin" : "tabs.pin")}</MenuItem>
        {step(-1)}
        {step(1)}
        <MenuSeparator />
        <MenuItem disabled={isPinned} onSelect={() => onClose([tab])}>{t("tabs.close")}</MenuItem>
        <MenuItem disabled={!others.length} onSelect={() => onClose(others)}>{t("tabs.closeOthers")}</MenuItem>
        <MenuItem disabled={!after.length} onSelect={() => onClose(after)}>{t(side ? "nativeBrowser.closeBelow" : "tabs.closeRight")}</MenuItem>
        <MenuSeparator />
        <MenuItem disabled={!canReopen} onSelect={onReopen}>{t("tabs.reopenAction")}</MenuItem>
      </MenuContent>
    </Menu>
  );
}

/** Todas as abas, com busca: o caminho para as que encolheram até o ícone. */
function TabMenu({ pluginId, tabs, onPick }: { pluginId: string; tabs: BrowserTab[]; onPick: (id: string) => void }) {
  const { t } = useTranslation();
  const name = useTabName();
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger aria-label={t("nativeBrowser.allTabs")} title={t("nativeBrowser.allTabs")}
        className={cx(BAR_BUTTON, "ms-auto w-auto grid-flow-col gap-0.5 px-1.5 text-xs tabular-nums")}>
        {tabs.length}<ChevronDownIcon aria-hidden className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="w-[min(24rem,90vw)]">
        <PopoverTitle className="sr-only">{t("nativeBrowser.allTabs")}</PopoverTitle>
        <Command filter="contains" onAction={(id) => {
          setOpen(false);
          onPick(id);
        }}>
          <CommandInput aria-label={t("tabs.listSearch")} placeholder={t("tabs.listSearch")} />
          <CommandEmpty>{t("tabs.listEmpty")}</CommandEmpty>
          <CommandList aria-label={t("nativeBrowser.tabs")}>
            {tabs.map((tab) => (
              <CommandItem key={tab.id} value={tab.id} label={name(tab)} aria-current={tab.active ? "page" : undefined}>
                <SiteIcon pluginId={pluginId} tab={tab} />
                <span className="min-w-0 flex-1 truncate text-sm">{name(tab)}</span>
                {tab.active && <CheckIcon aria-hidden className="text-primary size-3.5 shrink-0" />}
              </CommandItem>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

function SiteIcon({ pluginId, tab }: { pluginId: string; tab: BrowserTab }) {
  // No modo web a aba vem sem o campo, e quem sabe o ícone é a página.
  const ask = tab.icon === undefined && tab.active && !isBlank(tab);
  const origin = /^https?:\/\/[^/]+/.exec(tab.url)?.[0];
  const asked = useQuery({
    queryKey: ["browser-icon", pluginId, origin],
    queryFn: async () => (await callBrowser<{ icon?: string | null }>(pluginId, "app_icon", { id: tab.id })).icon ?? null,
    enabled: ask,
    staleTime: Infinity,
    retry: false,
  });
  const [, mime = "image/png", data] = /^data:(image\/[\w.+-]+)[^,]*;base64,(.+)$/.exec(tab.icon ?? asked.data ?? "") ?? [];
  const url = useImageUrl(data, mime);
  return url
    ? <img src={url} alt="" draggable={false} className="size-4 max-w-none shrink-0" />
    : <GlobeIcon aria-hidden className="size-4 shrink-0 opacity-80" />;
}

/** O ponto no canto do ícone do site: a aba é de uma tarefa. Na cor do agent e pulsando, ela está em uso. */
function TabOwner({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const { browserPresence } = useUserSettings();
  const task = useTask(taskId).data;
  const label = t("nativeBrowser.usedBy", { task: task ? firstLine(taskTitle(task)) : taskId.slice(0, 8) });
  const working = browserPresence && task?.status === "running";
  return (
    <span role="img" aria-label={label} title={label} data-brand={task ? AGENT_BRAND[task.agent] : undefined}
      className="rounded-pill absolute start-[1.125rem] bottom-0.5 grid size-2.5 place-items-center bg-[var(--av-chrome,var(--ui-background))]">
      <span className={cx("rounded-pill size-1.5", working ? "bg-brand av-browser-working" : "bg-muted-fg")} />
    </span>
  );
}
