import { useState } from "react";
import { useTranslation } from "react-i18next";
import { XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { blobOf, type Picked, useImageUrl } from "@/lib/browser-plugin";
import { attachToCompose, getActiveCompose } from "@/lib/mcp-apps";

// Quem escreve o texto é a página: uma cerca de código dentro dele fecharia a nossa.
const plain = (text: string) => text.replace(/`/g, "'");

/** O elemento apontado, com o comentário do usuário. Vai para o rascunho da conversa, e quem manda é o usuário. */
export function PickBar({ picked, onDone }: { picked: Picked; onDone: () => void }) {
  const { t } = useTranslation();
  const [comment, setComment] = useState("");
  const [failed, setFailed] = useState(false);
  const { element, image, tab } = picked;
  const preview = useImageUrl(image?.data, image?.mime ?? "");

  const send = () => {
    const compose = getActiveCompose();
    if (!compose) {
      setFailed(true);
      return;
    }
    // Antes do texto: o anexo põe no rascunho o marcador da imagem.
    if (image) {
      const extension = image.mime === "image/jpeg" ? "jpg" : "png";
      const file = new File([blobOf(image.data, image.mime)], "elemento." + extension, { type: image.mime });
      if (!attachToCompose(compose, [file])) toast.error(t("nativeBrowser.pickNoImage"));
    }
    compose.insert([
      comment.trim(),
      t("nativeBrowser.picked", { title: element.title.replace(/\s+/g, " ").trim() || element.url, url: element.url, tab }),
      ["```html", "<!-- " + plain(element.selector).replace(/--/g, "- -") + " -->", plain(element.html), "```"].join("\n"),
    ].filter(Boolean).join("\n\n"));
    onDone();
  };

  return (
    <form aria-label={t("nativeBrowser.pickedElement")} className="border-line bg-muted/40 flex flex-wrap items-center gap-2 border-b px-2 py-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}>
      {preview && <img src={preview} alt="" className="border-line h-8 max-w-24 shrink-0 rounded-sm border object-contain" />}
      <code className="max-w-40 truncate text-xs" title={element.selector}>{element.name}</code>
      <Input autoFocus aria-label={t("nativeBrowser.pickComment")} placeholder={t("nativeBrowser.pickComment")} value={comment}
        className="min-w-40 flex-1 focus-visible:outline-1 focus-visible:-outline-offset-1" onChange={(e) => setComment(e.target.value)} />
      <Button type="submit" className="bg-primary text-primary-fg border-primary">{t("nativeBrowser.pickSend")}</Button>
      <Button type="button" aria-label={t("nativeBrowser.pickDiscard")} title={t("nativeBrowser.pickDiscard")} className="px-1.5" onClick={onDone}>
        <XIcon aria-hidden className="size-3.5" />
      </Button>
      {failed && <p role="alert" className="text-failed w-full text-xs">{t("nativeBrowser.noConversation")}</p>}
    </form>
  );
}
