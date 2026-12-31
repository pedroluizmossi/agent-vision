import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CircleAlertIcon, CircleCheckIcon, LoaderIcon } from "lucide-react";
import { PlainButton } from "@/components/PlainButton";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
import { problemTarget, problemText } from "@/lib/problems";
import { useRunInTerminal } from "@/lib/terminals";
import { useSystemProblems } from "@/lib/use-system-problems";

/** Quantos problemas aparecem antes de "ver mais". */
const PROBLEMS_SHOWN = 3;

/** A saúde do agent-vision, conferida sem agent: o que está errado, onde se resolve e, se houver quem responda, a pergunta pronta. */
export function SystemHealth({ onAsk }: { onAsk?: (text: string) => void }) {
  const { t } = useTranslation();
  const { problems, connection, checking, unchecked } = useSystemProblems(true);
  const runInTerminal = useRunInTerminal("");
  // Um terminal só abre numa pasta que o daemon conhece; o login não depende de qual.
  const folder = useProjects().data?.[0]?.path;
  // Com o daemon respondendo pela metade, os problemas achados ainda valem mais do que o aviso da conexão.
  const offline = connection.state === "offline" || connection.state === "denied" || (connection.state === "degraded" && problems.length === 0);
  if (offline || ((checking || unchecked) && problems.length === 0)) {
    return (
      <p role="status" className="border-line text-muted-fg flex items-center gap-2 rounded-md border px-3 py-2 text-xs">
        {offline || !checking
          ? <><CircleAlertIcon aria-hidden className="text-failed size-4 shrink-0" />{t(offline ? "settings.system.connection." + connection.state : "help.health.unchecked")}</>
          : <><LoaderIcon aria-hidden className="size-4 shrink-0 animate-spin" />{t("help.health.checking")}</>}
      </p>
    );
  }
  if (problems.length === 0) {
    return (
      <p role="status" className="border-line text-muted-fg flex items-center gap-2 rounded-md border px-3 py-2 text-xs">
        <CircleCheckIcon aria-hidden className="text-completed size-4 shrink-0" />{t("help.health.ok")}
      </p>
    );
  }
  return (
    <section aria-label={t("help.health.title")} className="border-line rounded-md border">
      <ul className="divide-line flex flex-col divide-y">
        {problems.slice(0, PROBLEMS_SHOWN).map((problem) => {
          const text = problemText(t, problem);
          const login = problem.remedies.find((remedy) => remedy.action === "login")?.command;
          const Icon = problem.severity === "error" ? CircleAlertIcon : AlertTriangleIcon;
          return (
            <li key={problem.id} className="flex flex-col gap-1 px-3 py-2 text-xs">
              <span className="flex min-w-0 items-start gap-2">
                <Icon aria-hidden className={cx("mt-px size-3.5 shrink-0", problem.severity === "error" ? "text-failed" : "text-queued")} />
                <span className="min-w-0 break-words">{text}</span>
              </span>
              <span className="flex gap-3 ps-5.5">
                {login && folder && (
                  <PlainButton className="text-primary font-medium hover:underline" title={t("failure.loginHint", { command: login })}
                    onClick={() => void runInTerminal(folder, login, { block: "login", reveal: true })}>{t("failure.login")}</PlainButton>
                )}
                <PlainButton className="text-primary hover:underline" onClick={() => runAction("app.settings", problemTarget(problem))}>{t("help.health.open")}</PlainButton>
                {onAsk && <PlainButton className="text-primary hover:underline" onClick={() => onAsk(t("help.health.question", { problem: text }))}>{t("help.health.ask")}</PlainButton>}
              </span>
            </li>
          );
        })}
      </ul>
      {problems.length > PROBLEMS_SHOWN && (
        <PlainButton className="border-line text-muted-fg hover:text-fg w-full border-t px-3 py-1.5 text-start text-xs"
          onClick={() => runAction("app.settings", { tab: "system" })}>
          {t("help.health.more", { count: problems.length - PROBLEMS_SHOWN })}
        </PlainButton>
      )}
    </section>
  );
}
