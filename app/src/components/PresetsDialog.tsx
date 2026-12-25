import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useBlocker } from "@tanstack/react-router";
import { CheckIcon, PlusIcon, SendIcon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import {
  AGENT_LABEL,
  isAgentKind,
  type Autonomy,
  type Preset,
  type PresetInput,
  type PresetUsage,
} from "@/api";
import { usePresetUsage, usePresets, useSavePreset } from "@/lib/daemon";
import { useNativeIntegrations, usePlugins } from "@/lib/plugins";
import { count, money } from "@/lib/format";
import { presetCost, useCostDisplay } from "@/lib/cost";
import type { UserSettings } from "@/lib/user-settings";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { ModelFields } from "./ModelFields";
import { ConnectionChoices, SkillChoices } from "./ToolChoices";
import { AgentChip, BrandDot } from "./StatusBadge";
import { AvatarButton } from "./AvatarPicker";
import { EntityAvatar } from "./EntityAvatar";
import { runAction } from "@/lib/actions";
import { AUTONOMIES } from "@/lib/autonomy";
import { ActionButton } from "./ActionButton";
import { usePresetHandlers } from "./PresetActionHost";


/** Valor do Listbox para o preset que ainda não foi salvo. */
const NEW = "new";
function blank(defaults: UserSettings): PresetInput {
  return {
    name: "",
    description: "",
    agent: defaults.agent,
    model: null,
    effort: null,
    autonomy: defaults.autonomy,
    isolated: false,
    instructions: "",
    delegates_to: [],
    code_index: false,
    ai_memory: false,
    mcp_servers: [],
    plugin_tools: [],
    connections: [],
    skills: [],
  };
}

/** Só o que se edita; id, datas e a marca de padrão são do daemon. */
function inputOf(preset: Preset): PresetInput {
  const { id: _id, created_at: _created, updated_at: _updated, builtin: _builtin, ...input } = preset;
  return input;
}

/**
 * Se o formulário difere do que foi aberto. Campo ausente, nulo, desligado e vazio são o mesmo, e a ordem das listas
 * não conta: ligar e desligar uma opção não é mudança.
 */
function presetChanged(base: PresetInput, draft: PresetInput): boolean {
  const normal = (value: unknown) => {
    if (value == null || value === false || value === "") return "";
    if (Array.isArray(value)) return value.length ? value.map((v) => JSON.stringify(v)).sort().join() : "";
    return JSON.stringify(value);
  };
  const keys = new Set([...Object.keys(base), ...Object.keys(draft)] as (keyof PresetInput)[]);
  return [...keys].some((key) => normal(base[key]) !== normal(draft[key]));
}

/** "Descartar a edição?": `onDiscard` só no clique; Escape e "Continuar editando" ficam no formulário. */
function DiscardEdit({ open, onKeep, onDiscard }: { open: boolean; onKeep: () => void; onDiscard: () => void }) {
  const { t } = useTranslation();
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      if (next) return;
      if (details.returnValue === "confirm") onDiscard();
      else onKeep();
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("presets.discardTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("presets.discardHint")}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("presets.keepEditing")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("presets.discardConfirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/**
 * O cadastro de agents (presets): a lista à esquerda e o formulário do escolhido. Mora na tela Agents (`#/agents`) e no
 * diálogo que o assistente de bot abre por cima dele ([`PresetsDialog`]).
 */
export function PresetEditor({ active, defaults, initialId, onSelect, onSaved, onUse, onDirtyChange, closeButton, aside, className }: {
  /** Liga as consultas que só valem com o editor à vista (uso, modelos, plugins). */
  active: boolean;
  defaults: UserSettings;
  /** O preset que abre; `"new"` para um novo. Vale ao abrir (`active`); depois, a escolha é do usuário. */
  initialId?: string | null;
  /** O preset aberto mudou (`null`: um novo, ainda sem id). */
  onSelect?: (id: string | null) => void;
  onSaved?: (preset: Preset) => void;
  /** "Usar agora": chamado antes de abrir o Delegar (o diálogo fecha aqui). */
  onUse?: () => void;
  /** Há (ou deixou de haver) edição sem salvar: quem fecha o diálogo pergunta antes. */
  onDirtyChange?: (dirty: boolean) => void;
  /** O botão de fechar do diálogo, ao lado de Salvar. */
  closeButton?: ReactNode;
  /** Mais um bloco depois da descrição do preset aberto (a tela mostra os bots que o usam). */
  aside?: (preset: Preset) => ReactNode;
  className?: string;
}) {
  const { t } = useTranslation();
  const { data: presets = [], isPending: presetsLoading } = usePresets();
  const native = useNativeIntegrations(active);
  const usage = usePresetUsage(30, active).data ?? [];
  const save = useSavePreset();
  // Id do preset em edição, `NEW` para um novo, `null` enquanto nada foi escolhido.
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<PresetInput>(() => blank(defaults));
  // O preset como foi aberto (ou salvo): o que difere dele é edição pendente.
  const [base, setBase] = useState(draft);
  // O que fazer se o usuário descartar a edição (abrir outro preset, um novo...).
  const [leaving, setLeaving] = useState<{ go: () => void } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const edit = (preset: Preset | null) => {
    setSelected(preset?.id ?? NEW);
    onSelect?.(preset?.id ?? null);
    const input = preset ? inputOf(preset) : blank(defaults);
    setDraft(input);
    setBase(input);
    setError(null);
  };
  const dirty = active && selected !== null && presetChanged(base, draft);
  /** Troca o que está no formulário, perguntando antes se houver edição pendente. */
  const leave = (go: () => void) => (dirty ? setLeaving({ go }) : go());
  useEffect(() => onDirtyChange?.(dirty), [dirty, onDirtyChange]);
  // Na tela Agents, fechar é ir para outra tela. O `?preset=` que acompanha a escolha não muda o caminho.
  const blocker = useBlocker({
    shouldBlockFn: ({ current, next }) => dirty && current.pathname !== next.pathname,
    enableBeforeUnload: () => dirty,
    withResolver: true,
  });
  // Ao abrir, começa pelo preset pedido (`initialId`), senão pelo primeiro (ou por um novo, se não houver nenhum).
  // Só na abertura: depois, quem troca é o usuário, e um eco atrasado da URL não pode passar por cima da escolha dele.
  const requested = initialId === NEW ? null : presets.find((p) => p.id === initialId) ?? null;
  const started = useRef(false);
  useEffect(() => {
    if (!active) started.current = false;
  }, [active]);
  useEffect(() => {
    if (!active || started.current) return;
    if (initialId === NEW) {
      started.current = true;
      edit(null);
      return;
    }
    if (presetsLoading) return;
    started.current = true;
    edit(requested ?? presets[0] ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, initialId, presets.length, presetsLoading]);

  const set = <K extends keyof PresetInput>(key: K, value: PresetInput[K]) =>
    setDraft((current) => ({ ...current, [key]: value }));
  const current = presets.find((p) => p.id === selected);
  const others = presets.filter((p) => p.id !== selected);
  // Apagar, duplicar e usar agora são ações do preset; aberto, o editor também escolhe o próximo ou abre a cópia.
  usePresetHandlers({
    deleted: (gone) => {
      if (gone.id !== selected) return;
      setSelected(null);
      edit(presets.find((p) => p.id !== gone.id) ?? null);
    },
    duplicated: (copy) => leave(() => edit(copy)),
    used: onUse,
  }, active);
  const canSave = draft.name.trim() !== "" && !save.isPending;

  const submit = async () => {
    if (!canSave) return;
    setError(null);
    try {
      const saved = await save.mutateAsync({
        id: current?.id ?? null,
        input: {
          ...draft,
          model: draft.model?.trim() || null,
          effort: draft.effort?.trim() || null,
        },
      });
      edit(saved);
      onSaved?.(saved);
      toast.success(t("presets.saved", { name: saved.name }));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("presets.saveError"));
    }
  };

  // Até abrir o primeiro preset, um formulário em branco pareceria "novo" e receberia o que o usuário digitasse.
  if (selected === null) {
    return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("botLinks.loading")}</p>;
  }
  return (
    <div className={cx("flex min-h-0 flex-1 overflow-hidden", className)}>
      <div className="flex w-64 shrink-0 flex-col border-e border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))]">
        <Listbox
          aria-label={t("presets.list")}
          className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto border-0 bg-transparent p-2"
          value={selected}
          onValueChange={(id) => {
            if (typeof id !== "string" || id === selected) return;
            leave(() => edit(presets.find((p) => p.id === id) ?? null));
          }}
        >
          {presets.map((p) => (
            <ListboxItem
              key={p.id}
              value={p.id}
              label={p.name}
              className="hover:bg-[var(--av-hover-surface)] data-highlighted:bg-[var(--av-hover-surface)] data-selected:bg-[var(--av-surface,var(--ui-muted))] data-selected:shadow-[inset_2px_0_var(--ui-primary)] flex shrink-0 flex-col items-start gap-1 rounded-md border-0 px-2.5 py-2 text-left"
            >
              <span className="flex w-full min-w-0 items-center gap-2">
                <EntityAvatar avatar={p.avatar} name={p.name} size="sm" />
                <span className="truncate text-sm font-medium">{p.name}</span>
                {p.builtin && (
                  <span className="text-muted-fg ms-auto shrink-0 text-[11px]" title={t("presets.builtinHint")}>
                    {t("presets.builtin")}
                  </span>
                )}
              </span>
              <span className="flex w-full flex-wrap items-center gap-1.5 ps-8">
                <AgentChip agent={p.agent} />
              </span>
              <span className="ps-8">
                <PresetUsageLine usage={usage.find((u) => u.preset_id === p.id)} />
              </span>
            </ListboxItem>
          ))}
        </Listbox>
        <div className="shrink-0 border-t border-[var(--av-border-subtle)] p-2.5">
          <Button onClick={() => leave(() => edit(null))} className="w-full">
            <PlusIcon aria-hidden /> {t("presets.new")}
          </Button>
        </div>
      </div>

      <form
        aria-label={current ? t("presets.editing", { name: current.name }) : t("presets.new")}
        className="flex min-h-0 min-w-0 flex-1 flex-col"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain px-6 py-5">
        <div className="mx-auto flex max-w-3xl flex-col divide-y divide-[var(--av-border-subtle)] [&>div]:py-5 [&>div:first-child]:pt-0 [&>div:last-child]:pb-0">
        <div className="flex flex-col gap-4">
        <div className="flex items-end gap-3">
          <AvatarButton value={draft.avatar ?? null} onChange={(avatar) => set("avatar", avatar)} name={draft.name} />
          <Field className="min-w-0 flex-1">
            <FieldLabel>{t("presets.name")}</FieldLabel>
            <Input
              value={draft.name}
              onValueChange={(value) => set("name", value)}
              maxLength={40}
              required
              placeholder={t("presets.namePlaceholder")}
            />
          </Field>
        </div>
        <Field>
          <FieldLabel>{t("presets.when")}</FieldLabel>
          <Textarea
            rows={2}
            value={draft.description}
            onValueChange={(value) => set("description", value)}
            placeholder={t("presets.whenPlaceholder")}
            className="min-h-14"
          />
          <FieldDescription>{t("presets.whenHint")}</FieldDescription>
        </Field>
        </div>

        <div className="flex flex-col gap-4">

        <FieldSet>
          <FieldLegend>{t("delegate.agent")}</FieldLegend>
          <SegmentedControl
            aria-label={t("delegate.agent")}
            value={draft.agent}
            onValueChange={(v) => {
              if (!isAgentKind(v) || v === draft.agent) return;
              // Modelo e esforço são do catálogo de cada CLI.
              setDraft((current) => ({ ...current, agent: v, model: null, effort: null }));
            }}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {Object.entries(AGENT_LABEL).map(([kind, label]) => (
              <SegmentedControlItem key={kind} value={kind} className="flex-1 gap-1.5">
                {isAgentKind(kind) && <BrandDot brand={AGENT_BRAND[kind]} />}
                {label}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
        </FieldSet>

        <div className="grid gap-4 sm:grid-cols-2">
          <ModelFields
            // Um preset por vez: trocar de preset não deixa o texto do anterior no campo.
            key={selected}
            agent={draft.agent}
            enabled={active}
            model={draft.model}
            effort={draft.effort}
            onModelChange={(value) => set("model", value)}
            onEffortChange={(value) => set("effort", value)}
          />
        </div>

        <FieldSet>
          <FieldLegend>{t("delegate.autonomy")}</FieldLegend>
          <SegmentedControl
            aria-label={t("delegate.autonomy")}
            value={draft.autonomy}
            onValueChange={(v) => v && set("autonomy", v as Autonomy)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {AUTONOMIES.map((id) => (
              <SegmentedControlItem key={id} value={id} className="flex-1">
                {t(`delegate.autonomy.${id}`)}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          <FieldDescription>{t(`delegate.autonomyHint.${draft.autonomy}`)}</FieldDescription>
        </FieldSet>
        </div>

        <div className="flex flex-col gap-4">
        <Field>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-1">
              <FieldLabel>{t("delegate.isolate")}</FieldLabel>
              <FieldDescription>{t("presets.isolateHint")}</FieldDescription>
            </div>
            <Switch checked={draft.isolated} onCheckedChange={(value) => set("isolated", value)}>
              <SwitchThumb />
            </Switch>
          </div>
        </Field>

        {native && <>
          <Field>
            <div className="flex items-start justify-between gap-4">
              <div className="flex min-w-0 flex-col gap-1">
                <FieldLabel>{t("presets.codeIndex")}</FieldLabel>
                <FieldDescription>
                  {draft.agent === "omp" ? t("presets.codeIndexOmp") : t("presets.codeIndexHint")}
                </FieldDescription>
              </div>
              <Switch checked={draft.code_index} onCheckedChange={(value) => set("code_index", value)}>
                <SwitchThumb />
              </Switch>
            </div>
          </Field>

          <Field>
            <div className="flex items-start justify-between gap-4">
              <div className="flex min-w-0 flex-col gap-1">
                <FieldLabel>{t("presets.aiMemory")}</FieldLabel>
                <FieldDescription>
                  {draft.agent === "omp" ? t("presets.aiMemoryOmp") : t("presets.aiMemoryHint")}
                </FieldDescription>
              </div>
              <Switch checked={draft.ai_memory ?? false} onCheckedChange={(value) => set("ai_memory", value)}>
                <SwitchThumb />
              </Switch>
            </div>
          </Field>
        </>}

        <ConnectionChoices
          selected={draft.connections ?? []}
          enabled={active}
          hint={t("presets.connectionsHint")}
          onChange={(next) => set("connections", next)}
        />

        <SkillChoices
          selected={draft.skills ?? []}
          enabled={active}
          hint={t("presets.skillsHint")}
          onChange={(next) => set("skills", next)}
        />

        <PluginToolsFields
          selected={draft.plugin_tools ?? []}
          legacy={native ? [] : [draft.ai_memory && "ai-memory", draft.code_index && "code-index"].filter((id): id is string => !!id)}
          omp={draft.agent === "omp"}
          open={active}
          onChange={(next, id) => setDraft((prev) => ({
            ...prev, plugin_tools: next,
            ...(id === "ai-memory" && { ai_memory: false }),
            ...(id === "code-index" && { code_index: false }),
          }))}
        />

        </div>

        <div className="flex flex-col gap-4">
        <Field>
          <FieldLabel>{t("presets.instructions")}</FieldLabel>
          <Textarea
            rows={6}
            value={draft.instructions}
            onValueChange={(value) => set("instructions", value)}
            placeholder={t("presets.instructionsPlaceholder")}
            className="min-h-32"
          />
          <FieldDescription>{t("presets.instructionsHint")}</FieldDescription>
        </Field>

        <FieldSet>
          <FieldLegend>{t("presets.delegatesTo")}</FieldLegend>
          {others.length === 0 ? (
            <p className="text-muted-fg text-sm">{t("presets.noOthers")}</p>
          ) : (
            <div className="flex flex-col gap-2">
              {others.map((p) => (
                <label key={p.id} data-slot="label" className="flex items-center gap-2 text-sm">
                  <Checkbox
                    checked={draft.delegates_to.includes(p.id)}
                    onCheckedChange={(checked) =>
                      set(
                        "delegates_to",
                        checked === true
                          ? [...draft.delegates_to, p.id]
                          : draft.delegates_to.filter((id) => id !== p.id),
                      )
                    }
                  >
                    <CheckboxIndicator>
                      <CheckIcon aria-hidden="true" />
                    </CheckboxIndicator>
                  </Checkbox>
                  {p.name}
                </label>
              ))}
            </div>
          )}
          <FieldDescription>
            {t(draft.autonomy === "read_only" ? "presets.delegatesReadOnly" : "presets.delegatesHint")}
          </FieldDescription>
        </FieldSet>
        </div>

        {current && aside && <div className="flex flex-col gap-4">{aside(current)}</div>}

        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))] px-6 py-3">
          {current && (
            <>
              <ActionButton id="preset.delete" target={{ kind: "preset", preset: current }} className="text-failed mr-auto" />
              <ActionButton id="preset.duplicate" target={{ kind: "preset", preset: current }} />
              {/* No diálogo, "Usar agora" também fecha o editor: com edição pendente, pergunta antes. */}
              {dirty && onUse ? (
                <Button onClick={() => leave(() => runAction("preset.useNow", { kind: "preset", preset: current }))}>
                  <SendIcon aria-hidden className="size-4" /> <span>{t("presets.useNow")}</span>
                </Button>
              ) : <ActionButton id="preset.useNow" target={{ kind: "preset", preset: current }} />}
            </>
          )}
          {closeButton}
          <Button type="submit" disabled={!canSave} className="bg-primary text-primary-fg border-primary">
            {t(current ? "presets.save" : "presets.create")}
          </Button>
        </div>
      </form>
      <DiscardEdit
        open={leaving !== null || blocker.status === "blocked"}
        onKeep={() => {
          setLeaving(null);
          blocker.reset?.();
        }}
        onDiscard={() => {
          setLeaving(null);
          leaving?.go();
          blocker.proceed?.();
        }}
      />
    </div>
  );
}

/** O editor num diálogo, por cima de outro (o assistente de bot): abre no preset pedido ou num novo. */
export function PresetsDialog({ open, onOpenChange, defaults, initialId, onSaved }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  defaults: UserSettings;
  initialId?: string | null;
  onSaved?: (preset: Preset) => void;
}) {
  const { t } = useTranslation();
  const [dirty, setDirty] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  return (
    <Dialog open={open} onOpenChange={(next, details) => {
      if (!next && dirty) {
        details.cancel();
        setDiscarding(true);
        return;
      }
      onOpenChange(next);
    }}>
      <DialogBackdrop />
      <DialogContent className="modal-lg h-[min(53rem,calc(100dvh-2rem))] gap-5 overflow-hidden">
        <div className="flex shrink-0 flex-col gap-1">
          <DialogTitle>{t("presets.title")}</DialogTitle>
          <DialogDescription>{t("presets.description")}</DialogDescription>
        </div>
        <PresetEditor
          active={open}
          defaults={defaults}
          initialId={initialId}
          onSaved={onSaved}
          onUse={() => onOpenChange(false)}
          onDirtyChange={setDirty}
          closeButton={<DialogClose>{t("presets.close")}</DialogClose>}
        />
      </DialogContent>
      <DiscardEdit
        open={discarding}
        onKeep={() => setDiscarding(false)}
        onDiscard={() => {
          setDiscarding(false);
          onOpenChange(false);
        }}
      />
    </Dialog>
  );
}

/** Teto de plugins por preset (o mesmo do core). */
const MAX_PLUGIN_TOOLS = 8;

/**
 * Plugins cujas ferramentas as tarefas do preset recebem: os ligados que oferecem ferramentas. Um id já
 * escolhido cujo plugin saiu da lista (desligado, removido, sem ferramentas) continua marcado, com aviso,
 * para o usuário tirar.
 */
function PluginToolsFields({
  selected,
  legacy,
  omp,
  open,
  onChange,
}: {
  selected: string[];
  legacy: string[];
  omp: boolean;
  open: boolean;
  onChange: (ids: string[], id: string) => void;
}) {
  const { t } = useTranslation();
  const plugins = usePlugins(open);
  const available = (plugins.data ?? []).filter((p) => p.status === "enabled" && p.manifest?.contributes.tools);
  const missing = selected.filter((id) => !available.some((p) => p.id === id));
  const rows = [
    ...available.map((p) => ({ id: p.id, name: p.manifest?.name ?? p.id, gone: false })),
    ...missing.map((id) => ({ id, name: id, gone: true })),
  ];
  const toggle = (id: string, on: boolean) =>
    onChange(on ? [...selected.filter((s) => s !== id), id] : selected.filter((s) => s !== id), id);
  if (!rows.length && !plugins.isError) return null;
  return (
    <FieldSet>
      <FieldLegend>{t("presets.plugins")}</FieldLegend>
      <FieldDescription>{omp ? t("presets.pluginsOmp") : t("presets.pluginsHint")}</FieldDescription>
      {plugins.isError && <p role="alert" className="text-failed text-sm">{plugins.error.message}</p>}
      {rows.map((row) => {
        const checked = selected.includes(row.id) || legacy.includes(row.id);
        return (
          <label key={row.id} className="flex items-start gap-2 text-sm">
            <Checkbox
              checked={checked}
              disabled={!checked && selected.length >= MAX_PLUGIN_TOOLS}
              onCheckedChange={(value) => toggle(row.id, value === true)}
              className="mt-0.5"
            >
              <CheckboxIndicator>
                <CheckIcon aria-hidden="true" />
              </CheckboxIndicator>
            </Checkbox>
            <span className="flex min-w-0 flex-col">
              <span>{row.name}</span>
              <code className="text-muted-fg font-mono text-xs">{row.id}</code>
              {row.gone && <span className="text-failed text-xs">{t("presets.pluginsGone")}</span>}
            </span>
          </label>
        );
      })}
    </FieldSet>
  );
}

function PresetUsageLine({ usage }: { usage: PresetUsage | undefined }) {
  const { t } = useTranslation();
  const costMode = useCostDisplay();
  if (!usage) return <span className="text-muted-fg text-xs">{t("presets.usageNone")}</span>;
  return (
    <span className="text-muted-fg text-xs tabular-nums">
      {t("presets.usage", { count: usage.tasks, cost: money(presetCost(usage, costMode)), tasks: count(usage.tasks) })}
      {usage.failed > 0 && <span className="text-failed"> · {t("presets.usageFailed", { count: usage.failed })}</span>}
    </span>
  );
}
