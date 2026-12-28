// Preferência de renderização gráfica do CEF no app desktop Linux (Configurações → Geral).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import {
  cefRendererStatus,
  effectiveCefRenderer,
  setCefRenderer,
  type CefRendererMode,
} from "@/lib/tauri";
import { PanelBlock } from "./PanelBlock";

const MODES: readonly CefRendererMode[] = ["auto", "vulkan", "max", "default"];

export function CefRendererPanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const query = useQuery({
    queryKey: ["cef-renderer-status"],
    queryFn: cefRendererStatus,
    staleTime: Infinity,
  });
  const save = useMutation({
    mutationFn: (mode: CefRendererMode) => setCefRenderer(mode),
    onSuccess: (next) => qc.setQueryData(["cef-renderer-status"], next),
  });

  const status = query.data;
  if (!status?.supported) return null;

  const value = status.envOverride ?? status.saved;
  const locked = status.envOverride !== null;
  const nextEffective = effectiveCefRenderer(value, status.wayland);
  const needsRestart = !locked && nextEffective !== status.active;
  const activeLabel = t(
    status.active === "max"
      ? "settings.cefRenderer.activeMax"
      : status.active === "vulkan"
        ? "settings.cefRenderer.activeVulkan"
        : "settings.cefRenderer.activeDefault",
  );

  return (
    <PanelBlock
      id="settings-cef-renderer"
      title={t("settings.cefRenderer")}
      description={t("settings.cefRendererDescription")}
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedControl
          aria-labelledby="settings-cef-renderer"
          value={value}
          disabled={locked || save.isPending}
          onValueChange={(next) => {
            if (MODES.includes(next as CefRendererMode)) save.mutate(next as CefRendererMode);
          }}
        >
          <SegmentedControlIndicator />
          {MODES.map((mode) => (
            <SegmentedControlItem key={mode} value={mode}>
              {t(`settings.cefRenderer.${mode}`)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <span className="text-muted-fg text-xs">{t("settings.cefRenderer.inUse", { mode: activeLabel })}</span>
      </div>
      {value === "max" && (
        <p className="text-waiting flex items-start gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span>{t("settings.cefRenderer.maxWarning")}</span>
        </p>
      )}
      {locked && (
        <p className="text-muted-fg text-xs">
          {t("settings.cefRenderer.envLocked", { value: status.envOverride })}
        </p>
      )}
      {needsRestart && (
        <p role="status" className="text-waiting text-xs">
          {t("settings.cefRenderer.restartNotice")}
        </p>
      )}
      {save.isError && (
        <p role="alert" className="text-failed text-xs">
          {save.error instanceof Error ? save.error.message : String(save.error)}
        </p>
      )}
    </PanelBlock>
  );
}
