import { useEffect, useRef, useState, type ReactNode } from "react";
import { runAction } from "@/lib/actions";
import { useTranslation } from "react-i18next";
import { CheckIcon, PlusIcon, Trash2Icon, CopyIcon, SendIcon } from "lucide-react";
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
import { useDeletePreset, useDuplicatePreset, usePresetUsage, usePresets, useSavePreset } from "@/lib/daemon";
import { usePlugins } from "@/lib/plugins";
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
import { PresetCommands } from "./PresetCommands";
import { defineControl } from "@/lib/control-actions";

const newAction = defineControl("presetsDialog.new", "presets.new");
const deleteAction = defineControl("presetsDialog.delete", "presets.delete");
const duplicateAction = defineControl("presetsDialog.duplicate", "presets.duplicate");
const useNowAction = defineControl("presetsDialog.useNow", "presets.useNow");


const AUTONOMY: Autonomy[] = ["read_only", "edit", "full"];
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
    max_cost_usd: null,
    code_index: false,
    ai_memory: false,
    mcp_servers: [],
    plugin_tools: [],
    commands: [],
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
 * O cadastro de agents (presets): a lista à esquerda e o formulário do escolhido. Mora na tela Agents (`#/agents`) e no
 * diálogo que o assistente de bot abre por cima dele ([`PresetsDialog`]).
 */
export function PresetEditor({ active, defaults, initialId, onSelect, onSaved, onUse, closeButton, aside, className }: {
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
  /** O botão de fechar do diálogo, ao lado de Salvar. */
  closeButton?: ReactNode;
  /** Mais um bloco depois da descrição do preset aberto (a tela mostra os bots que o usam). */
  aside?: (preset: Preset) => ReactNode;
  className?: string;
}) {
  const { t } = useTranslation();
  const { data: presets = [], isPending: presetsLoading } = usePresets();
  const usage = usePresetUsage(30, active).data ?? [];
  const save = useSavePreset();
  const remove = useDeletePreset();
  const duplicate = useDuplicatePreset();
  // Id do preset em edição, `NEW` para um novo, `null` enquanto nada foi escolhido.
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<PresetInput>(() => blank(defaults));
  const [cost, setCost] = useState("");
  const [error, setError] = useState<string | null>(null);

  const edit = (preset: Preset | null) => {
    setSelected(preset?.id ?? NEW);
    onSelect?.(preset?.id ?? null);
    setDraft(preset ? inputOf(preset) : blank(defaults));
    setCost(preset?.max_cost_usd != null ? String(preset.max_cost_usd) : "");
    setError(null);
  };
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
  const maxCost = cost.trim() === "" ? null : Number(cost.replace(",", "."));
  const costInvalid = maxCost != null && !(Number.isFinite(maxCost) && maxCost > 0);
  const canSave = draft.name.trim() !== "" && !costInvalid && !save.isPending;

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
          max_cost_usd: maxCost,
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
    return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>;
  }
  return (
    <div className={cx("flex min-h-0 flex-1 gap-5", className)}>
      <div className="flex w-52 shrink-0 flex-col gap-2">
        <Listbox
          aria-label={t("presets.list")}
          className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto"
          value={selected}
          onValueChange={(id) => {
            if (typeof id !== "string" || id === selected) return;
            edit(presets.find((p) => p.id === id) ?? null);
          }}
        >
          {presets.map((p) => (
            <ListboxItem
              key={p.id}
              value={p.id}
              label={p.name}
              className="border-line data-highlighted:bg-muted data-selected:border-primary flex flex-col items-start gap-1 rounded-lg border px-3 py-2 text-left"
            >
              <span className="flex w-full min-w-0 items-center gap-2">
                <EntityAvatar avatar={p.avatar} name={p.name} size="sm" />
                <span className="truncate text-sm font-medium">{p.name}</span>
              </span>
              <span className="flex flex-wrap items-center gap-1">
                <AgentChip agent={p.agent} />
                {p.builtin && (
                  <span className="border-line text-muted-fg rounded-pill border px-2 text-xs" title={t("presets.builtinHint")}>
                    {t("presets.builtin")}
                  </span>
                )}
              </span>
              <PresetUsageLine usage={usage.find((u) => u.preset_id === p.id)} />
            </ListboxItem>
          ))}
        </Listbox>
        <Button {...newAction.button(() => edit(null))} className="shrink-0">
          <PlusIcon aria-hidden /> {t("presets.new")}
        </Button>
      </div>

      <form
        aria-label={current ? t("presets.editing", { name: current.name }) : t("presets.new")}
        className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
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
          <Input
            value={draft.description}
            onValueChange={(value) => set("description", value)}
            placeholder={t("presets.whenPlaceholder")}
          />
          <FieldDescription>{t("presets.whenHint")}</FieldDescription>
        </Field>
        {current && aside?.(current)}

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
            {AUTONOMY.map((id) => (
              <SegmentedControlItem key={id} value={id} className="flex-1">
                {t(`delegate.autonomy.${id}`)}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          <FieldDescription>{t(`delegate.autonomyHint.${draft.autonomy}`)}</FieldDescription>
        </FieldSet>

        <PresetCommands
          // Um preset por vez: o aviso de autonomia e o campo livre não passam para o próximo.
          key={selected}
          commands={draft.commands ?? []}
          agent={draft.agent}
          autonomy={draft.autonomy}
          onChange={(next) => set("commands", next)}
          onAutonomy={(next) => set("autonomy", next)}
        />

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
          omp={draft.agent === "omp"}
          open={active}
          onChange={(next) => set("plugin_tools", next)}
        />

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

        <Field invalid={costInvalid}>
          <FieldLabel>{t("presets.maxCost")}</FieldLabel>
          <Input
            value={cost}
            onValueChange={setCost}
            inputMode="decimal"
            placeholder={t("presets.noLimit")}
            className="w-40"
          />
          <FieldDescription>{t("presets.maxCostHint")}</FieldDescription>
        </Field>

        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        <div className="border-line bg-bg sticky bottom-0 flex flex-wrap justify-end gap-2 border-t pt-4">
          {current && (
            <Button
              className="text-failed mr-auto"
              {...deleteAction.button(() =>
                remove
                  .mutateAsync(current.id)
                  .then(() => {
                    setSelected(null);
                    edit(others[0] ?? null);
                  })
                  .catch((e: Error) => toast.error(t("presets.deleteError"), { description: e.message })), { confirm: t("presets.deleteConfirm", { name: current.name }) })}
            >
              <Trash2Icon aria-hidden /> {t("presets.delete")}
            </Button>
          )}
          {current && (
            <>
              <Button
                {...duplicateAction.button(() =>
                  duplicate
                    .mutateAsync(current.id)
                    .then((copy) => {
                      edit(copy);
                      toast.success(t("presets.duplicated", { name: copy.name }));
                    })
                    .catch((e: Error) => toast.error(t("presets.duplicateError"), { description: e.message })), { disabled: duplicate.isPending })}
              >
                <CopyIcon aria-hidden /> {t("presets.duplicate")}
              </Button>
              <Button
                {...useNowAction.button(() => {
                  onUse?.();
                  // Depois de fechar o diálogo (quando há um): dois diálogos modais não abrem juntos.
                  setTimeout(() => runAction("tasks.delegate", { kind: "prefill", prompt: "", cwd: "", role: current.name }), 0);
                })}
              >
                <SendIcon aria-hidden /> {t("presets.useNow")}
              </Button>
            </>
          )}
          {closeButton}
          <Button type="submit" disabled={!canSave} className="bg-primary text-primary-fg border-primary">
            {t(current ? "presets.save" : "presets.create")}
          </Button>
        </div>
      </form>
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
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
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
          closeButton={<DialogClose>{t("presets.close")}</DialogClose>}
        />
      </DialogContent>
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
  omp,
  open,
  onChange,
}: {
  selected: string[];
  omp: boolean;
  open: boolean;
  onChange: (ids: string[]) => void;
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
    onChange(on ? [...selected.filter((s) => s !== id), id] : selected.filter((s) => s !== id));
  return (
    <FieldSet>
      <FieldLegend>{t("presets.plugins")}</FieldLegend>
      <FieldDescription>{omp ? t("presets.pluginsOmp") : t("presets.pluginsHint")}</FieldDescription>
      {plugins.isError && <p role="alert" className="text-failed text-sm">{plugins.error.message}</p>}
      {plugins.isSuccess && rows.length === 0 && <p className="text-muted-fg text-sm">{t("presets.pluginsNone")}</p>}
      {rows.map((row) => {
        const checked = selected.includes(row.id);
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
