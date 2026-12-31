import { lazy, Suspense } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, EllipsisIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Tabs, TabsList, TabsTab } from "@ui-sdk/react/tabs";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { Collapsible, CollapsibleTrigger, CollapsiblePanel } from "@ui-sdk/react/collapsible";
import { ChevronDownIcon } from "lucide-react";
import { PluginCompose } from "./PluginCompose";
import { PluginDelegate, PluginField, PluginProject, PluginSearch, PluginTaskLink } from "./PluginControls";
import { Streamdown } from "streamdown";
import { Button } from "@ui-sdk/react/button";

import type { PluginBlock, PluginInteraction } from "@/api";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";

const tones = {
  info: "text-running", accent: "text-preparing", danger: "text-failed",
  warning: "text-cancelled", success: "text-completed", muted: "text-muted-fg",
};

const McpAppHost = lazy(() => import("./mcp-apps/McpAppHost"));

// A origem não é confiável. Só formatação local, sem HTML, mídia, links ou embeds.
const elements = ["p", "strong", "em", "del", "blockquote", "ul", "ol", "li", "br", "hr",
  "h1", "h2", "h3", "h4", "h5", "h6", "pre", "code"];

export default function PluginBlocks({ blocks, busy, send, dismiss, plugin, projectId }: {
  dismiss?: () => void;
  plugin?: string;
  projectId?: string;
  blocks: PluginBlock[]; busy: boolean;
  /** `sent` só roda quando o plugin responde sem erro. */
  send: (input: PluginInteraction, sent?: () => void) => void;
}) {
  const { t } = useTranslation();
  return blocks.map((block, index) => {
    const key = block.type + index;
    switch (block.type) {
      case "markdown":
        return <Streamdown key={key} mode="static" skipHtml allowedElements={elements} rehypePlugins={[]}
          controls={false} components={{ strong: ({ children }) => <strong>{children}</strong>, code: ({ children }) => <code>{children}</code> }}>{block.text}</Streamdown>;
      case "table":
        return <div key={key} className="overflow-x-auto rounded-md border border-line">
          <table className="w-full text-left text-sm">
            <thead className="bg-muted"><tr>{block.columns.map((title, i) =>
              <th key={i} scope="col" className="px-3 py-2 font-medium">{title}</th>)}</tr></thead>
            <tbody>{block.rows.map((row, i) => <tr className="border-t border-line" key={i}>
              {row.map((cell, j) => <td key={j} className="px-3 py-2">{cell}</td>)}
            </tr>)}</tbody>
          </table>
        </div>;
      case "chart": {
        const max = Math.max(...block.points.map((p) => p.value)) || 1;
        return <figure key={key} className="space-y-2 rounded-md border border-line p-3">
          <figcaption className="font-medium">{block.label}</figcaption>
          {block.points.map((p, i) => <div key={i} className="grid grid-cols-[30%_1fr_auto] items-center gap-3">
            <span>{p.label}</span>
            <div aria-hidden className="h-2 overflow-hidden rounded-pill bg-muted">
              <div className="h-full rounded-pill bg-primary" style={{ width: (p.value / max) * 100 + "%" }} />
            </div>
            <span className="tabular-nums">{count(p.value)}</span>
          </div>)}
        </figure>;
      }
      case "compose":
        return <PluginCompose key={key + block.id + block.prompt} block={block} send={send} busy={busy} />;
      case "delegate":
        return <PluginDelegate key={key} block={block} busy={busy} send={send} dismiss={dismiss} />;
      case "search":
        return <PluginSearch key={key + block.id} block={block} busy={busy} send={send} />;
      case "tabs":
        return <Tabs key={key} className="@container min-w-0" value={block.value} onValueChange={(value) => {
          if (value && !busy) send({ id: block.id, values: { value: String(value) } });
        }}>
          <TabsList aria-label={block.label}
            className="flex-wrap @max-[44rem]:grid @max-[44rem]:grid-cols-[repeat(auto-fit,minmax(min(100%,6.5rem),1fr))] @max-[44rem]:gap-1 @max-[44rem]:border-0">
            {block.options.map((o) => <TabsTab key={o.id} value={o.id}
              className={cx(
                "h-auto min-h-8 min-w-0 max-w-full justify-center py-1 hover:bg-current/5 data-selected:border-current data-selected:bg-current/10 data-selected:font-semibold",
                "@max-[44rem]:mb-0 @max-[44rem]:gap-1 @max-[44rem]:rounded-md @max-[44rem]:border-0 @max-[44rem]:px-1 @max-[44rem]:text-xs @max-[44rem]:data-selected:ring-1 @max-[44rem]:data-selected:ring-inset @max-[44rem]:data-selected:ring-current/60",
                o.tone ? tones[o.tone] : "data-selected:text-primary",
              )}>
              <span className="min-w-0 whitespace-normal wrap-anywhere">{o.label}</span>
              {o.count != null && <span className="rounded-pill bg-current/15 px-1.5 text-xs tabular-nums">{count(o.count)}</span>}
            </TabsTab>)}
          </TabsList>
        </Tabs>;
      case "progress":
        return <div key={key} className="grid gap-1.5">
          <div className="flex justify-between gap-2 text-xs text-muted-fg"><span>{block.label}</span>
            <span className="font-medium text-completed">{count(Math.round(block.value * 100 / block.max))}%</span></div>
          <Progress aria-label={block.label} value={block.value} max={block.max}>
            <ProgressTrack className="h-2 overflow-hidden rounded-pill bg-muted">
              <ProgressIndicator className="h-full rounded-pill bg-completed" />
            </ProgressTrack>
          </Progress>
        </div>;
      case "list": {
        const list = <ul key={key} className="divide-y divide-line">
          {block.items.map((row) => {
            const text = <span className="min-w-0 flex-1">
              <span className={row.checked ? "text-muted-fg line-through" : undefined}>{row.label}</span>
              {row.detail && <span className="block text-xs text-muted-fg">{row.detail}</span>}
            </span>;
            const content = typeof row.checked === "boolean" ? (
              <label className="flex min-w-0 flex-1 items-start gap-2">
                <Checkbox aria-label={row.label} checked={row.checked} disabled={busy}
                  onCheckedChange={(checked) => send({ id: block.id, values: { item: row.id, checked: String(checked) } })}>
                  <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
                </Checkbox>{text}
              </label>
            ) : text;
            return <li key={row.id} className="py-2">
              {block.menu.length ? <Menu onAction={(value) => {
                if (!busy) send({ id: block.id, values: { item: row.id, action: String(value) } });
              }}>
                <MenuContextTrigger className="flex items-center gap-2">
                  {content}
                  {block.tone && !row.checked && <span aria-hidden className={cx("size-2 shrink-0 rounded-pill bg-current", tones[block.tone])} />}
                  <MenuTrigger disabled={busy} aria-label={t("plugins.rowMenu", { item: row.label })}>
                    <EllipsisIcon aria-hidden className="size-4" />
                  </MenuTrigger>
                </MenuContextTrigger>
                <MenuContent>{block.menu.map((choice) =>
                  <MenuItem key={choice.id} value={choice.id} disabled={busy}>{choice.label}</MenuItem>)}</MenuContent>
              </Menu> : content}
              {(row.project || row.task) && <div className="ml-6 flex flex-wrap items-center gap-2">
                {row.project && <PluginProject id={row.project} />}
                {row.task && <PluginTaskLink id={row.task} dismiss={dismiss} />}
              </div>}
            </li>;
          })}
        </ul>;
        if (!block.group) return list;
        return <Collapsible defaultOpen key={key + block.id}>
          <CollapsibleTrigger className={cx("flex w-full items-center gap-2 py-2 font-medium", block.tone && tones[block.tone])}>
            <ChevronDownIcon aria-hidden className="size-4" />
            {block.tone && <span aria-hidden className="size-2 rounded-pill bg-current" />}
            {block.group}
          </CollapsibleTrigger>
          <CollapsiblePanel>{list}</CollapsiblePanel>
        </Collapsible>;
      }
      case "button":
        return <Button key={key} onClick={() => send({ id: block.id, values: {} })} disabled={busy}>{block.label}</Button>;
      case "mcp_app":
        return plugin ? (
          <Suspense key={key + block.uri} fallback={null}>
            <McpAppHost
              kind="plugin"
              sourceId={plugin}
              uri={block.uri}
              title={block.title}
              height={block.height}
              fullBleed={block.full_bleed}
              projectId={projectId}
            />
          </Suspense>
        ) : null;
      case "form":
        return <form key={key + block.id + JSON.stringify(block.inputs.map((f) => f.value ?? null))} autoComplete="off" className={block.inline ? "flex items-center gap-2" : "grid gap-3 rounded-md border border-line p-3"}
          onSubmit={(e) => {
            e.preventDefault();
            e.stopPropagation();
            const form = e.currentTarget;
            const data = new FormData(form);
            // O formulário em linha esvazia para o próximo só depois que o plugin aceita: numa falha, o texto fica.
            send({ id: block.id, values: Object.fromEntries(block.inputs.map((f) => [f.id, String(data.get(f.id) ?? "")])) },
              block.inline ? () => form.reset() : undefined);
          }}>
          {block.inputs.map((field) => <div className="grid min-w-0 flex-1 gap-1" key={field.id}>
            {!block.inline && <span>{field.label}</span>}
            <PluginField field={field} busy={busy} />
          </div>)}
          <Button type="submit" disabled={busy} className="justify-self-start bg-primary text-primary-fg">{block.label}</Button>
        </form>;
    }
  });
}
