import { useScope, useEffectiveProjects } from "@/lib/workspaces";
// O começo de um chat: o campo, o agent, a pasta e a autonomia. O painel inferior, a tela de chat e a Home usam o
// mesmo formulário; quem chama decide para onde a conversa vai depois do primeiro envio.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { NetworkIcon, ArrowUpRightIcon } from "lucide-react";
import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { ComposerField } from "./ComposerField";
import type { MessagePart } from "@/bindings/core";
import { AGENT_LABEL, api, type AgentKind, type AssistantLevel, type Autonomy, type Project, type Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { ASSISTANT_CONVERSATION, ASSISTANT_FOLDER, ASSISTANT_LEVEL, ASSISTANT_LEVELS, ASSISTANT_ROLE, DIRECT_ORCHESTRATION, ORCHESTRATION_PROFILE, ORCHESTRATION_ROLE, useAssistantSettings } from "@/lib/assistant";
import { profileInstruction, useOrchestrationProfiles } from "@/lib/orchestration";
import { cx } from "@/lib/cx";
import { clearDraft, useDraftState, useDropEmptyDraft } from "@/lib/drafts";
import { useAgents, useChats, usePrefetchModels, usePresets, useProjectGit, useProjects, useSubmitTask, useTask, useTasks } from "@/lib/daemon";
import { folderConflict } from "@/lib/delegate-modes";
import { basename } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { portable } from "@/lib/message";
import { useRunAccount, useRunChoice } from "@/lib/run-choice";
import { useUserSettings } from "@/lib/settings-context";
import { NO_OPTIONS } from "@/lib/task-chat";
import { useContextDraft } from "./ContextChips";
import { forNewChat, useKnownCommands } from "@/lib/chat-commands";
import { LineAccount } from "./AccountPicker";
import { ComposerLine, LineAutonomy, LineSelect } from "./ComposerLine";
import { SendButton, TurnOptionsButton, useAttachmentDraft, useHistoryKeys, useOpeningBot } from "./ComposerParts";
import { PresetMenu } from "./PresetMenu";
import { FolderNotice } from "./delegate/FolderNotice";
import { AgentFace } from "./TaskFace";
import { WorkplaceLine } from "./WorkplaceLine";
import { knownMode, OrchestrateMode, profileOf } from "./orchestration/OrchestrateMode";
import { isRecipe, type Recipe, useStartRecipe } from "@/lib/recipes";
import { validateRootSearch } from "@/router-search";

export interface Folder {
  key: string;
  label: string;
  path: string;
}

/** Onde abrir um terminal: a pasta da conversa aberta (ou a worktree dela) e as dos projetos. */
export function useFolders(keep?: { id?: string; path?: string | null }): Folder[] {
  const { t } = useTranslation();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const taskId = /^\/(?:tasks|chat)\/([^/]+)/.exec(pathname)?.[1] ?? "";
  const task = useTask(taskId).data;
  const scope = useScope();
  const projects = useProjects().data ?? [];
  const folders: Folder[] = [];
  if (task) {
    const dir = task.worktree?.state === "active" ? task.worktree.dir : task.cwd;
    folders.push({ key: "task", label: t("panel.taskFolder", { name: basename(dir) }), path: dir });
  }
  for (const project of projects) {
    if (!scope.includes(project.id) && project.id !== keep?.id && project.path !== keep?.path) continue;
    if (!folders.some((f) => f.path === project.path)) {
      folders.push({ key: project.id, label: project.name, path: project.path });
    }
  }
  return folders;
}

export interface NewChatContext {
  agent: AgentKind;
  agentOk: boolean;
  project: Project | null;
  folder: Folder | undefined;
  /** A conversa vai ao assistente, sem projeto. */
  assistant: boolean;
}

export type OwnChatInput = { agent: AgentKind; prompt: string; cwd: string; autonomy: Autonomy; model?: string; effort?: string; account?: string; attachments?: string[]; parts?: MessagePart[] };

export function NewChatForm({ scope, coordinate, onCoordinate, onStarted, projectId, heading, footer, className, showOptions = true, prominent = false, input, own }: {
  /** Onde o rascunho fica (`lib/drafts.ts`) ao trocar de aba; sem ele, some com o formulário. */
  scope?: string;
  /** O envio abre uma orquestração direta (ADR 0076): a conversa propõe o plano no projeto e, aprovada, o coordena. */
  coordinate?: boolean;
  onCoordinate?: (active: boolean) => void;
  onStarted: (task: Task) => void;
  /** O projeto em foco (a rota de onde o chat foi aberto): vale até você escolher outra pasta. */
  projectId?: string;
  /** Título acima do campo; sem ele, uma dica de como começar. */
  heading?: ReactNode | ((ctx: NewChatContext) => ReactNode);
  /** O que vem depois do formulário e depende de com quem se fala, como as sugestões. */
  footer?: (ctx: NewChatContext) => ReactNode;
  className?: string;
  showOptions?: boolean;
  /** Mostra o convite para planejar com agents na tela de novo chat. */
  prominent?: boolean;
  /** O texto de quem chama; `clear` recebe o que foi enviado, para o rascunho guardado sumir. */
  input?: { prompt: string; setPrompt: (value: string) => void; clear?: (sent: string) => void };
  /** Conversa que nasce ligada a um espaço: as pastas possíveis, a primeira é a sugerida, e o envio. */
  own?: { folders: Folder[]; send: (input: OwnChatInput) => Promise<Task> };
}) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const agents = (useAgents().data ?? []).filter((agent) => agent.available);
  const submit = useSubmitTask();
  const prefetchModels = usePrefetchModels();
  const [remembered, remember] = usePersistentState<string | null>("av.chatFolder", null);
  const [picked, setPicked] = useDraftState<string | null>(scope, "folder", null);
  const open = useFolders({ id: projectId, path: picked });
  const folders = own?.folders ?? open;
  const focused = projectId ? folders.find((f) => f.key === projectId)?.path : undefined;
  const chosen = picked ?? (own ? null : focused ?? remembered);
  const [sending, setSending] = useDraftState(scope, "sending", false);
  const setChosen = (path: string) => {
    setPicked(path);
    if (!own) remember(path);
  };
  const [draftPrompt, setDraftPrompt] = useDraftState(scope, "prompt", "");
  const { prompt, setPrompt } = input ?? { prompt: draftPrompt, setPrompt: setDraftPrompt };
  const [error, setError] = useState<string | null>(null);
  const draft = useAttachmentDraft((file) => api.uploadPendingAttachment(file), false, scope, { text: prompt, setText: setPrompt });
  // O ↑ traz os pedidos dos chats recentes.
  const recent = useChats(true, useScope().param).data;
  const history = useMemo(() => [...new Map((recent ?? []).toReversed().map((chat) => [chat.prompt.trim(), { text: chat.prompt.trim(), parts: portable(chat.parts) }])).values()].reverse(), [recent]);
  // O assistente (ADR 0039): escolhido no seletor de pasta, ou a única saída quando não há projeto nenhum.
  // A conversa ligada a um espaço nunca vira o assistente.
  const assistant = !own && !coordinate && (chosen === ASSISTANT_FOLDER || folders.length === 0);
  // `null`: o padrão das Configurações. A escolha vale só para a conversa que nasce daqui.
  const [chosenLevel, setLevel] = useDraftState<AssistantLevel | null>(scope, "assistantLevel", null);
  const defaultLevel = useAssistantSettings(assistant).data?.level;
  const assistantLevel = chosenLevel ?? defaultLevel;
  // Orquestrar pede um projeto: com mais de um e nenhum escolhido, a pessoa diz qual antes de enviar.
  const targets = coordinate ? folders.filter((f) => f.key !== "task") : folders;
  const picking = targets.find((f) => f.path === chosen);
  const folder = assistant ? undefined : picking ?? (coordinate && targets.length > 1 ? undefined : targets[0]);
  const projects = useEffectiveProjects();
  // Uma receita (workflow) ou a conversa que coordena. `av.orchProfile`: o perfil de antes de haver as receitas.
  const [savedMode, setMode] = usePersistentState<string | null>("av.orchMode", null);
  const [oldProfile] = usePersistentState<string>("av.orchProfile", "standard");
  const orchProfiles = useOrchestrationProfiles(Boolean(coordinate)).data ?? [];
  const mode = knownMode(savedMode, oldProfile, orchProfiles);
  const recipe = coordinate && isRecipe(mode) ? mode : null;
  const startRecipe = useStartRecipe();
  const navigate = useNavigate();
  const chosenProfile = profileOf(mode, orchProfiles);
  const project = folder ? projectOf(folder.path, projects) : null;
  // O assistente e a coordenação têm papéis próprios. O chat de espaço usa outra API.
  const allowPreset = !assistant && !coordinate && !own;
  const presets = usePresets();
  const [selected, setSelected] = useDraftState<string | null>(scope, "chatPreset", null);
  const presetId = allowPreset ? selected : null;
  const preset = presets.data?.find((p) => p.id === presetId);
  // As trocas manuais de CLI e modelo pertencem ao agent escolhido.
  const field = (name: string) => presetId ? `preset:${presetId}:${name}` : name;
  const [chosenAgent, setAgent] = useDraftState<AgentKind | null>(scope, field("agent"), null);
  const [chosenAccount, setAccount] = useDraftState<string | null>(scope, field("account"), null);
  const [chosenAutonomy, setAutonomy] = useDraftState<Autonomy | null>(scope, "autonomy", null);
  const [options, setOptions] = useDraftState(scope, field("options"), NO_OPTIONS);
  const choice = useRunChoice({ cwd: folder?.path, presetId, agent: chosenAgent });
  const agent = chosenAgent ?? preset?.agent ?? choice?.agent ?? settings.agent;
  // O assistente roda pelo preset dele: o modelo dos padrões não é o que ele usaria.
  const base = !assistant && choice?.agent === agent ? choice : undefined;
  const run = useRunAccount(agent, chosenAccount, choice);
  // Só o que foi escolhido aqui: o resto é o daemon que preenche. Texto vazio pede o padrão da CLI.
  const ownChoice = {
    ...(options.model !== undefined ? { model: options.model } : {}),
    ...(options.effort !== undefined ? { effort: options.effort } : {}),
    ...(run.accounts.length > 0 && chosenAccount ? { account: chosenAccount } : {}),
  };
  const changeAgent = (next: AgentKind) => {
    setAgent(next);
    setAccount(null);
  };
  // O agent salvo traz a própria autonomia; a escolhida aqui é a de "Sem preset".
  const freeAutonomy = chosenAutonomy ?? project?.defaults?.autonomy ?? settings.autonomy;
  const autonomy = preset?.autonomy ?? freeAutonomy;
  // Onde ela trabalha. `null`: o padrão do projeto da pasta, senão a preferência do app. A branch vale para a pasta em que foi escolhida.
  const [chosenIsolated, setIsolated] = useDraftState<boolean | null>(scope, field("isolated"), null);
  const [chosenBase, setBase] = useDraftState<{ path: string; branch: string | null } | null>(scope, field("base"), null);
  const placed = !own && !assistant && !recipe;
  const git = useProjectGit(placed ? project?.id : undefined).data;
  const isolated = placed && !!project && git !== null && (git === undefined || git.head != null)
    && (coordinate ? chosenProfile?.isolated ?? true : chosenIsolated ?? preset?.isolated ?? project.defaults?.isolated ?? settings.chatIsolated);
  const startBranch = isolated && chosenBase?.path === folder?.path ? chosenBase?.branch ?? null : null;
  const tasks = useTasks(placed && !coordinate).data;
  const busy = placed && !coordinate && folder
    ? folderConflict([...(tasks ?? []), ...(recent ?? [])], { cwd: folder.path, fields: { autonomy, schedule: null, after: null }, isolated }) : null;
  // Os bots só importam ao escrever: pede ao daemon quando o formulário é usado, não ao
  // abrir a Home.
  const [engaged, setEngaged] = useState(false);
  // `@bot` na primeira mensagem: a conversa abre e o pedido vai ao bot (`useOpeningBot`).
  // O rascunho que voltou com um `@` já pede os bots, para o envio não sair antes de reconhecer a menção.
  // Com o assistente, o envio é sempre dele: nada de bot na dica nem no seletor. Orquestrando, também não: nenhuma
  // subtarefa abre antes da aprovação do plano.
  const withBots = !assistant && !coordinate;
  const bot = useOpeningBot(prompt, withBots && (engaged || prompt.trimStart().startsWith("@")));
  const context = useContextDraft({ projectId: project?.id, scope });
  const keys = useHistoryKeys(history, prompt, setPrompt, context.recall);
  const started = prompt !== "" || draft.pending.length > 0 || context.hasItems;
  useDropEmptyDraft(scope, started);
  // Fixe o destino quando o rascunho começar, mesmo que a pasta tenha sido sugerida.
  const suggested = started && !picked ? folder?.path : undefined;
  useEffect(() => {
    if (suggested) setPicked(suggested);
  }, [suggested, setPicked]);
  // Os comandos da CLI, pelo que ela disse neste projeto. Os do agent-vision pedem uma conversa que já começou.
  const withCommands = withBots && !own;
  const known = useKnownCommands(project?.id, agent, withCommands && (engaged || prominent)).data;
  const commands = useMemo(() => withCommands ? forNewChat(known ?? []) : [], [known, withCommands]);
  const agentOk = agents.some((a) => a.kind === agent);
  const [opening, setOpening] = useDraftState(scope, "opening", false);
  const canSend = (!presetId || !!preset) && (assistant || !!folder) && agentOk && (prompt.trim() !== "" || context.hasItems) && !context.over && !context.busy && !submit.isPending && !startRecipe.isPending && !opening && !sending && !draft.uploading;

  /** A conversa abriu: o rascunho acabou, mesmo que o formulário já tenha saído da tela. */
  const finish = (task: Task) => {
    if (scope) clearDraft(scope);
    onStarted(task);
  };

  /** A conversa do assistente: um chat na pasta vazia dele, com a marca que só o token mestre grava. */
  const sendToAssistant = async () => {
    setOpening(true);
    try {
      const { preset, cwd } = await api.openAssistant({ agent, model: options.model ?? null });
      const parts = await context.resolve();
      const task = await submit.mutateAsync({
        agent,
        prompt: prompt.trim(),
        ...(parts.length && { parts }),
        cwd,
        autonomy: preset.autonomy,
        preset_id: preset.id,
        chat: true,
        meta: { [ASSISTANT_ROLE]: ASSISTANT_CONVERSATION, ...(chosenLevel && { [ASSISTANT_LEVEL]: chosenLevel }) },
        ...ownChoice,
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      });
      input?.clear?.(prompt);
      context.clear();
      finish(task);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setOpening(false);
    }
  };

  /** Uma receita não abre conversa: a execução é que mostra a divisão a conferir e o andamento. */
  const sendToRecipe = async (recipe: Recipe, target: Project) => {
    setSending(true);
    try {
      const parts = await context.resolve();
      const started = await startRecipe.mutateAsync({ recipe, project: target.id, request: prompt.trim(), parts, attachments: draft.ready.map((a) => a.name) });
      input?.clear?.(prompt);
      context.clear();
      if (scope) clearDraft(scope);
      setPrompt("");
      void navigate({ to: "/workflows", search: (s) => ({ ...validateRootSearch(s), tab: "runs", run: started.id }) });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
    }
  };

  const send = async () => {
    if (!canSend) return;
    setError(null);
    if (assistant) return sendToAssistant();
    if (!folder) return;
    if (recipe && project) return sendToRecipe(recipe, project);
    if (bot.asked && draft.ready.length > 0) {
      setError(t("bots.mention.noAttachments"));
      return;
    }
    setSending(true);
    try {
      const cited = await context.resolve();
      const plan: MessagePart | false = !!coordinate && {
        type: "plan", ...(chosenProfile && { profile: chosenProfile.name }),
        text: [chosenProfile && profileInstruction(chosenProfile), t("orch.template"), t("orch.contract")].filter(Boolean).join("\n\n"),
      };
      // Com o `@bot`, o que foi citado vai no pedido a ele.
      const parts = [...(plan ? [plan] : []), ...(bot.asked ? [] : cited)];
      const request: OwnChatInput = {
        agent,
        prompt: coordinate ? prompt.trim() : bot.opening,
        ...(parts.length && { parts }),
        cwd: folder.path,
        autonomy,
        ...ownChoice,
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      };
      const task = await (own ? own.send(request) : submit.mutateAsync({
        ...request,
        ...(preset && { preset_id: preset.id }),
        chat: true,
        ...(isolated ? { isolated: true, ...(startBranch ? { base_branch: startBranch } : {}) } : {}),
        // A autonomia quem decide é o daemon: só leitura até a aprovação do plano, completa depois.
        ...(coordinate ? { autonomy: "full", isolated: chosenProfile?.isolated ?? true, meta: { [ORCHESTRATION_ROLE]: DIRECT_ORCHESTRATION, ...(chosenProfile && { [ORCHESTRATION_PROFILE]: chosenProfile.id }) } } : {}),
      }));
      input?.clear?.(prompt);
      context.clear();
      await bot.ask(task, cited);
      finish(task);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
    }
  };
  const missingPreset = !!presetId && !preset && !presets.isPending;
  const pickPreset = allowPreset && (!!presets.data?.length || !!presetId);
  const choosePreset = (next: string | null) => {
    if (next === presetId) return;
    // O diálogo de plugin usa estado local, sem as chaves do rascunho.
    if (scope === undefined) {
      setAgent(null);
      setAccount(null);
      setIsolated(null);
      setBase(null);
      setOptions(NO_OPTIONS);
    }
    setSelected(next);
  };
  const shownError = missingPreset ? t("chat.presetMissing") : error ?? draft.error;
  const about: NewChatContext = { agent, agentOk, project: project ?? null, folder, assistant };

  return <>
    <form
      aria-label={t("panel.newChat")}
      className={cx("mx-auto flex w-full flex-col gap-2", className ?? "h-full max-w-4xl overflow-y-auto p-4")}
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
      onFocusCapture={() => setEngaged(true)}
      onPointerDownCapture={() => setEngaged(true)}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      {typeof heading === "function"
        ? heading(about)
        : (heading ?? <p className="text-muted-fg my-auto text-center text-xs">{t(assistant ? "assistant.new.hint" : "panel.chatHint")}</p>)}
      {(prominent || coordinate) && !own && !assistant && <div className="flex flex-col gap-2.5 rounded-lg border border-primary/30 bg-surface px-3 py-2.5">
        <div className="flex flex-wrap items-center gap-3">
          <span className="grid size-9 place-items-center rounded-md bg-primary/10 text-primary"><NetworkIcon className="size-5" aria-hidden /></span>
          <div className="min-w-40 flex-1">
            <h2 className="text-sm font-semibold">{t(recipe ? "orch.recipe.title" : coordinate ? "orch.mode" : "orch.invite")}</h2>
            <p className="text-xs text-muted-fg">{t(recipe ? "orch.recipe.about" : coordinate ? "orch.template" : "orch.hint")}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {onCoordinate && <Button type="button" disabled={opening || submit.isPending} onClick={(event) => {
              const field = event.currentTarget.closest("form")?.querySelector("textarea");
              onCoordinate(!coordinate);
              requestAnimationFrame(() => field?.focus());
            }}>{t(coordinate ? "orch.exit" : "orch.start")}</Button>}
            <Link to="/orchestration" search={s => s} className="inline-flex items-center gap-1 text-xs text-primary hover:underline">
              {t("orch.open")}<ArrowUpRightIcon aria-hidden className="size-3.5" />
            </Link>
          </div>
        </div>
        {coordinate && <OrchestrateMode mode={mode} profiles={orchProfiles} onChange={setMode} />}
      </div>}
      <ComposerField
        agent={agent}
        projectId={project?.id}
        bots={withBots ? bot.bots : undefined}
        commands={commands}
        context={context}
        draft={draft}
        text={prompt}
        setText={setPrompt}
        keys={keys}
        readOnly={context.busy}
        label={t("panel.chatPrompt")}
        error={shownError}
        placeholder={t(coordinate ? "orch.placeholder" : assistant ? "help.placeholder" : "panel.chatPlaceholder")}
        end={<SendButton disabled={!canSend} label={t("panel.chatSend")} title={t("task.composer.sendHint")} />}
      />
      {withBots && bot.hint}
      <ComposerLine single>
        {/* Numa receita, cada passo diz o próprio modelo. */}
        {!recipe && (showOptions && agentOk ? <TurnOptionsButton line
          agent={agent}
          account={run.account}
          base={{ autonomy, model: base?.model ?? null, effort: base?.effort ?? null }}
          options={options}
          setOptions={setOptions}
          others={agents.map((a) => a.kind).filter((kind) => kind !== agent)}
          onAgentChange={(next, turn) => {
            changeAgent(next);
            setOptions(turn);
          }}
        /> : <LineSelect
          label={t("chat.agent")}
          value={agentOk ? agent : null}
          items={agents.map((a) => ({ value: a.kind, label: AGENT_LABEL[a.kind] }))}
          icon={agentOk ? <AgentFace agent={agent} size="xs" /> : undefined}
          placeholder={t("delegate.agent")}
          onChange={(value) => {
            changeAgent(value as AgentKind);
            prefetchModels(value as AgentKind);
            // Modelo e esforço são do catálogo de cada CLI.
            setOptions({});
          }}
        />)}
        {!recipe && <LineAccount run={run} onChange={setAccount} />}
        {coordinate ? <LineSelect
          label={t("orch.project")}
          icon={<NetworkIcon aria-hidden className="size-3.5" />}
          title={folder?.path}
          value={folder?.path ?? null}
          items={targets.map((f) => ({ value: f.path, label: f.label }))}
          placeholder={t("delegate.chooseProject")}
          onChange={setChosen}
        /> : <LineSelect
          label={t("panel.folder")}
          title={assistant ? t("assistant.folderHint") : folder?.path}
          value={assistant ? ASSISTANT_FOLDER : (folder?.path ?? null)}
          items={[...folders.map((f) => ({ value: f.path, label: f.label })), ...(own ? [] : [{ value: ASSISTANT_FOLDER, label: t("assistant.folder") }])]}
          placeholder={t("delegate.chooseProject")}
          onChange={setChosen}
        />}
        {placed && project && git && folder && (!coordinate || isolated) && <WorkplaceLine
          projectId={project.id}
          git={git}
          fixed={coordinate}
          isolated={isolated}
          onIsolatedChange={setIsolated}
          base={startBranch}
          onBaseChange={(branch) => setBase({ path: folder.path, branch })}
        />}
        {/* Com agents salvos, a autonomia fica no menu deles. */}
        {!assistant && !coordinate && !pickPreset && !(allowPreset && presets.isPending) && <LineAutonomy value={autonomy} onChange={setAutonomy} />}
        {assistant && assistantLevel && <LineSelect
          label={t("assistant.level.label")}
          title={t("assistant.level.label")}
          value={assistantLevel}
          items={ASSISTANT_LEVELS.map((level) => ({ value: level, label: t(`assistant.level.${level}`) }))}
          onChange={(next) => setLevel(next as AssistantLevel)}
        />}
        {pickPreset && <div className="flex min-w-0 items-center border-line @2xl:ms-auto @2xl:border-s @2xl:ps-3">
          <PresetMenu
            presets={presets.data ?? []}
            value={presetId}
            missing={missingPreset}
            autonomy={freeAutonomy}
            onPreset={choosePreset}
            onNone={(next) => {
              choosePreset(null);
              setAutonomy(next);
            }}
          />
        </div>}
      </ComposerLine>
      {busy && <FolderNotice task={busy} onIsolate={git?.head ? () => setIsolated(true) : undefined} />}
      {assistant && assistantLevel && (
        <p className={cx("text-xs", assistantLevel === "full" ? "text-blocked" : "text-muted-fg")}>{t(`assistant.hint.${assistantLevel}`)}</p>
      )}
      {coordinate && <p className="text-muted-fg text-xs">{t(folder ? (recipe ? "orch.recipe.access" : "orch.access") : targets.length ? "orch.chooseProject" : "orch.noProject")}</p>}
    </form>
    {footer?.(about)}
  </>;
}

