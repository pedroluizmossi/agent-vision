import { type ReactNode, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowLeftIcon, ArrowRightIcon, BotIcon, CheckIcon, EllipsisVerticalIcon, GlobeIcon, LoaderCircleIcon, MessageSquarePlusIcon, MonitorSmartphoneIcon, PlusIcon, RotateCwIcon,
  CodeXmlIcon, SquareDashedMousePointerIcon, SquareIcon, VideoIcon, XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { type BrowserTab, callBrowser, type DeviceSize, isBlank, usePicker, useImageUrl, useRecorder, useVisits } from "@/lib/browser-plugin";
import { AGENT_SHORT_LABEL } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { consumePendingSidePanelPayload, getActiveCompose, resultItem, subscribeMcpAppUpdates, usePluginPanel } from "@/lib/mcp-apps";
import { useUserSettings } from "@/lib/settings-context";
import { taskTitle } from "@/lib/task-actions";
import { AddressBar } from "./AddressBar";
import { PickBar } from "./PickBar";
import { RecordingBar } from "./RecordingBar";
import { StartPage } from "./StartPage";
import { PlainButton } from "@/components/PlainButton";

export type BrowserStep = "back" | "forward" | "reload" | "stop";

const DEVICES: Record<string, DeviceSize> = { mobile: [390, 844], tablet: [820, 1180], desktop: [1440, 900] };

interface BrowserChromeProps {
  pluginId: string;
  tabs: BrowserTab[];
  /** A página da aba ativa está carregando. */
  loading: boolean;
  canBack: boolean;
  canForward: boolean;
  error?: string;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onNewTab: () => void;
  onNavigate: (target: { url: string } | { action: BrowserStep }) => void;
  /** Abre as DevTools da aba. Só a página da janela tem. */
  onDevtools?: (id: string) => void;
  /** Começou ou terminou de apontar um elemento. */
  onPicking?: (picking: boolean) => void;
  onError: (message: string) => void;
  /** O lugar da página. Numa aba vazia, a tela inicial entra no lugar dele. */
  children: ReactNode;
}

/** A barra do Navegador, a mesma nos dois modos: a página da janela (Tauri) e as imagens do Chrome sem janela. */
export function BrowserChrome(props: BrowserChromeProps) {
  const { pluginId, tabs, loading, canBack, canForward, error, onSelect, onClose, onNewTab, onNavigate, onDevtools, onPicking, onError, children } = props;
  const { t } = useTranslation();
  const active = tabs.find((tab) => tab.active);
  const blank = isBlank(active);
  const address = blank ? "" : active!.url;
  const name = (tab: BrowserTab) => isBlank(tab) ? t("nativeBrowser.newTab") : tab.title || tab.url;
  const { browserPresence } = useUserSettings();
  // A que chegou por último. Só ela: uma aba com duas tarefas é uma escolha explícita e rara.
  const worker = useTask((browserPresence && active?.tasks?.at(-1)) || "").data ?? null;
  const working = worker?.status === "running";
  const picker = usePicker(pluginId, onError);
  const picking = picker.picking !== null;
  const recorder = useRecorder(pluginId, tabs, onError);
  useVisits(pluginId, tabs);
  useFollow(pluginId, tabs, onSelect);
  // A linha da conversa oferece ver a página do agent quando a aba à vista é outra.
  usePluginPanel(pluginId, active?.id);

  // Trocar de aba ou de página desiste de apontar.
  const cancel = useRef(picker.cancel);
  cancel.current = picker.cancel;
  const activeId = active?.id;
  useEffect(() => () => cancel.current(), [activeId]);
  const report = useRef(onPicking);
  report.current = onPicking;
  useEffect(() => report.current?.(picking), [picking]);

  const go = (url: string) => onNavigate({ url });
  const send = () => {
    if (!active) return;
    const compose = getActiveCompose();
    if (compose) compose.insert(t("nativeBrowser.reference", { title: name(active), url: active.url, tab: active.id }));
    else toast.error(t("nativeBrowser.noConversationPage"));
  };
  const step = (action: BrowserStep, Icon: typeof XIcon, enabled: boolean) => (
    <Button aria-label={t(`nativeBrowser.${action}`)} title={t(`nativeBrowser.${action}`)} disabled={!enabled} className="px-1.5" onClick={() => onNavigate({ action })}>
      <Icon aria-hidden className="size-3.5" />
    </Button>
  );

  return (
    <section className="flex h-full min-h-0 flex-col" aria-label={t("nativeBrowser.label")}>
      <div className="border-line bg-muted/40 flex items-center gap-1 overflow-x-auto border-b px-2 pt-1.5">
        {tabs.map((tab) => (
          <div key={tab.id} className={cx("flex max-w-48 shrink-0 items-center rounded-t-md border border-b-0 text-xs",
            tab.active ? "border-line bg-bg text-fg" : "text-muted-fg border-transparent")}>
            <PlainButton aria-pressed={tab.active} title={name(tab)} className="flex min-w-0 items-center gap-1.5 px-2 py-1.5"
              onClick={() => onSelect(tab.id)}>
              {tab.loading || (tab.active && loading)
                ? <LoaderCircleIcon aria-hidden className="size-3 shrink-0 animate-spin motion-reduce:animate-none" />
                : <SiteIcon pluginId={pluginId} tab={tab} />}
              <span className="truncate">{name(tab)}</span>
            </PlainButton>
            {!!tab.tasks?.length && <TabOwner taskId={tab.tasks.at(-1)!} />}
            <PlainButton aria-label={t("nativeBrowser.closeTab", { title: name(tab) })} className="hover:text-fg pr-1.5"
              onClick={() => onClose(tab.id)}>
              <XIcon aria-hidden className="size-3" />
            </PlainButton>
          </div>
        ))}
        <Button aria-label={t("nativeBrowser.newTab")} title={t("nativeBrowser.newTab")} className="mb-1 border-transparent bg-transparent px-1.5 shadow-none"
          onClick={onNewTab}>
          <PlusIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      <div className="border-line flex items-center gap-1 border-b px-2 py-1.5">
        {step("back", ArrowLeftIcon, canBack)}
        {step("forward", ArrowRightIcon, canForward)}
        {loading ? step("stop", XIcon, true) : step("reload", RotateCwIcon, !blank)}
        <AddressBar key={activeId} pluginId={pluginId} address={address} onGo={go} />
        <Button aria-label={t("nativeBrowser.pick")} title={t("nativeBrowser.pick")} aria-pressed={picking} disabled={blank}
          className={cx("px-1.5", picking && "bg-primary text-primary-fg border-primary")}
          onClick={() => (picking ? picker.cancel() : active && picker.start(active.id))}>
          <SquareDashedMousePointerIcon aria-hidden className="size-3.5" />
        </Button>
        <DeviceMenu size={active?.device ?? null} disabled={blank} onChange={(size) => {
          if (!active) return;
          callBrowser(pluginId, "app_device", { id: active.id, ...(size && { width: size[0], height: size[1] }) })
            .catch((e: unknown) => onError(e instanceof Error ? e.message : String(e)));
        }} />
        {(recorder.tab || recorder.busy) && (
          <Button aria-label={t("nativeBrowser.recordStop")} title={t("nativeBrowser.recordStop")} disabled={recorder.busy} className="text-failed border-failed px-1.5"
            onClick={() => void recorder.stop()}>
            {recorder.busy
              ? <LoaderCircleIcon aria-hidden className="size-3.5 animate-spin motion-reduce:animate-none" />
              : <SquareIcon aria-hidden className="size-3.5 animate-pulse" />}
          </Button>
        )}
        <Menu>
          <MenuTrigger aria-label={t("nativeBrowser.more")} title={t("nativeBrowser.more")} disabled={blank} className="px-1.5">
            <EllipsisVerticalIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
          <MenuContent className="min-w-56">
            <MenuItem onSelect={send}><MessageSquarePlusIcon aria-hidden className="size-3.5" />{t("nativeBrowser.send")}</MenuItem>
            <MenuItem disabled={!!recorder.tab || recorder.busy} onSelect={() => { if (active) void recorder.start(active.id); }}>
              <VideoIcon aria-hidden className="size-3.5" />{t("nativeBrowser.record")}
            </MenuItem>
            {onDevtools && (
              <MenuItem onSelect={() => { if (active) onDevtools(active.id); }}><CodeXmlIcon aria-hidden className="size-3.5" />{t("nativeBrowser.devtools")}</MenuItem>
            )}
          </MenuContent>
        </Menu>
      </div>
      {picking && <p role="status" className="border-line bg-muted/40 border-b px-3 py-1.5 text-xs">{t("nativeBrowser.picking")}</p>}
      {picker.picked && <PickBar key={picker.picked.element.selector} picked={picker.picked} onDone={picker.clear} />}
      {recorder.done && <RecordingBar key={recorder.done.recording.name} {...recorder.done} onDone={recorder.clear} />}
      {error && <p role="alert" className="text-failed border-line border-b px-3 py-1.5 text-xs wrap-anywhere">{error}</p>}
      {/* Fica também com a tarefa parada: sumindo, mudaria o tamanho da página a cada turno. */}
      {worker && (
        <div data-brand={AGENT_BRAND[worker.agent]} className="border-line flex h-9 items-center gap-2 border-b px-3 text-xs">
          <BotIcon aria-hidden className={cx("size-3.5 shrink-0", working ? "text-brand" : "text-muted-fg")} />
          <span role="status" className={cx("min-w-0 truncate", !working && "text-muted-fg")} title={taskTitle(worker)}>
            {t(working ? "nativeBrowser.working" : "nativeBrowser.workedHere", { agent: AGENT_SHORT_LABEL[worker.agent], task: taskTitle(worker).split("\n", 1)[0] })}
          </span>
          {working && (
            <ActionButton id="task.cancel" target={{ kind: "task", task: worker }} label={t("nativeBrowser.stopAgent")}
              hint={t("nativeBrowser.stopAgentHint", { task: taskTitle(worker).split("\n", 1)[0] })} className="text-failed ms-auto h-7 shrink-0 px-2 text-xs" />
          )}
        </div>
      )}
      {blank ? <StartPage pluginId={pluginId} onGo={go} /> : (
        // Em volta da página, e não dentro: não some quando ela troca, não sai nas capturas, e nenhum site o imita. O espaço dele fica
        // reservado enquanto a aba for de uma tarefa.
        <div data-brand={worker ? AGENT_BRAND[worker.agent] : undefined} data-working={working || undefined}
          className={cx("relative flex min-h-0 flex-1 flex-col", worker && "p-1.5")}>
          {working && <span aria-hidden data-slot="browser-halo" className="av-browser-halo av-browser-working pointer-events-none absolute inset-0" />}
          {children}
        </div>
      )}
    </section>
  );
}

/**
 * O painel vai para a aba do cartão que o usuário abriu. Com a preferência ligada, segue também a aba que o agent da conversa aberta
 * acabou de abrir; a das outras conversas fica só na lista.
 */
function useFollow(pluginId: string, tabs: BrowserTab[], onSelect: (id: string) => void) {
  const { browserFollow } = useUserSettings();
  const latest = useRef({ onSelect, browserFollow });
  latest.current = { onSelect, browserFollow };
  const [wanted, setWanted] = useState<string>();
  useEffect(() => {
    const pending = resultItem(consumePendingSidePanelPayload(pluginId));
    if (pending) setWanted(pending);
    return subscribeMcpAppUpdates("plugin", pluginId, {
      panel: true,
      deliver: (result, from) => {
        const id = resultItem(result);
        if (id && (!from || latest.current.browserFollow && from === getActiveCompose()?.taskId)) setWanted(id);
      },
    });
  }, [pluginId]);
  // A lista pode chegar depois do pedido.
  const listed = tabs.find((tab) => tab.id === wanted);
  const shown = listed?.active;
  useEffect(() => {
    if (!wanted || shown === undefined) return;
    if (!shown) latest.current.onSelect(wanted);
    setWanted(undefined);
  }, [wanted, shown]);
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
    ? <img src={url} alt="" className="size-3.5 shrink-0" />
    : <GlobeIcon aria-hidden className="size-3 shrink-0" />;
}

function TabOwner({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const { browserPresence } = useUserSettings();
  const task = useTask(taskId).data;
  const label = t("nativeBrowser.usedBy", { task: task ? taskTitle(task).split("\n", 1)[0] : taskId.slice(0, 8) });
  const working = browserPresence && task?.status === "running";
  return (
    <span role="img" aria-label={label} title={label} data-brand={task ? AGENT_BRAND[task.agent] : undefined}
      className={cx("shrink-0 pr-1", working && "text-brand av-browser-working")}>
      <BotIcon aria-hidden className="size-3" />
    </span>
  );
}

function DeviceMenu({ size, disabled, onChange }: { size: DeviceSize | null; disabled: boolean; onChange: (size: DeviceSize | null) => void }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const current = size ? Object.keys(DEVICES).find((key) => DEVICES[key][0] === size[0] && DEVICES[key][1] === size[1]) ?? "" : "auto";
  const label = size ? t("nativeBrowser.deviceNow", { width: size[0], height: size[1] }) : t("nativeBrowser.device");
  return (
    <Menu open={open} onOpenChange={setOpen}>
      <MenuTrigger aria-label={label} title={label} disabled={disabled} className={cx("px-1.5", size && "border-primary text-primary")}>
        <MonitorSmartphoneIcon aria-hidden className="size-3.5" />
      </MenuTrigger>
      <MenuContent className="min-w-52">
        <MenuRadioGroup value={current} onValueChange={(value) => {
          // Fecha já: a página da janela só volta quando nada está por cima dela.
          setOpen(false);
          onChange(DEVICES[value] ?? null);
        }}>
          {["auto", ...Object.keys(DEVICES)].map((key) => (
            <MenuRadioItem key={key} value={key}>
              {/* O desenho padrão é um `data:`, que a CSP do app desktop barra. */}
              <MenuItemIndicator><CheckIcon aria-hidden className="size-3.5" /></MenuItemIndicator>
              {t(`nativeBrowser.device.${key}`)}
              {DEVICES[key] && <span className="text-muted-fg ms-auto text-xs tabular-nums">{DEVICES[key].join(" × ")}</span>}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
