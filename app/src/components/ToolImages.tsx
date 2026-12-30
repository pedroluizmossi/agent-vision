// As imagens que uma ferramenta devolveu (ADR 0029): miniaturas que abrem no visualizador do app (`ImageViewer.tsx`).
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ImageOffIcon } from "lucide-react";
import type { ToolImage } from "@/api";
import { attachmentLabel, useAttachment } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { basename } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { GifImage } from "./GifImage";
import { attachmentImage, ImageViewer, useGallery } from "./ImageViewer";
import { PlainButton } from "@/components/PlainButton";

/** As imagens que uma chamada devolveu. `file`: o arquivo que ela leu, se a entrada disse. */
export interface ToolShots {
  images: ToolImage[];
  tool?: string;
  file?: string;
}

/**
 * As imagens das ferramentas, em miniatura e lado a lado, com o nome do arquivo de onde vieram. Cada uma abre o visualizador, que passa
 * pelas outras da conversa. Os arquivos vêm da pasta de anexos da tarefa, com o token, como os anexos do usuário.
 */
export function ToolImages({ taskId, shots }: { taskId: string; shots: ToolShots[] }) {
  const { t } = useTranslation();
  const gallery = useGallery();
  const { toolImageSize } = useUserSettings();
  const [open, setOpen] = useState<number | null>(null);
  const images = shots.flatMap(({ images: own, file }) => own.map((image) => ({ ...image, file })));
  if (images.length === 0) return null;
  const tools = [...new Set(shots.map((shot) => shot.tool))];
  const tool = tools.length === 1 ? tools[0] : undefined;
  const own = images.map((image) => attachmentImage(taskId, image.name, image.file && basename(image.file)));
  return (
    <>
      <ul aria-label={tool ? t("transcript.toolImages.label", { name: tool }) : t("transcript.toolImages.labelPlain")}
        className="flex flex-wrap items-start gap-2">
        {images.map((image, i) => (
          <li key={`${i}:${image.name}`} data-viewer-key={own[i]!.key} className="flex max-w-full min-w-20 flex-col gap-1">
            <Thumbnail taskId={taskId} image={image} small={toolImageSize === "small" && images.length > 1}
              label={image.file
                ? t("transcript.toolImages.openFile", { file: basename(image.file), n: i + 1, count: images.length })
                : t("transcript.toolImages.open", { n: i + 1, count: images.length })}
              onOpen={() => (gallery ? gallery.open(own[i]!) : setOpen(i))} />
            {/* `w-0 min-w-full`: o nome comprido corta na largura da imagem, em vez de alargá-la. */}
            {image.file && <span className="text-muted-fg w-0 min-w-full truncate text-xs" title={image.file}>{basename(image.file)}</span>}
          </li>
        ))}
      </ul>
      {!gallery && <ImageViewer images={own} at={open} onMove={setOpen} />}
    </>
  );
}

function Thumbnail({ taskId, image, small, label, onOpen }: { taskId: string; image: ToolImage; small: boolean; label: string; onOpen: () => void }) {
  const { t } = useTranslation();
  const { url, failed, blob } = useAttachment(taskId, image.name);
  const [broken, setBroken] = useState(false);
  if (failed || broken) {
    return (
      <span className="border-line bg-muted text-muted-fg flex h-20 w-32 items-center justify-center gap-1.5 rounded-md border px-2 text-xs">
        <ImageOffIcon aria-hidden className="size-4 shrink-0" />
        {t("transcript.toolImages.error")}
      </span>
    );
  }
  if (!url) {
    return <span role="status" aria-label={t("transcript.toolImages.loading")} className="av-shimmer bg-muted block h-20 w-32 rounded-md" />;
  }
  return (
    <ActionMenu target={{ kind: "image", src: url, filename: attachmentLabel(image.name), open: onOpen, copy: copyText }}>
      <GifImage
        src={url}
        blob={blob}
        hint={image.name}
        alt=""
        decoding="async"
        onError={() => setBroken(true)}
        wrapperClassName="border-line hover:border-fg/30 inline-block overflow-hidden rounded-md border align-top transition-colors"
        className={cx("block h-auto w-auto max-w-full object-contain", small ? "max-h-40" : "max-h-72")}
        renderTrigger={(media) => (
          <PlainButton aria-label={label} title={label} onClick={onOpen} className="block cursor-zoom-in">
            {media}
          </PlainButton>
        )}
      />
    </ActionMenu>
  );
}
