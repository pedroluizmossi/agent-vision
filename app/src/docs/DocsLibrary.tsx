import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@ui-sdk/react/input";
import { DialogClose, DialogTitle } from "@ui-sdk/react/dialog";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ChevronRight, Search, X } from "lucide-react";
import { categories, icons, pages } from "virtual:av-docs";
import { DocNavigate, Interactive } from "./blocks";
import { docParts, withoutMetadata } from "@/lib/doc-content";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { Markdown } from "@/components/Content";
import { groups, guidePath, type DocTopic } from "@/lib/documentation";
import { normalizeSearch } from "@/lib/settings-registry";
import { APP_VERSION } from "@/lib/version";
import { PlainButton } from "@/components/PlainButton";
import { Disclosure } from "@/components/Disclosure";
import "./article.css";

const files = import.meta.glob<string>("../../../docs/**/*.md", { query: "?raw", import: "default" });
const prefix = "../../../docs/";
const base = "https://docs.local";
const ANCHOR = "/__anchor/";
function prepare(path: string, raw: string) {
  raw = withoutMetadata(raw);
  const title = raw.match(/^# (.+)$/m)?.[1] ?? path;
  // Uma âncora marcada à mão (`<a id>` numa tabela) sairia como "[blocked]": vira um link vazio, que `components.a` troca pela marca.
  // O Streamdown exige prefixo explícito nos links relativos sem ./ ou ../.
  const body = raw.replace(/^# .+$/m, "").replace(/<a (?:id|name)="([\w-]+)"><\/a>/g, `[](${base}${ANCHOR}$1)`).replace(/\]\(((?:[\w-]+\/)*[\w-]+\.md)(?=[#)])/g,
    (_, name: string) => `](${new URL(name, new URL(path, base)).href}`);
  return { title, parts: docParts(body) };
}

const slug = (text: string) => normalizeSearch(text).replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
/** A âncora como o GitHub a escreve, que é a dos links: a pontuação some em vez de virar hífen ("tools/list" é "toolslist"). */
const githubSlug = (text: string) => text.trim().toLowerCase().replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, "").replace(/ /g, "-");

/** O título ou a marca para onde a âncora aponta. */
function anchorTarget(container: Element, hash: string): Element | undefined {
  const name = decodeURIComponent(hash);
  const headings = Array.from(container.querySelectorAll("h2,h3,h4"));
  return headings.find((el) => githubSlug(el.textContent ?? "") === name)
    ?? Array.from(container.querySelectorAll("[data-anchor]")).find((el) => el.getAttribute("data-anchor") === name)
    ?? headings.find((el) => slug(el.textContent ?? "") === slug(name));
}

export default function DocsLibrary({ initial }: { initial: DocTopic }) {
  const { t, i18n } = useTranslation();
  const [query, setQuery] = useState("");
  const [history, setHistory] = useState([guidePath(initial)]);
  const location = history[history.length - 1];
  const [path, hash] = location.split("#");
  const pt = i18n.resolvedLanguage?.startsWith("pt");
  const [collapsed, setCollapsed] = useState(false);
  const [sections, setSections] = useState<string[]>([]);
  const [currentSection, setCurrentSection] = useState(0);
  const article = useRef<HTMLElement>(null);
  const { data: guide, isError } = useQuery({
    queryKey: ["documentation", path],
    queryFn: async () => prepare(path, await files[prefix + path]()),
    staleTime: Infinity,
    retry: false,
  });
  const language = pt ? "pt" : "en";
  const group = pages.find((page) => page.path === path)?.category;
  const components = useMemo(() => ({
    a: ({ href, children }: { href?: string; children?: React.ReactNode }) => {
      if (!href) return <>{children}</>;
      const external = externalHttpsUrl(href);
      if (external && external.origin !== base) return <PlainButton className="text-running underline" onClick={() => void openExternal(external.href)}>{children}</PlainButton>;
      const url = new URL(href, new URL(path, base));
      if (url.origin === base && url.pathname.startsWith(ANCHOR)) return <span data-anchor={url.pathname.slice(ANCHOR.length)} />;
      const target = url.pathname.slice(1);
      if (url.origin !== base || !files[prefix + target]) return <>{children}</>;
      return <PlainButton className="text-running underline" onClick={() => follow(target + url.hash)}>{children}</PlainButton>;
    },
  }), [location]);
  const words = normalizeSearch(query).split(/\s+/).filter(Boolean);
  const matches = groups.map(({ group, entries }) => ({
    group,
    entries: entries.filter((page) => {
      const label = normalizeSearch([categories[group][language], page.pt, page.en, page.id, ...page.keywords].join(" "));
      return words.every((word) => label.includes(word));
    }),
  })).filter(({ entries }) => entries.length);
  const active = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    active.current?.scrollIntoView?.({ block: "nearest" });
  }, [path, query]);
  useEffect(() => {
    const container = article.current;
    if (!container) return;
    const headings = Array.from(container.querySelectorAll("h2"));
    setSections(headings.map((el) => el.textContent ?? ""));
    if (hash) anchorTarget(container, hash)?.scrollIntoView?.();
    function trackSection() {
      if (!container || !headings.length) return;
      const top = container.getBoundingClientRect().top + 36;
      const end = container.scrollTop > 0 && container.scrollTop + container.clientHeight >= container.scrollHeight - 2;
      setCurrentSection(end ? headings.length - 1 : Math.max(0, headings.findLastIndex((h) => h.getBoundingClientRect().top <= top)));
    }
    trackSection();
    container.addEventListener("scroll", trackSection, { passive: true });
    return () => container.removeEventListener("scroll", trackSection);
  }, [guide, hash]);

  function follow(next: string) {
    setCollapsed(false);
    setQuery("");
    // O mesmo lugar não muda nada no estado: a seção dele é levada à tela aqui.
    const again = next === location && next.split("#")[1];
    if (again && article.current) anchorTarget(article.current, again)?.scrollIntoView?.();
    setHistory((old) => old.at(-1) === next ? old : [...old, next]);
  }
  return (
    <div className="av-docs-library flex min-h-0 flex-1 overflow-clip max-sm:flex-col">
      <nav aria-label={t("docs.title")} className="border-line flex w-64 shrink-0 flex-col gap-3 border-e p-3 max-sm:h-[34%] max-sm:w-full max-sm:border-b">
        <DialogTitle className="px-1 text-base font-semibold">{t("docs.title")}</DialogTitle>
        <div className="relative">
          <Search aria-hidden className="text-muted-fg pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2" />
          <Input type="search" aria-label={t("docs.search")} placeholder={t("docs.search")} className="w-full ps-8"
            value={query} onChange={(e) => setQuery(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && matches.length) follow(matches[0].entries[0].path);
              if (e.key === "Escape" && query) {
                e.preventDefault();
                e.stopPropagation();
                setQuery("");
              }
            }} />
        </div>
        <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto overscroll-contain">
          {!matches.length && <p role="status" className="text-muted-fg text-sm">{t("docs.empty")}</p>}
          {matches.map(({ group, entries }) => (
            <Fragment key={group}>
              <h2 className="text-muted-fg px-2 pt-3 pb-1 text-[0.6875rem] font-medium tracking-wide uppercase">{categories[group][language]}</h2>
              {entries.map((page) => {
                const selected = path === page.path;
                const Icon = icons[page.icon];
                const expandable = selected && sections.length > 0 && !query;
                return (
                  <Fragment key={page.id}>
                    <PlainButton ref={selected ? active : null} aria-current={selected ? "page" : undefined}
                      aria-expanded={expandable ? !collapsed : undefined}
                      className="hover:bg-muted/60 text-muted-fg aria-[current]:bg-muted aria-[current]:text-fg flex h-8 w-full shrink-0 items-center gap-2 rounded-md px-2 text-start text-sm"
                      onClick={() => expandable ? setCollapsed(!collapsed) : follow(page.path)}>
                      <Icon aria-hidden className="size-4 shrink-0" />
                      <span className="truncate">{page[language]}</span>
                      {expandable && <ChevronRight aria-hidden className={`ms-auto size-3.5 shrink-0 ${collapsed ? "" : "rotate-90"}`} />}
                    </PlainButton>
                    {expandable && !collapsed && sections.map((label, i) => (
                      <PlainButton key={i} aria-current={currentSection === i ? "location" : undefined}
                        className="text-muted-fg hover:bg-muted/60 hover:text-fg aria-[current]:text-running aria-[current]:bg-running/10 min-h-7 shrink-0 rounded-md py-1.5 pe-2 ps-8 text-start text-xs"
                        title={label} onClick={() => article.current?.querySelectorAll("h2")[i]?.scrollIntoView?.({ block: "start" })}>
                        {label}
                      </PlainButton>
                    ))}
                  </Fragment>
                );
              })}
            </Fragment>
          ))}
        </div>
        <p className="text-muted-fg shrink-0 px-2 text-xs tabular-nums">agent-vision {APP_VERSION}</p>
      </nav>
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="border-line flex shrink-0 items-center gap-2 border-b py-3 ps-5 pe-3">
          {history.length > 1 && <PlainButton className="text-muted-fg hover:bg-muted rounded-md p-2"
            aria-label={t("docs.back")} title={t("docs.back")} onClick={() => { setCollapsed(false); setHistory((old) => old.slice(0, -1)); }}>
            <ArrowLeft aria-hidden className="size-4" />
          </PlainButton>}
          <div className="min-w-0 flex-1">
            <div className="text-muted-fg truncate text-xs">{group ? categories[group][language] : t("docs.title")}</div>
            <h1 className="truncate text-lg font-semibold">{guide?.title ?? "…"}</h1>
          </div>
          <DialogClose aria-label={t("inside.close")} className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
            <X aria-hidden className="size-4" />
          </DialogClose>
        </header>
        <article key={location} ref={article} className="av-doc min-h-0 flex-1 overflow-y-auto overscroll-contain scroll-pt-5 p-5 max-sm:p-3">
          {isError && <p role="alert">{t("docs.unavailable")}</p>}
          {!pt && <p className="text-muted-fg mb-3 text-xs">{t("docs.portuguese")}</p>}
          <DocNavigate value={follow}>
            {guide?.parts.map((part, i) => "block" in part
              ? <Interactive key={i} name={part.block} language={language} />
              : part.diagram ? <Disclosure key={i} className="border-line my-4 rounded-lg border px-3 py-2"
                triggerClassName="text-running p-0 text-sm" summary={t("docs.diagram")}>
                <Markdown text={part.text} components={components} />
              </Disclosure>
              : <Markdown key={i} text={part.text} components={components} />)}
          </DocNavigate>
        </article>
      </div>
    </div>
  );
}
