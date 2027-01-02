import { taskRequest } from "@/lib/task-name";
import { cloneElement, lazy, Suspense, useId, useMemo, useState, type CSSProperties, type MouseEvent, type ReactElement, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import {
  ArrowDownLeftIcon,
  ArrowRightIcon,
  ArrowUpRightIcon,
  CheckCheckIcon,
  CheckIcon,
  ChevronDownIcon,
  CircleXIcon,
  EyeIcon,
  FileCheckIcon,
  LockIcon,
  MessagesSquareIcon,
  SendIcon,
  ShieldQuestionIcon,
  ShuffleIcon,
  SquareArrowOutUpRightIcon,
  UserIcon,
} from "lucide-react";
import { Avatar, AvatarFallback } from "@ui-sdk/react/avatar";
import { Button } from "@ui-sdk/react/button";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Tree, TreeGroup, TreeItem, TreeItemCheckbox, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import { AGENT_LABEL, type AgentKind, type AgentLink, type AgentMessage, type NodeRef, type Task } from "@/api";
import { TaskCli, TaskFace } from "./TaskFace";
import { AGENT_BRAND } from "@/lib/brands";
import {
  buildCommsTree,
  subagentOwners,
  continuesPrevious,
  direction,
  filterByAgents,
  initials,
  participantColor,
  receiverKey,
  senderKey,
  USER_KEY,
  participantNames,
  messageTime,
  nodeAgent,
  nodeKey,
  sameNode,
  sortMessages,
  stages,
  treeBranches,
  treeSize,
  useCommsTree,
  useCommsView,
  type CommsTreeItem,
  type Stage,
} from "@/lib/comms";
import { cx } from "@/lib/cx";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { count, dateTime, shortId } from "@/lib/format";
import { useProjectSessions } from "@/lib/sessions";
import { useUserSettings } from "@/lib/settings-context";
import { CommsLanes, laneLabels } from "./CommsLanes";
import { needsUser } from "./WaitReason";
import { Markdown } from "./Content";
import { BrandDot, StatusDot } from "./StatusBadge";

/** Como a aba mostra as mensagens: o fio ou o diagrama de raias (lembrado em `av.commsLayout`). */
type MessageLayout = "list" | "lanes" | "flow";

// O React Flow só carrega para quem abre o fluxo.
const CommsFlow = lazy(() => import("./CommsFlow"));

/** Como mostrar um nó: título da sessão (da lista local) e agent das tarefas conhecidas. */
interface Names {
  current: NodeRef;
  title: (node: NodeRef) => string | null;
  agent: (node: NodeRef) => AgentKind | null;
  /** A tarefa do nó, quando ela está na árvore: o avatar vira o rosto dela (`TaskFace`). */
  task: (node: NodeRef) => Task | null;
  /** O link de um nó. O subagente da CLI de uma tarefa abre na tela dela; as outras sessões, na delas. */
  link: (node: NodeRef) => ReactElement<{ className?: string; title?: string; children?: ReactNode; onClick?: (event: MouseEvent) => void }>;
}

/**
 * Aba Comunicação de uma sessão ou tarefa: quem criou o nó, quem ele criou, a árvore inteira e as
 * mensagens trocadas com outros agents. `taskAgents` diz o agent das tarefas da árvore; `tasks`, as tarefas, para
 * quem fala ganhar o rosto delas (as sessões continuam com as iniciais na cor do nome, que as distinguem).
 */
export function CommsPanel({ node, taskAgents, tasks }: {
  node: NodeRef;
  taskAgents?: ReadonlyMap<string, AgentKind>;
  tasks?: readonly Task[];
}) {
  const { t } = useTranslation();
  const view = useCommsView(node);
  const tree = useCommsTree(node);
  const sessions = useProjectSessions().data?.sessions;
  const { commsShowInferred } = useUserSettings();
  // Os agents marcados na árvore, com o nó em que foram marcados: abrir outra tarefa recomeça.
  const [marked, setMarked] = useState<{ node: string; keys: string[] } | null>(null);
  const [chosen, setLayout] = usePersistentState<MessageLayout | null>("av.commsLayout", null);

  const owners = useMemo(() => subagentOwners(tree.data), [tree.data]);

  const names = useMemo<Names>(() => {
    const titles = new Map((sessions ?? []).map((s) => [`${s.agent}:${s.id}`, s.title]));
    return {
      current: node,
      title: (n) => (n.kind === "session" ? (titles.get(`${n.agent}:${n.id}`) ?? null) : null),
      agent: (n) => nodeAgent(n, taskAgents),
      task: (n) => (n.kind === "task" ? (tasks?.find((other) => other.id === n.id) ?? null) : null),
      link: (n) => {
        if (n.kind === "task") return <Link to="/tasks/$taskId" params={{ taskId: n.id }} search={(s) => ({ ...s, subagent: undefined })} />;
        const owner = owners.get(nodeKey(n)) ?? (node.kind === "task" ? node.id : null);
        return owner
          ? <Link to="/tasks/$taskId" params={{ taskId: owner }} search={{ subagent: n.id }} />
          : <Link to="/sessions/$agent/$sessionId" params={{ agent: n.agent, sessionId: n.id }} />;
      },
    };
  }, [sessions, taskAgents, tasks, node, owners]);

  if (view.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("comms.loading")}</p>;
  if (view.isError) {
    return (
      <div className="flex flex-wrap items-center gap-3">
        <p role="alert" className="text-failed text-sm">{t("comms.error")}</p>
        <Button onClick={() => void view.refetch()} disabled={view.isFetching}>{t("session.retry")}</Button>
      </div>
    );
  }

  const { parents, children } = view.data;
  const root = tree.data ? buildCommsTree(tree.data) : null;
  const showTree = !!root && treeSize(root) > 1;
  // Quem está na árvore já aparece nela, com link: aqui só fica quem ela não mostra (o filho ainda não indexado).
  const inTree = new Set(showTree ? tree.data!.nodes.map((n) => nodeKey(n.node)) : []);
  const loose = tree.isPending ? [] : children.filter((link) => !link.child || !inTree.has(nodeKey(link.child)));
  const all = sortMessages(showTree ? tree.data!.messages : view.data.messages);
  const known = commsShowInferred ? all : all.filter((m) => m.confidence !== "inferred");
  const hidden = all.length - known.length;
  // Sem escolha guardada, uma tarefa que delegou ou foi delegada abre no fluxo; o resto, na lista.
  // Sem mensagens não há fluxo a desenhar, e a lista ainda mostra os agents.
  const layout = known.length === 0 ? "list" : chosen ?? (node.kind === "task" && [...parents, ...children].some((link) => link.kind === "delegate") ? "flow" : "list");
  // A raiz abre com tudo; um agent do meio da árvore, com o que é dele. O fluxo é sempre o da árvore inteira.
  const here = nodeKey(node);
  const picked = new Set(!showTree || layout === "flow" ? [] : marked?.node === here ? marked.keys : root.key === here ? [] : [here]);
  const messages = filterByAgents(known, picked);
  const filter = showTree && layout !== "flow" && (
    <AgentFilter
      root={root}
      truncated={tree.data!.truncated}
      names={names}
      user={known.filter((m) => senderKey(m) === USER_KEY || receiverKey(m) === USER_KEY).length}
      picked={picked}
      onChange={(keys) => setMarked({ node: here, keys })}
    />
  );

  if (parents.length === 0 && children.length === 0 && !showTree && all.every((m) => m.tag === "user" || m.tag === "reply")) {
    return (
      <div className="border-line text-muted-fg flex flex-col items-center gap-2 rounded-lg border border-dashed px-4 py-8 text-center text-sm">
        <MessagesSquareIcon aria-hidden className="size-5" />
        <p className="text-fg font-medium">{t("comms.empty")}</p>
        <p className="max-w-md text-xs">{t("comms.emptyHint")}</p>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-6">
      {/* O fluxo já mostra quem chamou; sem pai, não há o que dizer. */}
      {parents.length > 0 && layout !== "flow" && (
        <section aria-labelledby="comms-parents" className="flex flex-col gap-2">
          <h3 id="comms-parents" className="text-sm font-semibold">{t("comms.parents")}</h3>
          <ul className="flex flex-col gap-1.5">
            {parents.map((link) => (
              <LinkRow key={nodeKey(link.parent)} link={link} other={link.parent} names={names} />
            ))}
          </ul>
        </section>
      )}

      {loose.length > 0 && (
        <section aria-labelledby="comms-children" className="flex flex-col gap-2">
          <h3 id="comms-children" className="flex items-baseline gap-2 text-sm font-semibold">
            {t("comms.children")}
            <span className="text-muted-fg font-normal tabular-nums">{count(loose.length)}</span>
          </h3>
          <ul className="flex flex-col gap-1.5">
            {loose.map((link, i) => (
              <LinkRow
                key={link.child ? nodeKey(link.child) : `${link.created_at ?? ""}:${link.label ?? ""}:${i}`}
                link={link}
                other={link.child}
                names={names}
              />
            ))}
          </ul>
        </section>
      )}

      {filter}

      <section aria-labelledby="comms-messages" className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h3 id="comms-messages" className="flex items-baseline gap-2 text-sm font-semibold">
            {t("comms.messages")}
            {messages.length > 0 && <span className="text-muted-fg font-normal tabular-nums">{count(messages.length)}</span>}
          </h3>
          {known.length > 0 && (
            <SegmentedControl
              aria-label={t("comms.layout")}
              value={layout}
              onValueChange={(value) => value && setLayout(value as MessageLayout)}
              className="ms-auto text-xs"
            >
              <SegmentedControlIndicator />
              <SegmentedControlItem value="list">{t("comms.layout.list")}</SegmentedControlItem>
              <SegmentedControlItem value="flow">{t("comms.layout.flow")}</SegmentedControlItem>
              <SegmentedControlItem value="lanes">{t("comms.layout.lanes")}</SegmentedControlItem>
            </SegmentedControl>
          )}
        </div>
        {messages.length === 0 ? (
          <p className="text-muted-fg text-sm">{t(picked.size > 1 ? "comms.noTreeMessages" : "comms.noMessages")}</p>
        ) : layout === "flow" ? (
          <Suspense fallback={<p role="status" className="av-shimmer text-muted-fg text-sm">{t("comms.loading")}</p>}>
            <CommsFlow messages={messages} names={names} root={root} reviews={tree.data?.reviews} thread={(list) => <ChatThread messages={list} names={names} />} />
          </Suspense>
        ) : layout === "lanes" ? (
          <CommsLanes messages={messages} names={names} root={root} filter={filter} />
        ) : (
          <ChatThread messages={messages} names={names} />
        )}
        {hidden > 0 && <p className="text-muted-fg text-xs">{t("comms.inferredHidden", { count: hidden })}</p>}
      </section>
    </div>
  );
}

/** Link para a sessão ou tarefa; o próprio nó aparece como texto. */
function NodeName({ node, name, label, names }: {
  node: NodeRef | null;
  name?: string | null;
  label?: string | null;
  names: Names;
}) {
  const { t } = useTranslation();
  if (!node) {
    return <span className="min-w-0 truncate">{name || t("comms.unknown")}</span>;
  }
  const agent = names.agent(node);
  const text = names.title(node) || label || name
    || t(node.kind === "task" ? "comms.task" : "comms.session", { id: shortId(node.id) });
  const dot = agent && <BrandDot brand={AGENT_BRAND[agent]} />;
  const agentName = agent && <span className="sr-only">{AGENT_LABEL[agent]}: </span>;
  if (sameNode(node, names.current)) {
    return (
      <span className="inline-flex min-w-0 items-center gap-1.5">
        {dot}
        <span className="truncate font-medium">{t("comms.thisNode")}</span>
      </span>
    );
  }
  const link = cloneElement(names.link(node), { className: "min-w-0 truncate", title: text }, agentName, text);
  return <span className="inline-flex min-w-0 items-center gap-1.5">{dot}{link}</span>;
}

function Tag({ children, className, title }: { children: ReactNode; className?: string; title?: string }) {
  return (
    <span title={title} className={cx("border-line inline-flex items-center gap-1 rounded-pill border px-2 py-px text-xs whitespace-nowrap", className)}>
      {children}
    </span>
  );
}

function ConfidenceTag({ confidence }: { confidence: AgentLink["confidence"] }) {
  const { t } = useTranslation();
  if (confidence === "exact") return null;
  return (
    <Tag className="text-queued border-queued/40" title={t(`comms.confidence.${confidence}Hint`)}>
      <ShuffleIcon aria-hidden className="size-3" />
      {t(`comms.confidence.${confidence}`)}
    </Tag>
  );
}

function EncryptedNote() {
  const { t } = useTranslation();
  return (
    <div className="border-line bg-muted flex items-start gap-2 rounded-md border px-2.5 py-2 text-xs">
      <LockIcon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0" />
      <p>
        <span className="font-medium">{t("comms.encrypted")}</span>
        <span className="text-muted-fg"> · {t("comms.encryptedHint")}</span>
      </p>
    </div>
  );
}

function LinkRow({ link, other, names }: { link: AgentLink; other: NodeRef | null; names: Names }) {
  const { t } = useTranslation();
  return (
    <li className="border-line flex flex-col gap-1.5 rounded-lg border px-3 py-2 text-sm">
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <NodeName node={other} label={link.label} names={names} />
        <Tag>{t(`comms.kind.${link.kind}`)}</Tag>
        {link.agent_type && <Tag className="text-muted-fg">{t("comms.agentType", { type: link.agent_type })}</Tag>}
        <ConfidenceTag confidence={link.confidence} />
        {!other && <span className="text-muted-fg text-xs">{t("comms.childPending")}</span>}
        {link.created_at && (
          <time dateTime={link.created_at} className="text-muted-fg ms-auto text-xs tabular-nums">{dateTime(link.created_at)}</time>
        )}
      </div>
      {other && link.label && names.title(other) && link.label !== names.title(other) && (
        <p className="text-muted-fg truncate text-xs">{link.label}</p>
      )}
      {link.prompt_state === "encrypted" ? (
        <EncryptedNote />
      ) : link.prompt && link.prompt !== link.label ? (
        <p className="text-muted-fg line-clamp-2 text-xs whitespace-pre-wrap" title={link.prompt}>{link.prompt}</p>
      ) : null}
    </li>
  );
}

const STAGE_ICON = { sent: SendIcon, delivered: CheckCheckIcon, read: EyeIcon } as const;

function stageText(stage: Stage, t: TFunction) {
  const name = t(`comms.stage.${stage.stage}`);
  if (!stage.reached) return t("comms.stageNotYet", { stage: name });
  return stage.at ? t("comms.stageAt", { stage: name, when: dateTime(stage.at) }) : t("comms.stageNoTime", { stage: name });
}

function MessageStages({ message }: { message: AgentMessage }) {
  const { t } = useTranslation();
  if (message.status === "failed") {
    const text = message.sent_at
      ? t("comms.stageAt", { stage: t("comms.stage.failed"), when: dateTime(message.sent_at) })
      : t("comms.stage.failed");
    return (
      <span className="text-failed inline-flex items-center gap-1 text-xs font-medium" title={text}>
        <CircleXIcon aria-hidden className="size-3.5" />
        <span className="sr-only">{text}</span>
        <span aria-hidden>{t("comms.stage.failed")}</span>
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1.5" role="group" aria-label={t("comms.status")}>
      {stages(message).map((stage) => {
        const Icon = STAGE_ICON[stage.stage];
        const text = stageText(stage, t);
        return (
          <span key={stage.stage} title={text} className={cx("inline-flex", stage.reached ? "text-completed" : "text-muted-fg opacity-50")}>
            <Icon aria-hidden className="size-3.5" />
            <span className="sr-only">{text}</span>
          </span>
        );
      })}
    </span>
  );
}

const DIRECTION_ICON = { sent: ArrowUpRightIcon, received: ArrowDownLeftIcon, other: ArrowRightIcon } as const;

/** Cor do participante nas propriedades `--chat`, misturada com os tokens do tema no CSS. */
const chatColor = (key: string) => ({ "--chat": participantColor(key) }) as CSSProperties;

/**
 * Fio de mensagens como um chat em grupo: cada participante com avatar e cor própria, as mensagens
 * deste agent à direita e as dos outros à esquerda. Mensagens seguidas do mesmo remetente para o
 * mesmo destino ficam juntas, sem repetir o cabeçalho.
 */
/** O papel da mensagem entre tarefas do av: instrução, pergunta ou aviso (ADR 0026). */
function MessageTagChip({ tag }: { tag: NonNullable<AgentMessage["tag"]> }) {
  const { t } = useTranslation();
  const tone = tag === "question" ? "text-waiting border-waiting/40" : tag === "urgent_notice" ? "text-failed border-failed/40" : "text-muted-fg border-line";
  return <Tag className={tone}>{t(`comms.tag.${tag}`)}</Tag>;
}

function ChatThread({ messages, names }: { messages: AgentMessage[]; names: Names }) {
  const short = useMemo(() => participantNames(messages), [messages]);
  return (
    <ol className="flex flex-col">
      {messages.map((m, i) => (
        <MessageItem key={m.id} message={m} names={names} short={short} continued={continuesPrevious(messages[i - 1], m)} />
      ))}
    </ol>
  );
}

/** Nome do participante no chat: o curto (`delta`), com o título da sessão ao lado quando diferente. */
function Speaker({ user, node, name, names, short }: {
  user: boolean;
  node: NodeRef | null;
  name: string | null;
  names: Names;
  short: Map<string, string>;
}) {
  const { t } = useTranslation();
  const chat = (node && (names.task(node)?.role || short.get(nodeKey(node)))) || name;
  const title = node ? names.title(node) : null;
  const current = sameNode(node, names.current);
  const main = user ? t("comms.you") : current ? t("comms.thisNode") : chat || title || (node ? t(node.kind === "task" ? "comms.task" : "comms.session", { id: shortId(node.id) }) : t("comms.unknown"));
  const extra = !current && title && title !== main ? title : null;
  const text = (
    <>
      <span className="font-semibold text-[color-mix(in_oklab,var(--chat)_75%,var(--color-fg))]">{main}</span>
      {extra && <span className="text-muted-fg truncate font-normal"> · {extra}</span>}
    </>
  );
  const className = "inline-flex min-w-0 items-baseline gap-0 truncate";
  if (!node || current) return <span className={className}>{text}</span>;
  return cloneElement(names.link(node), { className, title: extra ?? (node.kind === "task" ? `${main} · ${shortId(node.id)}` : main) }, text);
}

/** A partir daqui a mensagem começa recolhida, com o botão para ver o resto. */
const isLong = (text: string) => text.length > 400 || text.split("\n").length > 8;

function MessageBody({ text }: { text: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const long = isLong(text);
  return (
    <>
      <div className={cx("min-w-0", long && !open && "max-h-36 overflow-hidden mask-b-from-70%")}>
        <Markdown text={text} className="min-w-0 wrap-anywhere" />
      </div>
      {long && (
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="self-start text-xs underline">
          {t(open ? "comms.less" : "comms.more")}
        </button>
      )}
    </>
  );
}

function MessageItem({ message, names, short, continued }: {
  message: AgentMessage;
  names: Names;
  short: Map<string, string>;
  continued: boolean;
}) {
  const { t } = useTranslation();
  const dir = direction(message, names.current);
  const DirIcon = DIRECTION_ICON[dir];
  const at = messageTime(message);
  const mine = dir === "sent";
  // A cor segue o nome curto (`delta`), o mesmo que a aba Conversa usa; sem nome, a chave do nó.
  const colorOf = (key: string, node: NodeRef | null, name: string | null) => (node && short.get(nodeKey(node))) || name || key;
  const from = colorOf(senderKey(message), message.from, message.from_name);
  const to = colorOf(receiverKey(message), message.to, message.to_name);
  const fromShort = (message.from && short.get(nodeKey(message.from))) || message.from_name;
  const avatarName = fromShort || (message.from && names.title(message.from)) || "";
  const faces = useUserSettings().agentFaces;
  const faceTask = faces && message.from ? names.task(message.from) : null;
  return (
    <li
      aria-label={t(`comms.direction.${dir}`)}
      style={chatColor(from)}
      className={cx("flex gap-2", mine && "flex-row-reverse", continued ? "mt-1" : "mt-3 first:mt-0")}
    >
      <div className="w-8 shrink-0">
        {!continued && faceTask && <TaskFace task={faceTask} size="md" metadata />}
        {!continued && !faceTask && (
          <Avatar className="size-8 overflow-hidden rounded-pill">
            <AvatarFallback
              className="flex size-8 items-center justify-center rounded-pill text-xs leading-none font-semibold text-on-chat"
              style={{ background: "var(--chat)" }}
            >
              {senderKey(message) === USER_KEY ? <UserIcon aria-hidden className="size-4" /> : <span aria-hidden="true">{initials(avatarName)}</span>}
            </AvatarFallback>
          </Avatar>
        )}
      </div>
      <div className={cx("flex max-w-[85%] min-w-0 flex-col gap-1", mine && "items-end")}>
        <div className={cx("flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm", mine && "flex-row-reverse", continued && "sr-only")}>
          <span className="inline-flex min-w-0 items-baseline gap-1.5">
            <Speaker user={senderKey(message) === USER_KEY} node={message.from} name={message.from_name} names={names} short={short} />
            {faceTask && <TaskCli task={faceTask} variant="icon" />}
            <ArrowRightIcon aria-hidden className="text-muted-fg size-3 shrink-0 self-center" />
            <span className="sr-only"> {t("comms.to")} </span>
            <span style={chatColor(to)} className="inline-flex min-w-0">
              <Speaker user={receiverKey(message) === USER_KEY} node={message.to} name={message.to_name} names={names} short={short} />
            </span>
          </span>
          <span className="text-muted-fg inline-flex items-center gap-1 text-xs">
            <DirIcon aria-hidden className="size-3" />
            {t(`comms.direction.${dir}`)}
          </span>
        </div>
        <div
          className={cx(
            "flex flex-col gap-1.5 rounded-lg border px-3 py-2 text-sm",
            "border-[color-mix(in_oklab,var(--chat)_35%,transparent)] bg-[color-mix(in_oklab,var(--chat)_12%,transparent)]",
            mine ? "rounded-se-sm" : "rounded-ss-sm",
            message.status === "failed" && "border-failed/60",
          )}
        >
          {(message.handback || message.tag || message.author?.approved || message.confidence !== "exact") && (
            <div className="flex flex-wrap items-center gap-1.5">
              {message.tag && <MessageTagChip tag={message.tag} />}
              {message.author?.approved && <Tag className="text-muted-fg">{t("transcript.author.approved")}</Tag>}
              {message.handback && (
                <Tag className="text-completed border-completed/40" title={t("comms.handbackHint")}>
                  <FileCheckIcon aria-hidden className="size-3" /> {t("comms.handback")}
                </Tag>
              )}
              <ConfidenceTag confidence={message.confidence} />
            </div>
          )}
          {message.content === "encrypted" ? (
            <EncryptedNote />
          ) : message.body ? (
            <MessageBody text={message.body} />
          ) : (
            <p className="text-muted-fg text-xs">{t("comms.missing")}</p>
          )}
        </div>
        <div className={cx("text-muted-fg flex items-center gap-2 px-1 text-xs", mine && "flex-row-reverse")}>
          {at && <time dateTime={at} className="tabular-nums">{dateTime(at)}</time>}
          <MessageStages message={message} />
        </div>
      </div>
    </li>
  );
}

/** A caixa de marcar; o estado vem do `data-checked` que a árvore põe. */
function FilterBox() {
  return (
    <TreeItemCheckbox className="group/box border-muted-fg data-checked:border-primary data-checked:bg-primary text-primary-fg inline-flex size-3.5 shrink-0 items-center justify-center rounded-sm border">
      <CheckIcon aria-hidden strokeWidth={3} className="hidden size-3! group-data-checked/box:block" />
    </TreeItemCheckbox>
  );
}

/**
 * Os agents da árvore como filtro das mensagens: marcar um mostra as dele, e marcar mais, as trocadas entre eles. O nome é
 * o papel; o pedido fica na dica. Abrir a tarefa ou a sessão é no ícone do fim da linha.
 */
function AgentFilter({ root, truncated, names, user, picked, onChange }: {
  root: CommsTreeItem;
  truncated: boolean;
  names: Names;
  /** Quantas mensagens o usuário mandou ou recebeu; com 0, ele não aparece. */
  user: number;
  picked: ReadonlySet<string>;
  onChange: (keys: string[]) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const branches = useMemo(() => treeBranches(root), [root]);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(() => new Set());
  const toggle = (key: string) => onChange(picked.has(key) ? [...picked].filter((other) => other !== key) : [...picked, key]);
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <div className="flex min-h-6 items-baseline gap-2">
        <h3 id={id} className="flex items-baseline gap-2 text-sm font-semibold">
          {t("comms.tree")}
          <span className="text-muted-fg font-normal tabular-nums">{count(treeSize(root))}</span>
        </h3>
        {picked.size > 0
          ? <button type="button" onClick={() => onChange([])} className="ms-auto text-xs underline">{t("comms.lanes.showAll")}</button>
          : <span className="text-muted-fg ms-auto text-xs">{t("comms.filterHint")}</span>}
      </div>
      {truncated && <p className="text-queued text-xs">{t("comms.treeTruncated")}</p>}
      <div className="border-line max-h-80 overflow-y-auto rounded-lg border p-1">
        <Tree
          aria-label={t("comms.filter")}
          mode="none"
          checkable
          checkStrategy="independent"
          checked={[...picked]}
          onCheckedChange={(keys) => onChange(keys)}
          onAction={toggle}
          expandOnPress={false}
          current={nodeKey(names.current)}
          expanded={branches.filter((key) => !collapsed.has(key))}
          onExpandedChange={(next) => setCollapsed(new Set(branches.filter((key) => !next.includes(key))))}
          className="max-w-none"
        >
          {user > 0 && (
            <TreeItem value={USER_KEY} label={t("comms.you")}>
              <TreeItemLabel className="min-w-0 text-sm has-data-checked:bg-primary/10" style={chatColor(USER_KEY)}>
                <FilterBox />
                <UserIcon aria-hidden className="size-4 shrink-0 text-[var(--chat)]" />
                <span className="min-w-0 flex-1 truncate">{t("comms.you")}</span>
                <span className="text-muted-fg me-10 inline-flex items-center gap-1 text-xs tabular-nums" title={t("comms.treeMessages", { count: user })}>
                  <MessagesSquareIcon aria-hidden className="size-3" />
                  {count(user)}
                </span>
              </TreeItemLabel>
            </TreeItem>
          )}
          <AgentFilterItem item={root} names={names} />
        </Tree>
      </div>
    </section>
  );
}

function AgentFilterItem({ item, names }: { item: CommsTreeItem; names: Names }) {
  const { t } = useTranslation();
  const agent = names.agent(item.node);
  const task = names.task(item.node);
  const [label] = laneLabels([{ key: item.key, node: item.node, name: names.title(item.node) || item.label }], names, t);
  const branch = item.children.length > 0;
  const open = t("comms.open", { name: label });
  return (
    <TreeItem value={item.key} label={label}>
      <TreeItemLabel className="min-w-0 text-sm has-data-checked:bg-primary/10" title={((task && taskRequest(task)) ?? item.label ?? label).slice(0, 300)}>
        {branch && (
          <TreeItemIndicator>
            <ChevronDownIcon aria-hidden />
          </TreeItemIndicator>
        )}
        <FilterBox />
        {agent ? <BrandDot brand={AGENT_BRAND[agent]} /> : <span aria-hidden className="bg-muted-fg size-2 shrink-0 rounded-pill" />}
        <span className="min-w-0 truncate">{label}</span>
        {agent && <span className="text-muted-fg shrink-0 text-xs">{AGENT_LABEL[agent]}</span>}
        <span className="ms-auto flex shrink-0 items-center gap-2">
          {item.messages > 0 && (
            <span className="text-muted-fg inline-flex items-center gap-1 text-xs tabular-nums" title={t("comms.treeMessages", { count: item.messages })}>
              <MessagesSquareIcon aria-hidden className="size-3" />
              {count(item.messages)}
            </span>
          )}
          {task && (needsUser(task)
            ? <span title={t("wait.permission")}><ShieldQuestionIcon aria-hidden className="text-waiting size-3.5" /><span className="sr-only">{t("wait.permission")}</span></span>
            : <span title={t(`task.status.${task.status}`)}><StatusDot status={task.status} /><span className="sr-only">{t(`task.status.${task.status}`)}</span></span>)}
          <span className="flex size-4 items-center">
            {!sameNode(item.node, names.current) && cloneElement(names.link(item.node), {
              className: "text-muted-fg hover:text-fg",
              title: open,
              // O clique na linha filtra; aqui, só abre.
              onClick: (event: MouseEvent) => event.stopPropagation(),
            }, <SquareArrowOutUpRightIcon aria-hidden className="size-3.5" />, <span className="sr-only">{open}</span>)}
          </span>
        </span>
      </TreeItemLabel>
      {branch && (
        <TreeGroup>
          {item.children.map((child) => <AgentFilterItem key={child.key} item={child} names={names} />)}
        </TreeGroup>
      )}
    </TreeItem>
  );
}
