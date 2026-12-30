// O nome de um arquivo citado na resposta do agent: dentro da pasta da tarefa, abre no editor do app, na linha citada;
// fora dela, é só o nome, com o caminho na dica.
import { createContext, useContext, useMemo, type ReactNode } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { Project, Task } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { insideRoots, selectedFile } from "@/lib/file-links";
import { openProjectFile, openWorkspaceFile, useWorkspaceStore } from "@/lib/task-workspace";
import { PlainButton } from "@/components/PlainButton";

interface Opener {
  roots: readonly string[];
  /** Onde o agent roda: de lá partem os caminhos relativos. */
  base: string;
  open: (path: string, line?: number) => void;
}

const FileOpener = createContext<Opener | null>(null);

/** Os arquivos citados na conversa abrem no editor desta tarefa. Com a worktree encerrada não há o que abrir. */
export function TaskFileLinks({ task, children }: { task: Task; children: ReactNode }) {
  const navigate = useNavigate();
  const store = useWorkspaceStore();
  const { id, cwd, worktree } = task;
  const to = conversationRoute(task);
  const [path, dir, repo] = [worktree?.path, worktree?.dir, worktree?.repo];
  const available = !worktree || worktree.state === "active";
  const opener = useMemo<Opener | null>(() => available ? {
    // Na worktree, o agent às vezes cita o arquivo pela pasta do repositório: é o mesmo caminho relativo.
    roots: path ? [path, ...(repo ? [repo] : [])] : [cwd],
    base: dir ?? cwd,
    open: (file, line) => {
      openWorkspaceFile(store, id, file, "view", line);
      void navigate({ to, params: { taskId: id }, search: (s) => s });
    },
  } : null, [available, path, dir, repo, cwd, id, to, store, navigate]);
  return <FileOpener value={opener}>{children}</FileOpener>;
}

/** Os arquivos citados numa sessão local abrem no editor do projeto dela, ao lado da conversa. */
export function SessionFileLinks({ cwd, project, children }: { cwd: string | null; project: Project | undefined; children: ReactNode }) {
  const store = useWorkspaceStore();
  const [id, path] = [project?.id, project?.path];
  const opener = useMemo<Opener | null>(() => id && path ? {
    roots: [path],
    base: cwd ?? path,
    open: (file, line) => openProjectFile(store, id, file, line),
  } : null, [id, path, cwd, store]);
  return <FileOpener value={opener}>{children}</FileOpener>;
}

/** O que abre o arquivo que o texto nomeia, na linha dele; nada quando não é um arquivo das pastas da conversa. */
export function useOpenFile(): (text: string) => (() => void) | undefined {
  const opener = useContext(FileOpener);
  return (text) => {
    const file = opener && selectedFile(text);
    const inside = file && insideRoots(file.path, opener.roots, opener.base);
    return inside ? () => opener.open(inside, file.line) : undefined;
  };
}

/** A tag `av-file` do Markdown (`Content.tsx`). Os atributos vêm do texto do agent: nada além de texto vale. */
export function FileLink(props: Record<string, unknown>) {
  const path = typeof props.path === "string" ? props.path : undefined;
  const line = Number(props.line) || undefined;
  const children = props.children as ReactNode;
  const { t } = useTranslation();
  const opener = useContext(FileOpener);
  const inside = opener && path ? insideRoots(path, opener.roots, opener.base) : null;
  const title = path && (line ? `${path}:${line}` : path);
  if (!opener || !inside) return <span title={title}>{children}</span>;
  return (
    <PlainButton title={title} aria-description={t("content.openFile")}
      className="text-primary wrap-anywhere text-start font-medium underline"
      onClick={() => opener.open(inside, line)}>
      {children}
    </PlainButton>
  );
}
