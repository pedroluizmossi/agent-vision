// Imagens no Markdown das respostas do agent (ADR 0030). Uma imagem de fora não carrega sozinha: o app mostra de onde
// ela vem, e só com o clique o daemon a baixa (endereço público, sem credencial), sem o app falar com o servidor.
import { createContext, useContext, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { Components } from "streamdown";
import { Button } from "@ui-sdk/react/button";
import { ImageIcon } from "lucide-react";
import { api } from "@/api";
import { useObjectUrl } from "@/lib/attachments";
import { externalHttpsUrl } from "@/lib/links";
import { ImageCard, LoadedImage } from "./WorkItemMarkdown";

/** A tarefa da conversa: com ela, o daemon busca as imagens que o agent citou. */
export const AgentImageTask = createContext<string | null>(null);

// Fora do componente: a identidade não muda, senão o Streamdown refaz tudo a cada render.
export const agentMarkdownComponents: Components = {
  img: ({ src, alt }) => <AgentImage src={typeof src === "string" ? src : ""} alt={alt ?? ""} />,
  // O `srcset` carregaria outra imagem por fora do daemon.
  picture: ({ children }) => <>{children}</>,
  source: () => null,
};

function AgentImage({ src, alt }: { src: string; alt: string }) {
  const { t } = useTranslation();
  const taskId = useContext(AgentImageTask);
  const [shown, setShown] = useState(false);
  const url = externalHttpsUrl(src);
  // Caminho local, `data:` ou `http`: fica o texto alternativo.
  if (!url) return alt ? <span className="text-muted-fg">{alt}</span> : null;
  if (!taskId) return <ImageCard url={url.href} alt={alt} note={url.host} />;
  if (shown) return <RemoteImage taskId={taskId} url={url.href} alt={alt} />;
  const label = t("transcript.remoteImage.show", { host: url.host });
  return (
    <Button className="my-1 h-auto max-w-full px-2 py-1 text-xs" title={alt || url.href} onClick={() => setShown(true)}>
      <ImageIcon aria-hidden className="size-3.5 shrink-0" />
      <span className="truncate">{label}</span>
    </Button>
  );
}

function RemoteImage({ taskId, url, alt }: { taskId: string; url: string; alt: string }) {
  const { t } = useTranslation();
  const image = useQuery({
    queryKey: ["task-remote-image", taskId, url],
    queryFn: () => api.taskRemoteImage(taskId, url),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 60_000,
    retry: false,
  });
  const src = useObjectUrl(image.data);
  if (image.isError) return <ImageCard url={url} alt={alt} note={image.error.message} failed />;
  if (!src) return <span role="status" className="av-shimmer text-muted-fg block text-xs">{t("workItems.image.loading")}</span>;
  return <LoadedImage src={src} url={url} alt={alt} />;
}
