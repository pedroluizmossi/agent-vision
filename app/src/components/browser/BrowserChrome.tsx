import { type ReactNode, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowLeftIcon, ArrowRightIcon, CheckIcon, EllipsisVerticalIcon, LoaderCircleIcon, MessageSquarePlusIcon, MonitorSmartphoneIcon, PanelLeftIcon, PanelTopIcon, RotateCwIcon,
  CodeXmlIcon, SquareDashedMousePointerIcon, SquareIcon, VideoIcon, XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { type BrowserTab, callBrowser, type DeviceSize, isBlank, usePicker, useRecorder, useVisits } from "@/lib/browser-plugin";
import { AGENT_SHORT_LABEL } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { consumePendingSidePanelPayload, getActiveCompose, resultItem, subscribeMcpAppUpdates, usePluginPanel } from "@/lib/mcp-apps";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { taskTitle } from "@/lib/task-actions";
import { AddressBar } from "./AddressBar";
import { BAR_BUTTON, BrowserTabs, useTabName } from "./BrowserTabs";
import { PickBar } from "./PickBar";
import { RecordingBar } from "./RecordingBar";
import { StartPage } from "./StartPage";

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
  /** Fecha as abas. `next`, quando vem, é a que passa a aparecer. */
  onClose: (ids: string[], next?: string) => void;
  onNewTab: (url?: string) => void;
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
  const name = useTabName();
  const { browserPresence, browserTabs: place } = useUserSettings();
  const update = useUpdateUserSettings();
  const side = place !== "top";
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
    <Button aria-label={t(`nativeBrowser.${action}`)} title={t(`nativeBrowser.${action}`)} disabled={!enabled} className={BAR_BUTTON} onClick={() => onNavigate({ action })}>
      <Icon aria-hidden className="size-4" />
    </Button>
  );
  const workerTitle = worker ? taskTitle(worker).split("\n", 1)[0] : "";

  return (
    // A página fica sempre no mesmo lugar da árvore: trocar o lugar das abas não a monta de novo.
    <section className={cx("@container/browser flex h-full min-h-0", side ? "flex-row" : "flex-col")} aria-label={t("nativeBrowser.label")}>
      <BrowserTabs pluginId={pluginId} tabs={tabs} loading={loading} place={place} onPlace={(browserTabs) => update({ browserTabs })}
        onSelect={onSelect} onClose={onClose} onNewTab={onNewTab} />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="flex shrink-0 items-center gap-0.5 border-b border-[var(--av-border-subtle)] px-2 py-1">
          {step("back", ArrowLeftIcon, canBack)}
          {step("forward", ArrowRightIcon, canForward)}
          {loading ? step("stop", XIcon, true) : step("reload", RotateCwIcon, !blank)}
          <div className="bg-muted/60 focus-within:outline-primary mx-1 flex min-w-0 flex-1 items-center rounded-md focus-within:outline-1">
            <AddressBar key={activeId} pluginId={pluginId} address={address} onGo={go} />
            {/* Fica também com a tarefa parada, para dizer de quem é a aba. */}
            {worker && (
              <div data-brand={AGENT_BRAND[worker.agent]} className={cx("me-1 flex h-5 shrink-0 items-center gap-1.5 rounded-sm px-1.5 text-xs", working ? "bg-brand/15" : "text-muted-fg")}
                title={t(working ? "nativeBrowser.working" : "nativeBrowser.workedHere", { agent: AGENT_SHORT_LABEL[worker.agent], task: workerTitle })}>
                <span aria-hidden className={cx("rounded-pill size-1.5 shrink-0", working ? "bg-brand av-browser-working" : "bg-muted-fg")} />
                <span role="status" className="sr-only">
                  {t(working ? "nativeBrowser.working" : "nativeBrowser.workedHere", { agent: AGENT_SHORT_LABEL[worker.agent], task: workerTitle })}
                </span>
                <span aria-hidden className="@max-[36rem]/browser:hidden">
                  {working ? t("nativeBrowser.workingShort", { agent: AGENT_SHORT_LABEL[worker.agent] }) : AGENT_SHORT_LABEL[worker.agent]}
                </span>
                {working && (
                  <ActionButton id="task.cancel" target={{ kind: "task", task: worker }} label={t("nativeBrowser.stopAgent")} noIcon
                    hint={t("nativeBrowser.stopAgentHint", { task: workerTitle })} className="text-fg h-5 shrink-0 border-0 bg-transparent px-1 text-xs font-medium shadow-none hover:underline" />
                )}
              </div>
            )}
          </div>
          <Button aria-label={t("nativeBrowser.pick")} title={t("nativeBrowser.pick")} aria-pressed={picking} disabled={blank}
            className={cx(BAR_BUTTON, picking && "bg-primary text-primary-fg enabled:hover:bg-primary enabled:hover:text-primary-fg")}
            onClick={() => (picking ? picker.cancel() : active && picker.start(active.id))}>
            <SquareDashedMousePointerIcon aria-hidden className="size-4" />
          </Button>
          <DeviceMenu size={active?.device ?? null} disabled={blank} onChange={(size) => {
            if (!active) return;
            callBrowser(pluginId, "app_device", { id: active.id, ...(size && { width: size[0], height: size[1] }) })
              .catch((e: unknown) => onError(e instanceof Error ? e.message : String(e)));
          }} />
          {(recorder.tab || recorder.busy) && (
            <Button aria-label={t("nativeBrowser.recordStop")} title={t("nativeBrowser.recordStop")} disabled={recorder.busy} className={cx(BAR_BUTTON, "text-failed enabled:hover:text-failed")}
              onClick={() => void recorder.stop()}>
              {recorder.busy
                ? <LoaderCircleIcon aria-hidden className="size-3.5 animate-spin motion-reduce:animate-none" />
                : <SquareIcon aria-hidden className="size-3.5 animate-pulse" />}
            </Button>
          )}
          <Menu>
            <MenuTrigger aria-label={t("nativeBrowser.more")} title={t("nativeBrowser.more")} className={BAR_BUTTON}>
              <EllipsisVerticalIcon aria-hidden className="size-4" />
            </MenuTrigger>
            <MenuContent className="min-w-56">
              <MenuItem disabled={blank} onSelect={send}><MessageSquarePlusIcon aria-hidden className="size-3.5" />{t("nativeBrowser.send")}</MenuItem>
              <MenuItem disabled={blank || !!recorder.tab || recorder.busy} onSelect={() => { if (active) void recorder.start(active.id); }}>
                <VideoIcon aria-hidden className="size-3.5" />{t("nativeBrowser.record")}
              </MenuItem>
              {onDevtools && (
                <MenuItem disabled={blank} onSelect={() => { if (active) onDevtools(active.id); }}><CodeXmlIcon aria-hidden className="size-3.5" />{t("nativeBrowser.devtools")}</MenuItem>
              )}
              <MenuSeparator />
              <MenuItem onSelect={() => update({ browserTabs: side ? "top" : "side" })}>
                {side ? <PanelTopIcon aria-hidden className="size-3.5" /> : <PanelLeftIcon aria-hidden className="size-3.5" />}
                {t(side ? "nativeBrowser.tabsTop" : "nativeBrowser.tabsSide")}
              </MenuItem>
            </MenuContent>
          </Menu>
        </div>
        {picking && <p role="status" className="border-line bg-muted/40 border-b px-3 py-1.5 text-xs">{t("nativeBrowser.picking")}</p>}
        {picker.picked && <PickBar key={picker.picked.element.selector} picked={picker.picked} onDone={picker.clear} />}
        {recorder.done && <RecordingBar key={recorder.done.recording.name} {...recorder.done} onDone={recorder.clear} />}
        {error && <p role="alert" className="text-failed border-line border-b px-3 py-1.5 text-xs wrap-anywhere">{error}</p>}
        {blank ? <StartPage pluginId={pluginId} onGo={go} /> : (
          // Em volta da página, e não dentro: não some quando ela troca, não sai nas capturas, e nenhum site o imita. O espaço dele fica
          // reservado enquanto a aba for de uma tarefa.
          <div data-slot="browser-page" data-brand={worker ? AGENT_BRAND[worker.agent] : undefined} data-working={working || undefined}
            className={cx("relative flex min-h-0 flex-1 flex-col", worker && "p-1.5")}>
            {working && <span aria-hidden data-slot="browser-halo" className="av-browser-halo av-browser-working pointer-events-none absolute inset-0" />}
            {children}
          </div>
        )}
      </div>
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

function DeviceMenu({ size, disabled, onChange }: { size: DeviceSize | null; disabled: boolean; onChange: (size: DeviceSize | null) => void }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const current = size ? Object.keys(DEVICES).find((key) => DEVICES[key][0] === size[0] && DEVICES[key][1] === size[1]) ?? "" : "auto";
  const label = size ? t("nativeBrowser.deviceNow", { width: size[0], height: size[1] }) : t("nativeBrowser.device");
  return (
    <Menu open={open} onOpenChange={setOpen}>
      <MenuTrigger aria-label={label} title={label} disabled={disabled} className={cx(BAR_BUTTON, size && "text-primary enabled:hover:text-primary")}>
        <MonitorSmartphoneIcon aria-hidden className="size-4" />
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
