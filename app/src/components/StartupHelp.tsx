import { useTranslation } from "react-i18next";
import { TimerIcon } from "lucide-react";
import { AGENT_LABEL, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import type { Startup } from "@/lib/agent-startup";
import { useUserSettings } from "@/lib/settings-context";

interface Props {
  agent: Task["agent"];
  startup: Startup;
}

export function StartupHelp({ agent, startup }: Props) {
  const threshold = Number(useUserSettings().startupSeconds) * 1000;
  if (!threshold) return null;
  if (startup.end == null) return <Pending agent={agent} start={startup.start} threshold={threshold} />;
  const elapsed = startup.end - startup.start;
  return elapsed > threshold ? <Warning agent={agent} elapsed={elapsed} pending={false} /> : null;
}

// Só o aviso acompanha o relógio, e só enquanto o agent ainda não começou.
function Pending({ agent, start, threshold }: { agent: Task["agent"]; start: number; threshold: number }) {
  const elapsed = useNow() - start;
  return elapsed > threshold ? <Warning agent={agent} elapsed={elapsed} pending /> : null;
}

function Warning({ agent, elapsed, pending }: { agent: Task["agent"]; elapsed: number; pending: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="bg-muted flex items-start gap-2 rounded-md px-3 py-2 text-sm">
      <TimerIcon aria-hidden className="text-waiting mt-0.5 size-4 shrink-0" />
      <div>
        <p className="font-medium">{t(pending ? "startup.pending" : "startup.done", {
          agent: AGENT_LABEL[agent], seconds: Math.ceil(elapsed / 1000),
        })}</p>
        <p role="status" className="text-muted-fg text-xs">{t("startup.help")}</p>
      </div>
    </div>
  );
}
