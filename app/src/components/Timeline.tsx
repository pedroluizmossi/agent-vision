import { useMemo } from "react";
import {
  AlertTriangleIcon,
  BrainIcon,
  CheckCircle2Icon,
  CircleDotIcon,
  FilePenIcon,
  GlobeIcon,
  InfoIcon,
  TerminalIcon,
  WrenchIcon,
  XCircleIcon,
} from "lucide-react";
import { Streamdown } from "streamdown";
import { STATUS_LABEL, type TaskEvent } from "@/api";
import {
  CodeBlock,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockActions,
  CodeBlockLine,
} from "@/components/ui/code-block";
import { Message, MessageContent } from "@/components/ui/message";
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceDescription,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace";
import { cost, timeOfDay, toolSummary } from "@/format";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { buildTimeline, type TimelineItem } from "@/lib/timeline";
import { cn } from "@/lib/utils";

interface Props {
  events: TaskEvent[];
  running: boolean;
  showTechnical: boolean;
}

export function Timeline({ events, running, showTechnical }: Props) {
  const items = useMemo(() => buildTimeline(events), [events]);
  const visible = showTechnical ? items : items.filter((i) => i.kind !== "technical");

  return (
    <Trace className="gap-3">
      {visible.map((item) => (
        <TimelineEntry key={item.key} item={item} running={running} />
      ))}
      {running && (
        <TraceLine status="running">
          <TraceIcon>
            <CircleDotIcon />
          </TraceIcon>
          <TraceTitle>Trabalhando…</TraceTitle>
        </TraceLine>
      )}
    </Trace>
  );
}

function When({ ts }: { ts: string }) {
  return <TraceDescription className="font-mono text-xs">{timeOfDay(ts)}</TraceDescription>;
}

function TimelineEntry({ item, running }: { item: TimelineItem; running: boolean }) {
  switch (item.kind) {
    case "message":
      return (
        <Message>
          <MessageContent>
            <Markdown text={item.event.text} />
          </MessageContent>
        </Message>
      );

    case "thinking":
      return (
        <TraceCollapsible>
          <TraceCollapsibleTrigger>
            <TraceLine>
              <TraceIcon>
                <BrainIcon />
              </TraceIcon>
              <TraceTitle>Raciocínio</TraceTitle>
              <When ts={item.event.ts} />
            </TraceLine>
          </TraceCollapsibleTrigger>
          <TraceCollapsibleContent>
            <Markdown text={item.event.text} className="text-muted-foreground" />
          </TraceCollapsibleContent>
        </TraceCollapsible>
      );

    case "tool":
      return <ToolEntry item={item} running={running} />;

    case "status":
      return (
        <TraceLine>
          <TraceIcon>
            <CircleDotIcon />
          </TraceIcon>
          <TraceTitle>
            {item.event.status === "running" ? "Iniciou" : STATUS_LABEL[item.event.status]}
          </TraceTitle>
          <When ts={item.event.ts} />
        </TraceLine>
      );

    case "result": {
      const e = item.event;
      return (
        <TraceLine
          status={e.is_error ? "error" : undefined}
          className={e.is_error ? undefined : "text-completed"}
        >
          <TraceIcon>{e.is_error ? <XCircleIcon /> : <CheckCircle2Icon />}</TraceIcon>
          <TraceTitle>{e.is_error ? "Terminou com erro" : "Concluído"}</TraceTitle>
          {e.cost_usd != null && <TraceDescription>{cost(e.cost_usd)}</TraceDescription>}
          <When ts={e.ts} />
        </TraceLine>
      );
    }

    case "error":
      return (
        <TraceLine status="error">
          <TraceIcon>
            <AlertTriangleIcon />
          </TraceIcon>
          <TraceTitle className="whitespace-normal">{item.event.message}</TraceTitle>
          <When ts={item.event.ts} />
        </TraceLine>
      );

    case "technical": {
      const e = item.event;
      const text =
        e.type === "session_started"
          ? `sessão ${e.session_id}${e.model ? ` · ${e.model}` : ""}`
          : e.line;
      return (
        <TraceLine className={cn("opacity-70", e.type === "stderr" && "text-cancelled")}>
          <TraceIcon>
            <InfoIcon />
          </TraceIcon>
          <TraceTitle className="font-mono text-xs whitespace-normal break-all">{text}</TraceTitle>
          <When ts={e.ts} />
        </TraceLine>
      );
    }
  }
}

const TOOL_ICONS: Record<string, typeof WrenchIcon> = {
  Bash: TerminalIcon,
  shell: TerminalIcon,
  Edit: FilePenIcon,
  Write: FilePenIcon,
  MultiEdit: FilePenIcon,
  file_change: FilePenIcon,
  WebFetch: GlobeIcon,
  WebSearch: GlobeIcon,
  web_search: GlobeIcon,
};

function ToolEntry({
  item,
  running,
}: {
  item: Extract<TimelineItem, { kind: "tool" }>;
  running: boolean;
}) {
  const { call, result } = item;
  const name = call?.name ?? "resultado";
  const Icon = TOOL_ICONS[name] ?? WrenchIcon;
  const failed = result?.is_error ?? false;
  // Sem resultado ainda: rodando enquanto a tarefa roda; senão ficou sem saída.
  const awaiting = call?.id != null && !result;
  const status = failed ? "error" : awaiting && running ? "running" : undefined;
  const summary = call ? toolSummary(call.input) : "";
  const isShell = name === "Bash" || name === "shell";

  return (
    <TraceCollapsible>
      <TraceCollapsibleTrigger>
        <TraceLine status={status}>
          <TraceIcon>
            <Icon />
          </TraceIcon>
          <TraceTitle>
            <span className="text-foreground font-medium">{name}</span>
            {summary && <span className="ml-2 font-mono text-xs">{summary}</span>}
          </TraceTitle>
          <When ts={(call ?? result)!.ts} />
        </TraceLine>
      </TraceCollapsibleTrigger>
      <TraceCollapsibleContent className="flex flex-col gap-2">
        {call && call.input != null && (
          <Code
            value={isShell && summary ? summary : JSON.stringify(call.input, null, 2)}
            language={isShell ? "bash" : "json"}
          />
        )}
        {result ? (
          <Code value={result.output || "(sem saída)"} language="ansi" error={failed} />
        ) : (
          awaiting && <span className="text-xs">{running ? "Aguardando saída…" : "Sem saída."}</span>
        )}
      </TraceCollapsibleContent>
    </TraceCollapsible>
  );
}

function Code({ value, language, error }: { value: string; language: string; error?: boolean }) {
  const lines = useHighlightedCode(value, language);
  return (
    <CodeBlock size="sm" variant={error ? "destructive" : "default"}>
      <CodeBlockActions>
        <CodeBlockCopyButton value={value} />
      </CodeBlockActions>
      <CodeBlockContent wrap className="max-h-80">
        {lines.map((line, i) => (
          <CodeBlockLine key={i}>{line}</CodeBlockLine>
        ))}
      </CodeBlockContent>
    </CodeBlock>
  );
}

export function Markdown({ text, className }: { text: string; className?: string }) {
  return (
    <Streamdown className={cn("text-sm leading-relaxed [&>*:first-child]:mt-0", className)}>
      {text}
    </Streamdown>
  );
}
