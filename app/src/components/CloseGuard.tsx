import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { CheckIcon } from "lucide-react";
import { api, type DaemonHealth } from "@/api";
import { hasProcess } from "@/lib/services";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { CLOSE_REQUESTED, tauri, type CloseRequest } from "@/lib/tauri";
import { hideToTray } from "@/lib/tray";
import { useWorkspaceStore } from "@/lib/task-workspace";

/** Um daemon travado não segura a janela: sem resposta, ela fecha e ele fica como está. */
const HEALTH_WAIT_MS = 3000;

interface Pending {
  running: number;
  services: number;
  /** Agendamentos, bots, workflows e esperas do daemon do app, que continuam sem a janela. Nulo no embutido, que termina com ela. */
  automations: number | null;
}

/** Fechar para tudo: contam também os chats, inclusive os da Ajuda e do planejamento. */
async function activeTasks(): Promise<number> {
  try {
    const counts = await api.taskCounts({ chat: "all" });
    return counts.queued + counts.running;
  } catch {
    return 0;
  }
}

/** Serviços com processo; o app para todos ao fechar, junto com o daemon embutido. */
async function liveServices(): Promise<number> {
  try {
    return (await api.services()).filter((s) => hasProcess(s.status)).length;
  } catch {
    return 0;
  }
}

/** O daemon que o app abriu. Nulo quando ele é de fora, é antigo ou não responde: nesses casos fechar a janela não mexe nele. */
async function ownDaemon(): Promise<DaemonHealth | null> {
  const late = new Promise<null>((resolve) => setTimeout(() => resolve(null), HEALTH_WAIT_MS));
  const health = await Promise.race([api.health().catch(() => null), late]);
  return health?.started_by === "app" ? health : null;
}

const leave = () => void tauri()?.core.invoke("confirm_close");

export function CloseGuard() {
  const { t } = useTranslation();
  const store = useWorkspaceStore();
  const { closeDaemon, closeToTray } = useUserSettings();
  const updateSettings = useUpdateUserSettings();
  const [pending, setPending] = useState<Pending | null>(null);
  const [remember, setRemember] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const choice = useRef({ closeDaemon, closeToTray });
  choice.current = { closeDaemon, closeToTray };

  useEffect(() => {
    const desktop = tauri();
    const events = desktop?.event;
    if (!desktop || !events) return;
    let stop: (() => void) | undefined;
    let disposed = false;

    const embedded = async (ask: (found: Pending) => void) => {
      const [running, services] = await Promise.all([activeTasks(), liveServices()]);
      if (running === 0 && services === 0) leave();
      else ask({ running, services, automations: null });
    };
    const own = async (daemon: DaemonHealth, ask: (found: Pending) => void) => {
      const answer = choice.current.closeDaemon;
      if (answer === "keep") return leave();
      const { running = 0, queued = 0 } = daemon.tasks ?? {};
      const found = { running: running + queued, services: daemon.services ?? 0, automations: daemon.automations ?? 0 };
      if (answer === "ask" && found.running + found.services + found.automations > 0) return ask(found);
      // Um terminal aberto não vale uma pergunta, mas encerrar perderia o que está nele. Sem saber das automações, também não.
      if (answer === "ask" && (daemon.terminals || daemon.automations == null)) return leave();
      try {
        await api.shutdown();
        leave();
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
        ask(found);
      }
    };
    void events.listen<CloseRequest>(CLOSE_REQUESTED, async ({ payload }) => {
      void desktop.core.invoke("close_ack");
      store.flush();
      if (choice.current.closeToTray && !payload.quit && await hideToTray()) return;
      setError(null);
      const ask = (found: Pending) => {
        // O "Sair" da bandeja vem com a janela escondida, e a pergunta aparece nela.
        if (payload.quit) void desktop.core.invoke("show_window");
        setPending(found);
      };
      if (payload.embedded) return embedded(ask);
      const daemon = await ownDaemon();
      return daemon ? own(daemon, ask) : leave();
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [store]);

  const decide = async (answer: "keep" | "stop") => {
    setError(null);
    try {
      if (answer === "stop") await api.shutdown();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return;
    }
    // Já: a janela some em seguida, e a preferência precisa estar gravada.
    if (remember) flushSync(() => updateSettings({ closeDaemon: answer }));
    leave();
  };

  const goesOn = pending?.automations != null;
  return (
    <AlertDialog open={pending !== null} onOpenChange={(open) => {
      if (!open) setPending(null);
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-sm">
        <AlertDialogTitle className="text-lg font-semibold">{t(goesOn ? "closeGuard.keepTitle" : "closeGuard.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg flex flex-col gap-2 text-sm">
          {goesOn && <span>{t("closeGuard.keepDescription")}</span>}
          {!!pending?.running && <span>{t(goesOn ? "closeGuard.tasks" : "closeGuard.running", { count: pending.running })}</span>}
          {!!pending?.services && <span>{t(goesOn ? "closeGuard.liveServices" : "closeGuard.services", { count: pending.services })}</span>}
          {!!pending?.automations && <span>{t("closeGuard.automations", { count: pending.automations })}</span>}
        </AlertDialogDescription>
        {error && <p role="alert" className="text-failed text-sm">{t("closeGuard.stopFailed", { reason: error })}</p>}
        {goesOn && (
          <label data-slot="label" className="flex items-center gap-2 text-sm">
            <Checkbox checked={remember} onCheckedChange={(checked) => setRemember(checked === true)}>
              <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
            </Checkbox>
            {t("closeGuard.remember")}
          </label>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <AlertDialogClose>{t("closeGuard.cancel")}</AlertDialogClose>
          {goesOn ? (
            <>
              <Button className="text-failed" onClick={() => void decide("stop")}>{t("closeGuard.stopAll")}</Button>
              <Button data-variant="solid" onClick={() => void decide("keep")}>{t("closeGuard.keepRunning")}</Button>
            </>
          ) : (
            <Button className="text-failed" onClick={leave}>{t("closeGuard.closeAnyway")}</Button>
          )}
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
