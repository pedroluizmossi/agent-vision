import { createContext, lazy, Suspense, type ReactNode } from "react";
import type { MDXContent } from "mdx/types";
import { MessageFlow, Step } from "./MessageFlow";

export type SampleProps = { label: string; source: string; values: [string, string, string]; children: ReactNode };

export function Sample({ children }: SampleProps) {
  return <div className="arch-lesson">{children}</div>;
}

export const DocNavigate = createContext<(path: string) => void>(() => {});
const Worktree = lazy(() => import("./architecture/Worktree"));
const Compare = lazy(() => import("./architecture/Compare"));
const Recovery = lazy(() => import("./architecture/Recovery"));
const Sequence = lazy(() => import("./architecture/Sequence"));
const Architecture = lazy(() => import("./architecture/Architecture"));

// O MDX recebe apenas os componentes que a central oferece aos autores.
export const components = { Architecture, Sequence, Compare, Sample, Worktree, Recovery, MessageFlow, Step };

const files = import.meta.glob<MDXContent>("../../../docs/interativos/*.mdx", { import: "default" });
const blocks = new Map(Object.entries(files).map(([file, load]) => [
  file.split("/").pop()!.slice(0, -4),
  lazy(async () => ({ default: await load() })),
]));

export function Interactive({ name, language }: { name: string; language: string }) {
  const Block = blocks.get(`${name}.${language}`) ?? blocks.get(name);
  if (!Block) return null;
  return <Suspense fallback={<p role="status">…</p>}><Block components={components} /></Suspense>;
}
