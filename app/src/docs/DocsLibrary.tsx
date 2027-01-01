import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { Input } from "@ui-sdk/react/input";
import { DialogClose, DialogTitle } from "@ui-sdk/react/dialog";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ArrowRight, BookOpen, ChevronRight, House, List, Maximize2, Menu, Minimize2, Search, X } from "lucide-react";
import { categories, icons } from "virtual:av-docs";
import { DocNavigate, Interactive } from "./blocks";
import { docParts, withoutMetadata } from "@/lib/doc-content";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { Markdown } from "@/components/Content";
import { groups, guidePath, type DocTopic } from "@/lib/documentation";
import { normalizeSearch } from "@/lib/settings-registry";
import { APP_VERSION } from "@/lib/version";
import { PlainButton } from "@/components/PlainButton";
import { Disclosure } from "@/components/Disclosure";
import { sectionHeading, sectionIds } from "./SectionHeading";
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
/** O título ou a marca para onde a âncora aponta. */
function anchorTarget(container: Element, hash: string): Element | undefined {
  const name = decodeURIComponent(hash);
  const headings = sectionIds(container);
  return headings.find(({ id }) => id === name)?.heading
    ?? Array.from(container.querySelectorAll("[data-anchor]")).find((el) => el.getAttribute("data-anchor") === name)
    ?? headings.find(({ heading }) => slug(heading.textContent ?? "") === slug(name))?.heading;
}

const ordered = groups.flatMap(({ entries }) => entries);
const iconButton = "text-muted-fg hover:bg-muted hover:text-fg shrink-0 rounded-md p-2";

export default function DocsLibrary({ initial, expanded, onExpand }: {
  initial: DocTopic;
  expanded: boolean;
  onExpand: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [query, setQuery] = useState("");
  const [history, setHistory] = useState([guidePath(initial)]);
  const location = history[history.length - 1];
  const [path, hash] = location.split("#");
  const pt = i18n.resolvedLanguage?.startsWith("pt");
  const [sidebarRef, sidebar] = useElementAtLeast<HTMLDivElement>(760, true);
  const [indexRef, index] = useElementAtLeast<HTMLDivElement>(1060, true);
  const [panel, setPanel] = useState<"guides" | "sections" | null>(null);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>(() =>
    Object.fromEntries(groups.map(({ group, entries }) => [group, !entries.some((entry) => entry.path === path)])),
  );
  const overlay = (!sidebar && panel === "guides") || (!index && panel === "sections");
  const currentLink = useRef<HTMLButtonElement>(null);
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
  const position = ordered.findIndex((page) => page.path === path);
  const page = ordered[position];
  const group = page?.category;
  const maximize = t(expanded ? "docs.restore" : "docs.maximize");
  useEffect(() => {
    if (group) setCollapsed((old) => ({ ...old, [group]: false }));
  }, [path, group]);
  useEffect(() => {
    setPanel(null);
  }, [sidebar, index]);
  useEffect(() => {
    currentLink.current?.scrollIntoView?.({ block: "nearest" });
  }, [currentSection, sections, panel, index]);
  const components = useMemo(() => ({
    h2: sectionHeading("h2", path),
    h3: sectionHeading("h3", path),
    h4: sectionHeading("h4", path),
    h5: sectionHeading("h5", path),
    h6: sectionHeading("h6", path),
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
  }, [path, query, collapsed, panel, sidebar]);
  useEffect(() => {
    const container = article.current;
    if (!container) return;
    const headings = Array.from(container.querySelectorAll("h2"));
    setCurrentSection(0);
    setSections(headings.map((el) => el.textContent ?? ""));
    if (hash) anchorTarget(container, hash)?.scrollIntoView?.();
    function trackSection() {
      if (!container || !headings.length) return;
      if (!container.clientHeight) return;
      const top = container.getBoundingClientRect().top + 36;
      const end = container.scrollTop > 0 && container.scrollTop + container.clientHeight >= container.scrollHeight - 2;
      setCurrentSection(end ? headings.length - 1 : Math.max(0, headings.findLastIndex((h) => h.getBoundingClientRect().top <= top)));
    }
    trackSection();
    const resize = new ResizeObserver(trackSection);
    resize.observe(container);
    container.addEventListener("scroll", trackSection, { passive: true });
    return () => {
      resize.disconnect();
      container.removeEventListener("scroll", trackSection);
    };
  }, [guide, hash]);

  function follow(next: string) {
    setPanel(null);
    setQuery("");
    // O mesmo lugar não muda nada no estado: a seção dele é levada à tela aqui.
    const again = next === location && next.split("#")[1];
    if (again && article.current) anchorTarget(article.current, again)?.scrollIntoView?.();
    if (next === location && !again) article.current?.scrollTo?.(0, 0);
    setHistory((old) => old.at(-1) === next ? old : [...old, next]);
  }
  return (
    <div ref={sidebarRef} className="av-docs-library flex min-h-0 flex-1 flex-col overflow-clip">
      <header className="border-line flex items-center gap-1 border-b px-2 py-2">
        <DialogTitle className={sidebar ? "flex w-58 items-center gap-2 ps-3 font-semibold" : "sr-only"}>
          <BookOpen aria-hidden className="text-running size-4" />{t("docs.title")}
        </DialogTitle>
        {!sidebar && <PlainButton className={iconButton} aria-label={t("docs.guides")} title={t("docs.guides")}
          aria-expanded={panel === "guides"} onClick={() => setPanel(panel === "guides" ? null : "guides")}>
          <Menu aria-hidden className="size-4" />
        </PlainButton>}
        {history.length > 1 && <PlainButton className={iconButton}
          aria-label={t("docs.back")} title={t("docs.back")} onClick={() => {
            setPanel(null);
            setQuery("");
            setHistory((old) => old.slice(0, -1));
          }}>
          <ArrowLeft aria-hidden className="size-4" />
        </PlainButton>}
        <nav aria-label={t("docs.path")} className="flex min-w-0 flex-1 items-center gap-2 px-2 text-sm">
          {page?.id !== "central" && <>
            <PlainButton className={iconButton} aria-label={t("docs.home")} title={t("docs.home")}
              onClick={() => follow(guidePath("central"))}>
              <House aria-hidden className="size-4" />
            </PlainButton>
            <ChevronRight aria-hidden className="text-muted-fg size-3.5 shrink-0" />
          </>}
          {sidebar && group && <>
            <span className="text-muted-fg shrink-0">{categories[group][language]}</span>
            <ChevronRight aria-hidden className="text-muted-fg size-3.5 shrink-0" />
          </>}
          <span aria-current="page" className="truncate font-medium">{page?.[language] ?? guide?.title}</span>
        </nav>
        {!index && sections.length > 0 && <PlainButton className={iconButton} aria-label={t("docs.sections")}
          title={t("docs.sections")} aria-expanded={panel === "sections"}
          onClick={() => setPanel(panel === "sections" ? null : "sections")}>
          <List aria-hidden className="size-4" />
        </PlainButton>}
        <PlainButton className={iconButton} aria-label={maximize} title={maximize} onClick={onExpand}>
          {expanded ? <Minimize2 aria-hidden className="size-4" /> : <Maximize2 aria-hidden className="size-4" />}
        </PlainButton>
        <DialogClose aria-label={t("inside.close")} className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
          <X aria-hidden className="size-4" />
        </DialogClose>
      </header>
      <div ref={indexRef} className="flex min-h-0 flex-1">
        {(sidebar || panel === "guides") && <nav aria-label={t("docs.title")}
          className={`border-line bg-muted/20 flex shrink-0 flex-col gap-3 border-e p-3 ${sidebar ? "w-60" : "w-full"}`}>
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
              <Collapsible key={group} open={!!words.length || !collapsed[group]} className="shrink-0"
                onOpenChange={(open) => setCollapsed((old) => ({ ...old, [group]: !open }))}>
                <CollapsibleTrigger disabled={!!words.length}
                  className="group flex w-full items-center justify-between border-0 bg-transparent px-2 text-xs font-semibold shadow-none disabled:opacity-100">
                  {categories[group][language]}
                  {!words.length && <ChevronRight aria-hidden className="text-muted-fg size-3.5 group-data-open:rotate-90" />}
                </CollapsibleTrigger>
                <CollapsiblePanel>
                  {entries.map((entry) => {
                    const selected = path === entry.path;
                    const Icon = icons[entry.icon];
                    return (
                      <PlainButton key={entry.id} ref={selected ? active : null} aria-current={selected ? "page" : undefined}
                        className="hover:bg-muted text-muted-fg aria-[current]:bg-running/10 aria-[current]:text-running aria-[current]:font-medium flex min-h-8 w-full items-center gap-2 rounded-md px-2 py-1 text-start text-sm"
                        onClick={() => follow(entry.path)}>
                        <Icon aria-hidden className="size-4 shrink-0" />
                        {entry[language]}
                      </PlainButton>
                    );
                  })}
                </CollapsiblePanel>
              </Collapsible>
            ))}
          </div>
          <p className="text-muted-fg shrink-0 px-2 text-xs tabular-nums">agent-vision {APP_VERSION}</p>
        </nav>}
        <article key={location} ref={article} inert={overlay}
          className={`av-doc min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain scroll-pt-5 ${overlay ? "hidden" : ""}`}>
          <div className="mx-auto max-w-[52rem] px-[clamp(1rem,3vw,2.75rem)] py-7">
            <h1 className="mb-5 text-2xl font-semibold tracking-tight text-balance">{guide?.title ?? "…"}</h1>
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
            {page && <nav className="border-line mt-10 grid grid-cols-2 gap-3 border-t pt-5">
              {[ordered[position - 1], ordered[position + 1]].map((neighbor, i) => neighbor && (
                <PlainButton key={neighbor.id}
                  className={`border-line hover:border-running hover:bg-muted/40 flex items-center gap-2 rounded-lg border p-3 text-sm ${i ? "col-start-2 justify-end text-end" : "text-start"}`}
                  onClick={() => follow(neighbor.path)}>
                  {!i && <ArrowLeft aria-hidden className="text-running size-4 shrink-0" />}
                  <span><span className="text-muted-fg block text-xs">{t(i ? "docs.next" : "docs.previous")}</span>
                    {neighbor[language]}</span>
                  {!!i && <ArrowRight aria-hidden className="text-running size-4 shrink-0" />}
                </PlainButton>
              ))}
            </nav>}
          </div>
        </article>
        {sections.length > 0 && (index || panel === "sections") && (
          <nav aria-label={t("docs.sections")} className={`overflow-y-auto overscroll-contain px-4 py-7 ${index ? "w-56 shrink-0" : "flex-1"}`}>
            <p className="mb-3 text-sm font-semibold">{t("docs.sections")}</p>
            {sections.map((label, i) => (
              <PlainButton key={`${label}-${i}`} ref={currentSection === i ? currentLink : null}
                aria-current={currentSection === i ? "location" : undefined}
                className="border-line text-muted-fg hover:text-fg aria-[current]:border-running aria-[current]:text-running block w-full border-s-2 px-3 py-1.5 text-start text-[0.8125rem] leading-5 wrap-anywhere"
                onClick={() => {
                  setPanel(null);
                  requestAnimationFrame(() => article.current?.querySelectorAll("h2")[i]?.scrollIntoView?.({ block: "start" }));
                }}>
                {label}
              </PlainButton>
            ))}
          </nav>
        )}
      </div>
    </div>
  );
}
