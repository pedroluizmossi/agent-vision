import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel, FieldDescription } from "@ui-sdk/react/field";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { GLASS_BACKDROPS, isOneOf } from "@/lib/user-settings";
import { observeWallpaper, storeWallpaper, wallpaperRemove } from "@/lib/glass-wallpaper";
import type { CustomProps } from "./custom";

export function GlassBackdrop({ settings, update, label, description }: CustomProps) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  const [available, setAvailable] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => observeWallpaper(photo => setAvailable(!!photo)), []);

  async function change(file: File | null) {
    setBusy(true);
    setFailed(false);
    try {
      if (file) await storeWallpaper(file);
      else await wallpaperRemove();
      if (file || settings.glassBackdrop === "image") update({ glassBackdrop: file ? "image" : "gradient" });
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Field className="flex flex-col gap-2">
      <FieldLabel>{label}</FieldLabel>
      <FieldDescription>{description}</FieldDescription>
      <RadioGroup value={settings.glassBackdrop} className="flex flex-wrap gap-4"
        onValueChange={value => isOneOf(GLASS_BACKDROPS, value) && update({ glassBackdrop: value })}>
        {GLASS_BACKDROPS.map(value => (
          <label key={value} className="flex items-center gap-2 text-sm">
            <Radio value={value} disabled={busy || (value === "image" && !available)}><RadioIndicator /></Radio>
            {t("glass." + value)}
          </label>
        ))}
      </RadioGroup>
      <div className="flex flex-wrap gap-2">
        <input ref={input} type="file" hidden accept="image/jpeg,image/png,image/webp" aria-label={t("glass.choose")}
          onChange={event => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void change(file);
          }} />
        <Button disabled={busy} onClick={() => input.current?.click()}>{t("glass.choose")}</Button>
        {available && <Button disabled={busy} onClick={() => void change(null)}>{t("glass.remove")}</Button>}
      </div>
      {failed && <p role="alert" className="text-failed text-xs">{t("glass.error")}</p>}
    </Field>
  );
}
