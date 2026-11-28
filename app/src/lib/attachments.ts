import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/api";

/** Tipos de imagem que o daemon aceita como anexo. */
export const ATTACHMENT_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/** Os arquivos de uma lista (colados, arrastados ou escolhidos) que podem ser anexados. */
export function attachableFiles(files: Iterable<File> | null | undefined): File[] {
  return [...(files ?? [])].filter((file) => ATTACHMENT_TYPES.includes(file.type));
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
  const blob = useQuery({
    queryKey: ["attachment", taskId, name],
    queryFn: () => api.attachmentBlob(taskId, name),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  }).data;
  return useObjectUrl(blob);
}
