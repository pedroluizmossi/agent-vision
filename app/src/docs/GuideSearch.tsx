import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Input } from "@ui-sdk/react/input";
import { Search } from "lucide-react";
import { categories, icons, pages } from "virtual:av-docs";
import { PlainButton } from "@/components/PlainButton";
import { normalizeSearch } from "@/lib/settings-registry";

const loadIndex = async () => {
  const index = (await import("virtual:av-doc-search")).default;
  return Object.fromEntries(Object.entries(index).map(([id, sections]) => [
    id, sections.map((section) => ({ ...section, normalized: normalizeSearch(section.text) })),
  ]));
};

function findGuides(words: string[], language: "pt" | "en", index?: Awaited<ReturnType<typeof loadIndex>>) {
  if (!words.length) return [];
  const phrase = words.join(" ");
  return pages.flatMap((page) => {
    const title = normalizeSearch(page[language]);
    const meta = normalizeSearch([page.pt, page.en, page.id, ...page.keywords, categories[page.category][language]].join(" "));
    const matches = words.every((word) => meta.includes(word));
    const hits = (index?.[page.id] ?? []).flatMap(({ heading, hash, text, normalized }) => {
      const name = normalizeSearch(heading);
      const terms = words.filter((word) => !name.includes(word) && !title.includes(word));
      if (!terms.every((word) => normalized.includes(word))) return [];
      if (!terms.length && !words.some((word) => name.includes(word))) return [];
      const score = name.includes(phrase) ? 2 : !terms.length ? 3 : normalized.includes(phrase) ? 4 : 5;
      const at = normalized.includes(phrase) ? normalized.indexOf(phrase) : normalized.indexOf(terms[0] ?? phrase);
      const start = Math.max(0, at - 35);
      const snippet = (start ? "…" : "") + text.slice(start, start + 125).trim() + (text.length > start + 125 ? "…" : "");
      return [{ target: page.path + (hash ? "#" + hash : ""), heading, snippet, score }];
    }).sort((a, b) => a.score - b.score);
    if (!hits.length && !matches) return [];
    if (matches && !hits.some((hit) => hit.target === page.path)) {
      hits.unshift({ target: page.path, heading: page[language], snippet: "", score: 1 });
    }
    return [{ page, hits, score: title === phrase ? 0 : matches ? 1 : hits[0].score }];
  }).sort((a, b) => a.score - b.score);
}

function highlight(text: string, words: string[]) {
  const normalized = normalizeSearch(text);
  const pieces = [];
  let start = 0;
  for (let i = 0; i < normalized.length; i++) {
    const word = words.find((term) => normalized.startsWith(term, i));
    if (!word) continue;
    pieces.push(text.slice(start, i));
    start = i + word.length;
    pieces.push(<mark className="bg-running/15 text-running" key={i}>{text.slice(i, start)}</mark>);
    i = start - 1;
  }
  return [...pieces, text.slice(start)];
}

export function GuideSearch({ query, onChange, follow, language }: {
  query: string; onChange: (text: string) => void; follow: (path: string) => void; language: "pt" | "en";
}) {
  const { t } = useTranslation();
  const field = useRef<HTMLInputElement>(null);
  const [limits, setLimits] = useState<Record<string, number>>({});
  const words = useMemo(() => normalizeSearch(query).split(/\s+/).filter(Boolean), [query]);
  const { data, isLoading, isError } = useQuery({
    queryKey: ["documentation-search"], queryFn: loadIndex, enabled: !!words.length, staleTime: Infinity,
  });
  const results = useMemo(() => findGuides(words, language, data), [words, language, data]);
  return (
    <div className={words.length ? "flex min-h-0 flex-1 flex-col gap-3" : ""} onKeyDown={(e) => {
      if (e.nativeEvent.isComposing || !words.length) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onChange("");
        field.current?.focus();
      } else if (e.key === "Enter" && e.target === field.current && results.length) {
        e.preventDefault();
        follow(results[0].hits[0].target);
      } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        const buttons = Array.from(e.currentTarget.querySelectorAll("button"));
        const next = buttons.indexOf(e.target as HTMLButtonElement) + (e.key === "ArrowDown" ? 1 : -1);
        e.preventDefault();
        (next < 0 ? field.current : buttons[next])?.focus();
      }
    }}>
      <div className="relative">
        <Search aria-hidden className="text-muted-fg pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2" />
        <Input ref={field} type="search" aria-label={t("docs.search")} placeholder={t("docs.search")} className="w-full ps-8"
          value={query} onChange={(e) => { setLimits({}); onChange(e.currentTarget.value); }} />
      </div>
      {!!words.length && <div className="min-h-0 overflow-y-auto overscroll-contain text-sm">
        {isLoading && <p role="status">{t("docs.searching")}</p>}
        {isError && <p role="alert">{t("docs.searchError")}</p>}
        {!results.length && data && <p role="status">{t("docs.empty")}</p>}
        {results.map(({ page, hits }) => {
          const limit = limits[page.id] ?? 4;
          const Icon = icons[page.icon];
          return <section key={page.id} className="border-line border-b pb-2">
            <h3 className="text-muted-fg flex items-center gap-2 px-2 py-2 text-xs font-semibold">
              <Icon aria-hidden className="size-4 shrink-0" />{highlight(page[language], words)}
            </h3>
            {hits.slice(0, limit).map(({ target, heading, snippet }) => (
              <PlainButton key={target} onClick={() => follow(target)}
                className="hover:bg-muted focus-visible:bg-muted block w-full rounded-md p-2 text-start wrap-anywhere">
                {highlight(heading, words)}
                {snippet && <span className="text-muted-fg mt-1 block text-xs leading-5">{highlight(snippet, words)}</span>}
              </PlainButton>
            ))}
            {hits.length > limit && <PlainButton className="text-running px-2 text-xs" onClick={() => setLimits((old) => ({ ...old, [page.id]: limit + 8 }))}>
              {t("docs.more", { page: page[language] })}
            </PlainButton>}
          </section>;
        })}
      </div>}
    </div>
  );
}
