import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/api";

/**
 * Os arquivos de uma lista (colados, arrastados ou escolhidos). O daemon decide o que aceita (imagem,
 * PDF ou texto) e responde com o motivo; aqui só ficam de fora pastas e arquivos vazios.
 */
export function attachableFiles(files: Iterable<File> | null | undefined): File[] {
  return [...(files ?? [])].filter((file) => file.size > 0);
}

/** Imagem mostra miniatura; o resto, o cartão com o nome. */
export function isImage(mime: string | undefined): boolean {
  return !!mime && mime.startsWith("image/");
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

/** URL de um anexo já guardado no daemon (a imagem vem com o token, por isso não vai direto no `src`). */
export function useAttachmentUrl(taskId: string, name: string): string | null {
  return useAttachment(taskId, name).url;
}

/** Como [`useAttachmentUrl`], dizendo também se a busca falhou (o anexo sumiu ou a rota recusou). */
export function useAttachment(taskId: string, name: string): { url: string | null; failed: boolean } {
  const query = useQuery({
    queryKey: ["attachment", taskId, name],
    queryFn: () => api.attachmentBlob(taskId, name),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  return { url: useObjectUrl(query.data), failed: query.isError };
}
