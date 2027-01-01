import { createContext, useContext, lazy, Suspense, type ReactNode } from "react";
import { ArrowRight } from "lucide-react";
import { icons, pages } from "virtual:av-docs";
import { useTranslation } from "react-i18next";
import { PlainButton } from "@/components/PlainButton";
import * as guideBlocks from "./GuideBlocks";
import type { MDXContent } from "mdx/types";

export type SampleProps = { label: string; source: string; values: [string, string, string]; children: ReactNode };

export function Sample({ children }: SampleProps) {
  return <div className="arch-lesson">{children}</div>;
}

export const DocNavigate = createContext<(path: string) => void>(() => {});
const Compare = lazy(() => import("./architecture/Compare"));
const Architecture = lazy(() => import("./architecture/Architecture"));

function GuideCards({ children }: { children: ReactNode }) {
  return <div className="my-4 grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(min(100%,14rem),1fr))]">{children}</div>;
}

function GuideCard({ topic, children }: { topic: string; children: ReactNode }) {
  const follow = useContext(DocNavigate);
  const { i18n } = useTranslation();
  const page = pages.find((item) => item.id === topic);
  if (!page) return null;
  const Icon = icons[page.icon];
  return (
    <PlainButton className="border-line hover:border-running hover:bg-muted/40 flex flex-col gap-1 rounded-lg border p-4 text-start text-sm"
      onClick={() => follow(page.path)}>
      <span className="flex w-full items-center gap-2 font-medium">
        <Icon aria-hidden className="text-running size-4" />
        {i18n.resolvedLanguage?.startsWith("pt") ? page.pt : page.en}
        <ArrowRight aria-hidden className="text-muted-fg ms-auto size-4" />
      </span>
      <span className="text-muted-fg">{children}</span>
    </PlainButton>
  );
}

// O MDX recebe apenas os componentes que a central oferece aos autores.
export const components = { Architecture, Compare, Sample, GuideCard, GuideCards, ...guideBlocks };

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
