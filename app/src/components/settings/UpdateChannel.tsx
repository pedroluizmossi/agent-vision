import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { UpdateChannel as Channel } from "@/api";
import { betaFits, isBeta, useSaveUpdateChannel, useUpdateChannel, useUpdater, useUpdateSupport, useVersions } from "@/lib/update";
import { InlineField, type CustomProps } from "./custom";

const CHANNELS: readonly Channel[] = ["stable", "beta"];

/** O canal de atualização (ADR 0078). A escolha é do daemon, e não deste navegador: a `av` e o app seguem a mesma. */
export function UpdateChannel({ label, description }: CustomProps) {
  const { t } = useTranslation();
  const { data: info, isError } = useUpdateChannel();
  const support = useUpdateSupport();
  const { app } = useVersions();
  const save = useSaveUpdateChannel();
  const { phase } = useUpdater();
  const busy = save.isPending || phase === "downloading" || phase === "installing";
  const fits = info?.beta_supported === true && betaFits(support);
  const hint = isError ? "update.channel.unavailable"
    : !info ? null
    : info.locked ? "update.channel.locked"
    : !info.beta_supported ? "update.channel.unsupported"
    : !fits ? "update.channel.package"
    : info.channel === "beta" ? "update.channel.betaHint"
    : isBeta(app) ? "update.channel.leaving"
    : null;
  return (
    <InlineField label={label} description={description}>
      <div className="flex max-w-80 flex-col items-end gap-2">
        {info && (
          <SegmentedControl aria-label={label} value={info.channel} disabled={info.locked || busy}
            onValueChange={(value) => {
              const channel = CHANNELS.find((item) => item === value);
              if (channel && channel !== info.channel) save.mutate(channel);
            }}>
            <SegmentedControlIndicator />
            {CHANNELS.map((channel) => (
              <SegmentedControlItem key={channel} value={channel} disabled={channel === "beta" && !fits}>
                {t(`update.channel.${channel}`)}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
        )}
        {hint && <p role="note" className="text-muted-fg text-xs sm:text-end">{t(hint, { version: app })}</p>}
        {save.error && <p role="alert" className="text-failed text-xs sm:text-end">{t("update.failed", { reason: save.error.message })}</p>}
      </div>
    </InlineField>
  );
}
