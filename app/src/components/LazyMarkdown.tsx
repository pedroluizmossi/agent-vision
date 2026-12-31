import { Suspense, lazy } from "react";

const WorkItemMarkdown = lazy(() => import("./WorkItemMarkdown").then((m) => ({ default: m.WorkItemMarkdown })));

/**
 * O Markdown de um diálogo que vive no shell do app: o Streamdown e o realce de código só carregam quando ele aparece, e até lá
 * fica o texto como veio. Nas telas, que já carregam à parte, use `WorkItemMarkdown`.
 */
export function LazyMarkdown({ text }: { text: string }) {
  return (
    <Suspense fallback={<p className="text-sm whitespace-pre-wrap wrap-anywhere">{text}</p>}>
      <WorkItemMarkdown text={text} />
    </Suspense>
  );
}
