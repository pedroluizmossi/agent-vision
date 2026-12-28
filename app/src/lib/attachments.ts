import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { api } from "@/api";
import i18n from "@/lib/i18n";
import { saveFromUrl } from "@/lib/image-actions";

/** Maior anexo que o daemon aceita (`MAX_ATTACHMENT_BYTES`). Conferido aqui para o aviso sair antes do envio. */
export const MAX_ATTACHMENT_BYTES = 10 << 20;

/** Os arquivos de uma lista (colados, arrastados ou escolhidos), de qualquer tipo; só os vazios ficam de fora. */
export function attachableFiles(files: Iterable<File> | null | undefined): File[] {
  return [...(files ?? [])].filter((file) => file.size > 0);
}

/** Imagem mostra miniatura; o resto, o cartão com o nome. */
export function isImage(mime: string | undefined): boolean {
  return !!mime && mime.startsWith("image/");
}

/** O daemon não reconhece o conteúdo como imagem, PDF nem texto: sem prévia, só para baixar. */
export function isDownloadOnly(mime: string | null | undefined): boolean {
  return mime?.toLowerCase().startsWith("application/octet-stream") ?? false;
}

/**
 * O arquivo pode abrir numa aba nova pela URL `blob:`? SVG não: ele leva script, que dentro de `<img>` não roda, mas
 * aberto como documento rodaria na origem do app. SVG só aparece em `<img>` (miniatura e visualizador). O binário só se baixa.
 */
export function canOpenInTab(mime: string | null | undefined): boolean {
  return !mime?.toLowerCase().startsWith("image/svg") && !isDownloadOnly(mime);
}

/** O nome que o usuário reconhece: o guardado sem o prefixo aleatório do daemon. */
export function attachmentLabel(name: string): string {
  const match = /^[0-9a-f]{32}-(.+)$/i.exec(name);
  return match ? match[1] : name;
}

/** URL local (`blob:`) de um arquivo enquanto o componente estiver na tela. */
export function useObjectUrl(blob: Blob | null | undefined): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!blob) return;
    const next = URL.createObjectURL(blob);
    setUrl(next);
    return () => {
      URL.revokeObjectURL(next);
      setUrl(null);
    };
  }, [blob]);
  return url;
}

/**
 * URL local de um anexo já guardado no daemon (a imagem vem com o token, por isso não vai direto no `src`), se a
 * busca falhou (o anexo sumiu ou a rota recusou) e o tipo com que o daemon serviu o arquivo (o da mensagem pode ser
 * de antes: um `.svg` antigo foi guardado como texto). Com `enabled` falso, não busca nada.
 */
export function useAttachment(taskId: string, name: string, enabled = true): { url: string | null; failed: boolean; type: string | null; blob: Blob | null } {
  const query = useQuery({
    queryKey: ["attachment", taskId, name],
    queryFn: () => api.attachmentBlob(taskId, name),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
    enabled,
  });
  return { url: useObjectUrl(query.data), failed: query.isError, type: query.data?.type ?? null, blob: query.data ?? null };
}

/** Busca o anexo no daemon e o salva com o nome que o usuário reconhece. */
export async function downloadAttachment(taskId: string, name: string): Promise<void> {
  try {
    const url = URL.createObjectURL(await api.attachmentBlob(taskId, name));
    saveFromUrl(url, attachmentLabel(name));
    // O navegador lê a URL depois do clique: soltar na hora cancelaria o download.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  } catch (error) {
    toast.error(i18n.t("transcript.downloadError"), { description: error instanceof Error ? error.message : String(error) });
  }
}
