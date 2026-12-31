import { toast } from "@ui-sdk/react/toast";
import i18n from "@/lib/i18n";

/** Converte um Blob de imagem (JPEG, WebP, SVG…) para PNG via canvas, pois o clipboard do Chromium aceita `image/png`. */
async function toPngBlob(blob: Blob): Promise<Blob> {
  if (blob.type === "image/png") return blob;
  const url = URL.createObjectURL(blob);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("decode failed"));
      el.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = img.naturalWidth || img.width || 1;
    canvas.height = img.naturalHeight || img.height || 1;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("canvas unavailable");
    ctx.drawImage(img, 0, 0);
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((out) => (out ? resolve(out) : reject(new Error("encode failed"))), "image/png");
    });
  } finally {
    URL.revokeObjectURL(url);
  }
}

export async function copyImageFromUrl(src: string): Promise<void> {
  try {
    if (typeof ClipboardItem === "undefined" || !navigator.clipboard?.write) {
      throw new Error("clipboard image unsupported");
    }
    const blob = await (await fetch(src)).blob();
    const png = await toPngBlob(blob);
    await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
    toast.success(i18n.t("image.copied"));
  } catch (error) {
    toast.error(i18n.t("image.copyError"), { description: error instanceof Error ? error.message : String(error) });
  }
}

/** Baixa um arquivo montado no app. */
export function saveBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  saveFromUrl(url, filename);
  // O navegador lê a URL depois do clique: soltar na hora cancelaria o download.
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

/** Salva o que está numa URL local (`blob:`) com o nome dado. */
export function saveFromUrl(src: string, filename: string): void {
  const link = document.createElement("a");
  link.href = src;
  link.download = filename || "imagem.png";
  document.body.appendChild(link);
  link.click();
  link.remove();
}
