import { useTranslation } from "react-i18next";
import { cx } from "@/lib/cx";
import type { SettingDef, SettingImpact } from "@/lib/settings-registry";
import type { UserSettings } from "@/lib/user-settings";

/**
 * Mini-mapa esquemático da janela do app: acende com a cor do tema a região afetada pela opção sob o mouse
 * ou foco, e reflete ao vivo ajustes estruturais (janelas coladas, faixas, abas, índice, detalhes, divisão).
 */
export function SettingsImpactMap({
  active,
  fallback,
  settings,
  compact,
}: {
  active: SettingDef | null;
  fallback: SettingImpact;
  settings: UserSettings;
  /** Mais baixo, para dividir o alto fixo da página com a prévia de texto ou os atalhos dos blocos. Some na janela estreita. */
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const zone: SettingImpact = active?.impact ?? fallback;
  const activeId = active?.id;
  const lit = (target: SettingImpact) => zone === target;
  const box = (target: SettingImpact, base: string) =>
    cx(
      "transition-all duration-150",
      base,
      lit(target)
        ? "border-primary bg-primary/20 text-primary ring-1 ring-primary/40"
        : "border-line/80 bg-bg/70 text-muted-fg/60",
    );

  const separated = settings.panes === "separated";
  const showStripes = settings.toolWindowStripes || zone === "stripes";
  const showTabs = settings.workbenchTabs || activeId === "workbenchTabs";
  const showDetails = settings.detailsOpen || zone === "details";
  const showIndex = settings.conversationIndex !== "off" || zone === "convIndex";
  const showSubtask = zone === "subtask";
  const boardView = zone === "board";
  const editorView = zone === "editor";
  const terminalView = zone === "terminal";

  return (
    <div
      data-impact-map
      data-impact-zone={zone}
      aria-live="polite"
      className={cx(
        "bg-muted border-line flex items-center rounded-lg border shadow-sm",
        compact ? "min-w-0 flex-1 gap-3 p-2 @max-xl/settings:hidden" : "gap-4 p-3",
      )}
    >
      {/* Miniatura esquemática da janela do app */}
      <div
        aria-hidden="true"
        className={cx("border-line flex h-[5.75rem] w-44 shrink-0 flex-col overflow-hidden rounded-md border bg-[var(--av-chrome,var(--ui-background))] p-1 shadow-xs",
          compact && "[zoom:0.7]")}
      >
        {/* Barra de título do SO */}
        <div
          className={cx(
            "mb-0.5 flex h-2.5 shrink-0 items-center justify-between rounded-xs border px-1 transition-all duration-150",
            lit("titlebar")
              ? "border-primary bg-primary/25 ring-1 ring-primary/40"
              : "border-transparent bg-muted/60",
          )}
        >
          <span className="flex gap-0.5">
            <span className={cx("size-1 rounded-pill", lit("titlebar") ? "bg-primary" : "bg-muted-fg/40")} />
            <span className={cx("size-1 rounded-pill", lit("titlebar") ? "bg-primary" : "bg-muted-fg/40")} />
            <span className={cx("size-1 rounded-pill", lit("titlebar") ? "bg-primary" : "bg-muted-fg/40")} />
          </span>
          <span className={cx("h-1 w-10 rounded-pill", lit("titlebar") ? "bg-primary" : "bg-muted-fg/35")} />
          <span className="w-3" />
        </div>

        {/* Cabeçalho do app */}
        <div
          className={cx(
            "mb-1 flex h-3.5 shrink-0 items-center justify-between gap-1 rounded-xs border px-1 transition-all duration-150",
            lit("header")
              ? "border-primary bg-primary/20 ring-1 ring-primary/40"
              : "border-line/60 bg-bg/60",
          )}
        >
          <span className="flex items-center gap-0.5">
            <span className={cx("h-1.5 w-3 rounded-xs", lit("header") ? "bg-primary" : "bg-muted-fg/40")} />
            {showTabs && (
              <>
                <span className={cx("h-1.5 w-4 rounded-xs", lit("header") ? "bg-primary/70" : "bg-muted-fg/25")} />
                <span className={cx("h-1.5 w-3 rounded-xs", lit("header") ? "bg-primary/50" : "bg-muted-fg/20")} />
              </>
            )}
          </span>
          <span className="flex items-center gap-0.5">
            {(!settings.toolWindowStripes || activeId === "showActivityButton") && (
              <span className={cx("h-1.5 w-4 rounded-pill", lit("header") ? "bg-primary" : "bg-muted-fg/35")} />
            )}
            {settings.helpBot && (
              <span className={cx("size-1.5 rounded-pill", lit("header") ? "bg-primary" : "bg-muted-fg/35")} />
            )}
          </span>
        </div>

        {/* Corpo: faixa esquerda | lateral | centro | detalhes | faixa direita */}
        <div className={cx("flex min-h-0 flex-1", separated ? "gap-1" : "gap-px")}>
          {showStripes && (
            <div className={box("stripes", cx("flex w-2 shrink-0 flex-col items-center gap-0.5 rounded-xs border py-0.5", !settings.toolWindowStripes && "border-dashed opacity-75"))}>
              <span className={cx("size-1 rounded-xs", lit("stripes") ? "bg-primary" : "bg-muted-fg/40")} />
              <span className={cx("size-1 rounded-xs", lit("stripes") ? "bg-primary" : "bg-muted-fg/40")} />
            </div>
          )}

          {/* Lateral de projetos */}
          <div className={box("sidebar", "flex w-10 shrink-0 flex-col gap-0.5 rounded-xs border p-1")}>
            <span className="flex items-center justify-between gap-0.5">
              <span className={cx("h-1 flex-1 rounded-pill", lit("sidebar") ? "bg-primary" : "bg-muted-fg/45")} />
              <span className={cx("size-1 rounded-pill", lit("sidebar") ? "bg-primary" : "bg-muted-fg/40")} />
            </span>
            <span className={cx("h-1 w-4/5 rounded-pill", lit("sidebar") ? "bg-primary/70" : "bg-muted-fg/30")} />
            <span className={cx("h-1 w-3/5 rounded-pill", lit("sidebar") ? "bg-primary/55" : "bg-muted-fg/25")} />
            {settings.sidebarBacklog && (
              <span className={cx("mt-auto h-1 w-2/3 rounded-pill", lit("sidebar") ? "bg-primary/70" : "bg-muted-fg/25")} />
            )}
          </div>

          {/* Área central: conversa, quadro, editor ou terminal */}
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            {boardView ? (
              <div className={box("board", "grid min-h-0 flex-1 grid-cols-3 gap-0.5 rounded-xs border p-1")}>
                {[0, 1, 2].map((col) => (
                  <span key={col} className="flex flex-col gap-0.5">
                    <span className={cx("h-2.5 rounded-xs border", lit("board") ? "border-primary/60 bg-primary/25" : "border-line/60 bg-muted/50")} />
                    <span className={cx("h-2 rounded-xs border", lit("board") ? "border-primary/40 bg-primary/15" : "border-line/50 bg-muted/40")} />
                  </span>
                ))}
              </div>
            ) : editorView ? (
              <div className={box("editor", cx("flex min-h-0 flex-1 gap-0.5 rounded-xs border p-1", settings.editorSplit === "vertical" ? "flex-col" : "flex-row"))}>
                {settings.openFiles && (
                  <span className={cx("rounded-xs", settings.editorSplit === "vertical" ? "h-2 w-full" : "w-3 shrink-0", lit("editor") ? "bg-primary/40" : "bg-muted-fg/25")} />
                )}
                <span className={cx("flex-1 rounded-xs", lit("editor") ? "bg-primary/25" : "bg-muted/50")} />
                <span className={cx("flex-1 rounded-xs", lit("editor") ? "bg-primary/15" : "bg-muted/40")} />
              </div>
            ) : (
              <div className="flex min-h-0 flex-1 gap-0.5">
                <div className={box("conversation", "flex min-w-0 flex-1 flex-col gap-1 rounded-xs border p-1")}>
                  <span className={cx("h-1.5 w-3/4 rounded-pill", lit("conversation") ? "bg-primary" : "bg-muted-fg/40")} />
                  <span className={cx("h-2.5 w-full rounded-xs border", lit("conversation") ? "border-primary/60 bg-primary/20" : "border-line/60 bg-muted/50")} />
                  <span className={cx("h-1.5 w-2/3 rounded-pill", lit("conversation") ? "bg-primary/70" : "bg-muted-fg/30")} />
                </div>
                {showIndex && (
                  <div className={box("convIndex", cx("flex w-2 shrink-0 flex-col justify-center gap-0.5 rounded-xs border px-0.5", settings.conversationIndex === "off" && "border-dashed opacity-75"))}>
                    <span className={cx("h-0.5 w-full rounded-pill", lit("convIndex") ? "bg-primary" : "bg-muted-fg/45")} />
                    <span className={cx("h-0.5 w-full rounded-pill", lit("convIndex") ? "bg-primary" : "bg-muted-fg/35")} />
                    <span className={cx("h-0.5 w-full rounded-pill", lit("convIndex") ? "bg-primary" : "bg-muted-fg/35")} />
                  </div>
                )}
                {showSubtask && (
                  <div className={box("subtask", cx("flex w-6 shrink-0 flex-col gap-0.5 rounded-xs border p-0.5", settings.subtaskOpen !== "beside" && "border-dashed opacity-75"))}>
                    <span className={cx("h-1 w-full rounded-pill", lit("subtask") ? "bg-primary" : "bg-muted-fg/40")} />
                    <span className={cx("h-1 w-3/4 rounded-pill", lit("subtask") ? "bg-primary/70" : "bg-muted-fg/30")} />
                  </div>
                )}
              </div>
            )}

            {/* Terminal na base */}
            {terminalView && (
              <div className={box("terminal", "flex h-5 shrink-0 items-center gap-1 rounded-xs border px-1")}>
                <span className="font-mono text-[8px] leading-none">&gt;_</span>
                <span className={cx("h-1 w-10 rounded-pill", lit("terminal") ? "bg-primary" : "bg-muted-fg/40")} />
              </div>
            )}
          </div>

          {/* Painel de detalhes à direita */}
          {showDetails && (
            <div className={box("details", cx("flex w-8 shrink-0 flex-col gap-0.5 rounded-xs border p-1", !settings.detailsOpen && "border-dashed opacity-75"))}>
              <span className={cx("h-1 w-full rounded-pill", lit("details") ? "bg-primary" : "bg-muted-fg/45")} />
              <span className={cx("h-1 w-3/4 rounded-pill", lit("details") ? "bg-primary/70" : "bg-muted-fg/30")} />
              <span className={cx("mt-auto h-1.5 w-full rounded-xs", lit("details") ? "bg-primary/40" : "bg-muted-fg/25")} />
            </div>
          )}

          {showStripes && (
            <div className={box("stripes", cx("flex w-2 shrink-0 flex-col items-center gap-0.5 rounded-xs border py-0.5", !settings.toolWindowStripes && "border-dashed opacity-75"))}>
              <span className={cx("size-1 rounded-xs", lit("stripes") ? "bg-primary" : "bg-muted-fg/40")} />
            </div>
          )}
        </div>
      </div>

      {/* Legenda viva da zona destacada */}
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-primary flex items-center gap-1.5 text-xs font-medium">
          <span aria-hidden className="bg-primary size-1.5 shrink-0 rounded-pill" />
          <span className="truncate">{t(`settings.impact.${zone}`)}</span>
        </span>
        {active ? (
          <p className="text-fg truncate text-sm font-medium">{t(active.label)}</p>
        ) : (
          <p className="text-muted-fg text-xs">{t("settings.impact.hint")}</p>
        )}
        <p className={cx("text-muted-fg line-clamp-2 text-xs", compact && "@max-3xl/settings:hidden")}>{t(`settings.impactDesc.${zone}`)}</p>
      </div>
    </div>
  );
}
