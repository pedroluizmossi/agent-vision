import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import GithubSlugger from "github-slugger";
import { Link2 } from "lucide-react";
import { PlainButton } from "@/components/PlainButton";

// O site conta títulos repetidos na ordem do documento, inclusive o h1.
export function sectionIds(article: Element) {
  const slugger = new GithubSlugger();
  return Array.from(article.querySelectorAll("h1, .av-markdown :is(h2,h3,h4,h5,h6)"), (heading) => ({
    heading, id: slugger.slug(heading.textContent ?? ""),
  }));
}

export function sectionHeading(Tag: "h2" | "h3" | "h4" | "h5" | "h6", path: string) {
  return function Heading({ children }: { children?: ReactNode }) {
    const { t } = useTranslation();
    const headingId = useId();
    const label = t("docs.copySection");
    return (
      <div className="av-section-heading group/heading flex items-center gap-2">
        <Tag id={headingId}>{children}</Tag>
        <PlainButton id={headingId + "-copy"} aria-labelledby={`${headingId}-copy ${headingId}`} aria-label={label} title={label}
          className="text-muted-fg hover:text-running rounded-md p-1 pointer-fine:opacity-0 group-hover/heading:opacity-100 focus-visible:opacity-100"
          onClick={async (event) => {
            const article = event.currentTarget.closest("article");
            const target = event.currentTarget.previousElementSibling;
            if (!article || !target) return;
            const id = sectionIds(article).find(({ heading }) => heading === target)?.id;
            const file = path === "diagramas/README.md" ? path : path.replace(/(^|\/)README\.md$/, "$1index.md");
            const url = new URL(file.replace(/\.md$/, ".html"), "https://pedroluizmossi.github.io/agent-vision/docs/");
            url.hash = id ?? "";
            try {
              await navigator.clipboard.writeText(url.href);
              toast.success(t("task.copied"));
            } catch {
              toast.error(t("task.copyError"));
            }
          }}>
          <Link2 aria-hidden className="size-4" />
        </PlainButton>
      </div>
    );
  };
}
