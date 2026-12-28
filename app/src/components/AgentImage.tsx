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
import { isWindowsPath, relativeTo } from "@/lib/paths";
import { ChangeRoots } from "./ChangedFiles";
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

/**
 * Imagem que o agent citou por caminho absoluto dentro da pasta da tarefa (o Codex cita assim o que gerou) ou da pasta
 * de anexos dela (`<dados>/attachments/<id>`, onde ele deixa o que quer mostrar), relativa a ela; o daemon confere de novo. Caminho relativo não chega aqui: o Streamdown o reescreve como `/caminho`, que
 * fica igual a um absoluto de fora da pasta.
 */
function imagePath(src: string, root: string | null | undefined, taskId: string): { path: string; attachments: boolean } | null {
  let path: string;
  try { path = decodeURIComponent(src); } catch { return null; }
  // `file:///C:/...` normalizado como `/C:/...` para passar pelo sanitizador do Markdown.
  if (/^\/[A-Za-z]:\//.test(path)) path = path.slice(1);
  if (path.startsWith("//") || !/\.(png|jpe?g|gif|webp|avif|svg)$/i.test(path)) return null;
  if (!path.startsWith("/") && !isWindowsPath(path)) return null;
  if (path.split(/[\\/]/).includes("..")) return null;
  const [, attached] = path.replaceAll("\\", "/").split(`/attachments/${taskId}/`);
  if (attached) return { path: attached, attachments: true };
  const relative = root ? relativeTo(path, root) : null;
  return relative ? { path: relative, attachments: false } : null;
}

function AgentImage({ src, alt }: { src: string; alt: string }) {
  const { t } = useTranslation();
  const taskId = useContext(AgentImageTask);
  const [shown, setShown] = useState(false);
  const root = useContext(ChangeRoots)[0];
  const file = taskId ? imagePath(src, root, taskId) : null;
  if (taskId && file) return <TaskImage taskId={taskId} source={file.path} local attachments={file.attachments} alt={alt} />;
  const url = externalHttpsUrl(src);
  if (!url) return alt ? <span className="text-muted-fg">{alt}</span> : null;
  if (!taskId) return <ImageCard url={url.href} alt={alt} note={url.host} />;
  if (shown) return <TaskImage taskId={taskId} source={url.href} alt={alt} />;
  const label = t("transcript.remoteImage.show", { host: url.host });
  return (
    <Button className="my-1 h-auto max-w-full px-2 py-1 text-xs" title={alt || url.href} onClick={() => setShown(true)}>
      <ImageIcon aria-hidden className="size-3.5 shrink-0" />
      <span className="truncate">{label}</span>
    </Button>
  );
}

export function TaskImage({ taskId, source, alt, local = false, attachments = false, version = null }: {
  taskId: string; source: string; alt: string; local?: boolean;
  /** `source` parte da pasta de anexos da tarefa, não da pasta de trabalho. */
  attachments?: boolean;
  /** O que muda quando o mesmo caminho pode ter outro conteúdo (a mensagem que mostra a imagem). */
  version?: string | null;
}) {
  const { t } = useTranslation();
  const image = useQuery({
    queryKey: [local ? "task-file-image" : "task-remote-image", taskId, source, attachments, version],
    queryFn: () => local ? api.taskFileImage(taskId, source, attachments) : api.taskRemoteImage(taskId, source),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 60_000,
    retry: false,
  });
  const src = useObjectUrl(image.data);
  const url = local ? undefined : source;
  const path = local ? source : undefined;
  if (image.isError) return <ImageCard url={url} alt={alt} note={image.error.message} failed />;
  if (!src) return <span role="status" className="av-shimmer text-muted-fg block text-xs">{t("workItems.image.loading")}</span>;
  return <LoadedImage src={src} blob={image.data} url={url} path={path} alt={alt} />;
}
