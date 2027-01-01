import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { DownloadIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Recording } from "@/lib/browser-plugin";
import { count } from "@/lib/format";
import { saveFromUrl } from "@/lib/image-actions";
import { attachToCompose, getActiveCompose } from "@/lib/mcp-apps";

/** A gravação pronta: vai para o rascunho da conversa ou para um arquivo. */
export function RecordingBar({ recording, gif, onDone }: { recording: Recording; gif: Blob; onDone: () => void }) {
  const { t } = useTranslation();
  const [url, setUrl] = useState<string>();
  const [failed, setFailed] = useState<"noConversationRecording" | "recordingRefused">();
  useEffect(() => {
    const next = URL.createObjectURL(gif);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [gif]);
  const attach = () => {
    const compose = getActiveCompose();
    if (compose && attachToCompose(compose, [new File([gif], recording.name, { type: "image/gif" })])) onDone();
    else setFailed(compose ? "recordingRefused" : "noConversationRecording");
  };
  return (
    <div role="group" aria-label={t("nativeBrowser.recording")} className="border-line bg-muted/40 flex flex-wrap items-center gap-2 border-b px-2 py-1.5">
      {url && <img src={url} alt={t("nativeBrowser.recording")} className="border-line h-16 max-w-40 shrink-0 rounded-sm border object-contain" />}
      <span className="text-muted-fg text-xs">{t("nativeBrowser.recordingSize", { seconds: count(Math.round(recording.seconds)), kb: count(recording.kb) })}</span>
      <span className="ms-auto flex items-center gap-1">
        <Button className="bg-primary text-primary-fg border-primary" onClick={attach}>{t("nativeBrowser.pickSend")}</Button>
        <Button aria-label={t("image.save")} title={t("image.save")} className="px-1.5" disabled={!url} onClick={() => saveFromUrl(url!, recording.name)}>
          <DownloadIcon aria-hidden className="size-3.5" />
        </Button>
        <Button aria-label={t("nativeBrowser.recordDiscard")} title={t("nativeBrowser.recordDiscard")} className="px-1.5" onClick={onDone}>
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      </span>
      {failed && <p role="alert" className="text-failed w-full text-xs">{t(`nativeBrowser.${failed}`)}</p>}
    </div>
  );
}
