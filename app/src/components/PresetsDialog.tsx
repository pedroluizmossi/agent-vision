import { useEffect, useState } from "react";
import { runCommand, useCommand } from "@/lib/commands";
import { useTranslation } from "react-i18next";
import { BotIcon, CheckIcon, PlusIcon, Trash2Icon, CopyIcon, SendIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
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
  type McpServerRef,
  type Preset,
  type PresetInput,
  type PresetUsage,
} from "@/api";
import { useDeletePreset, useDuplicatePreset, usePresetUsage, usePresets, useSavePreset } from "@/lib/daemon";
import { usePlugins } from "@/lib/plugins";
import { count, money } from "@/lib/format";
import type { UserSettings } from "@/lib/user-settings";
import { AGENT_BRAND } from "@/lib/brands";
import { ModelFields } from "./ModelFields";
import { AgentChip, BrandDot } from "./StatusBadge";

const AUTONOMY: Autonomy[] = ["read_only", "edit", "full"];
/** Valor do Listbox para o preset que ainda não foi salvo. */
const NEW = "new";
/** Mesmas regras de `validate_mcp_servers` no core. */
const MAX_MCP_SERVERS = 8;
const RESERVED_MCP_NAMES = ["agent_vision", "agent-vision", "av", "code_index", "code-index", "orchestration"];

function isLoopbackHost(host: string): boolean {
  const h = host.toLowerCase();
  if (h === "localhost" || h === "[::1]") return true;
  const parts = h.split(".");
  return parts.length === 4 && parts[0] === "127" && parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) <= 255);
}

/** Chave do erro de um servidor MCP (`presets.mcpError.*`), ou `null` se está certo. */
export function mcpServerProblem(server: McpServerRef, all: McpServerRef[], index: number): string | null {
  const name = server.name.trim();
  if (!/^[a-z0-9_-]{1,32}$/.test(name) || name.includes("__")) return "name";
  if (RESERVED_MCP_NAMES.includes(name)) return "reserved";
  if (all.some((other, i) => i < index && other.name.trim() === name)) return "duplicate";
  const url = server.url.trim().replace(/\/+$/, "");
  const match = /^(https?):\/\/([^/?#@\\\s]+)([^?#@\\\s]*)$/i.exec(url);
  if (!match) return "url";
  const host = match[2].startsWith("[") ? match[2].slice(0, match[2].indexOf("]") + 1) : match[2].split(":")[0];
  if (match[1].toLowerCase() === "http" && !isLoopbackHost(host)) return "url";
  const token = server.token_env?.trim() ?? "";
  if (token !== "" && !/^[A-Z][A-Z0-9_]{0,63}$/.test(token)) return "token";
  return null;
}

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
  };
}

/** Só o que se edita; id e datas são do daemon. */
function inputOf(preset: Preset): PresetInput {
  const { id: _id, created_at: _created, updated_at: _updated, ...input } = preset;
  return input;
}

/** Presets de agent: papéis com CLI, modelo, autonomia e instruções, guardados no daemon. */
export function PresetsDialog({ disabled, defaults }: { disabled: boolean; defaults: UserSettings }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { data: presets = [] } = usePresets();
  const usage = usePresetUsage(30, open).data ?? [];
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
    setDraft(preset ? inputOf(preset) : blank(defaults));
    setCost(preset?.max_cost_usd != null ? String(preset.max_cost_usd) : "");
    setError(null);
  };
  // Ao abrir, começa pelo primeiro preset (ou por um novo, se não houver nenhum).
  useEffect(() => {
    if (open && selected == null) edit(presets[0] ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, presets.length]);

  const set = <K extends keyof PresetInput>(key: K, value: PresetInput[K]) =>
    setDraft((current) => ({ ...current, [key]: value }));
  const current = presets.find((p) => p.id === selected);
  const others = presets.filter((p) => p.id !== selected);
  const maxCost = cost.trim() === "" ? null : Number(cost.replace(",", "."));
  const costInvalid = maxCost != null && !(Number.isFinite(maxCost) && maxCost > 0);
  const servers = draft.mcp_servers ?? [];
  const serversInvalid = servers.some((server, i) => mcpServerProblem(server, servers, i) != null);
  const canSave = draft.name.trim() !== "" && !costInvalid && !serversInvalid && !save.isPending;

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
          mcp_servers: servers.map((s) => ({
            name: s.name.trim(),
            url: s.url.trim(),
            token_env: s.token_env?.trim() || null,
          })),
        },
      });
      edit(saved);
      toast.success(t("presets.saved", { name: saved.name }));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("presets.saveError"));
    }
  };

  const change = (next: boolean) => {
    if (next) setSelected(null);
    setOpen(next);
  };
  useCommand("presets", () => !disabled && change(true));

  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogTrigger disabled={disabled} aria-label={t("presets.title")} title={t("presets.title")}>
        <BotIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-lg h-[min(53rem,calc(100dvh-2rem))] gap-5 overflow-hidden">
        <div className="flex shrink-0 flex-col gap-1">
          <DialogTitle>{t("presets.title")}</DialogTitle>
          <DialogDescription>{t("presets.description")}</DialogDescription>
        </div>

        <div className="flex min-h-0 flex-1 gap-5">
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
                  <span className="w-full truncate text-sm font-medium">{p.name}</span>
                  <AgentChip agent={p.agent} />
                  <PresetUsageLine usage={usage.find((u) => u.preset_id === p.id)} />
                </ListboxItem>
              ))}
            </Listbox>
            <Button onClick={() => edit(null)} className="shrink-0">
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
            <Field>
              <FieldLabel>{t("presets.name")}</FieldLabel>
              <Input
                value={draft.name}
                onValueChange={(value) => set("name", value)}
                maxLength={40}
                required
                placeholder={t("presets.namePlaceholder")}
              />
            </Field>
            <Field>
              <FieldLabel>{t("presets.when")}</FieldLabel>
              <Input
                value={draft.description}
                onValueChange={(value) => set("description", value)}
                placeholder={t("presets.whenPlaceholder")}
              />
              <FieldDescription>{t("presets.whenHint")}</FieldDescription>
            </Field>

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
                enabled={open}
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

            <McpServersFields
              servers={servers}
              omp={draft.agent === "omp"}
              onChange={(next) => set("mcp_servers", next)}
            />

            <PluginToolsFields
              selected={draft.plugin_tools ?? []}
              omp={draft.agent === "omp"}
              open={open}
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
                  data-agent-confirm={t("presets.deleteConfirm", { name: current.name })}
                  onClick={() =>
                    remove
                      .mutateAsync(current.id)
                      .then(() => {
                        setSelected(null);
                        edit(others[0] ?? null);
                      })
                      .catch((e: Error) => toast.error(t("presets.deleteError"), { description: e.message }))
                  }
                >
                  <Trash2Icon aria-hidden /> {t("presets.delete")}
                </Button>
              )}
              {current && (
                <>
                  <Button
                    disabled={duplicate.isPending}
                    onClick={() =>
                      duplicate
                        .mutateAsync(current.id)
                        .then((copy) => {
                          edit(copy);
                          toast.success(t("presets.duplicated", { name: copy.name }));
                        })
                        .catch((e: Error) => toast.error(t("presets.duplicateError"), { description: e.message }))
                    }
                  >
                    <CopyIcon aria-hidden /> {t("presets.duplicate")}
                  </Button>
                  <Button
                    onClick={() => {
                      setOpen(false);
                      // Depois de fechar: dois diálogos modais não abrem juntos.
                      setTimeout(() => runCommand("delegate", { kind: "prefill", prompt: "", cwd: "", role: current.name }), 0);
                    }}
                  >
                    <SendIcon aria-hidden /> {t("presets.useNow")}
                  </Button>
                </>
              )}
              <DialogClose>{t("presets.close")}</DialogClose>
              <Button type="submit" disabled={!canSave} className="bg-primary text-primary-fg border-primary">
                {t(current ? "presets.save" : "presets.create")}
              </Button>
            </div>
          </form>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Lista de servidores MCP HTTP do preset: nome, URL e o nome da variável do token. */
function McpServersFields({
  servers,
  omp,
  onChange,
}: {
  servers: McpServerRef[];
  omp: boolean;
  onChange: (servers: McpServerRef[]) => void;
}) {
  const { t } = useTranslation();
  const update = (index: number, patch: Partial<McpServerRef>) =>
    onChange(servers.map((s, i) => (i === index ? { ...s, ...patch } : s)));
  return (
    <FieldSet>
      <FieldLegend>{t("presets.mcp")}</FieldLegend>
      <FieldDescription>{omp ? t("presets.mcpOmp") : t("presets.mcpHint")}</FieldDescription>
      {servers.length === 0 && <p className="text-muted-fg text-sm">{t("presets.mcpNone")}</p>}
      {servers.map((server, index) => {
        const problem = mcpServerProblem(server, servers, index);
        const row = t("presets.mcpRow", { n: index + 1 });
        return (
          <div
            key={index}
            role="group"
            aria-label={row}
            className="border-line flex flex-col gap-2 rounded-lg border p-3"
          >
            <div className="grid gap-2 sm:grid-cols-[minmax(0,10rem)_minmax(0,1fr)]">
              <Field invalid={problem && ["name", "reserved", "duplicate"].includes(problem) ? true : undefined}>
                <FieldLabel>{t("presets.mcpName")}</FieldLabel>
                <Input
                  value={server.name}
                  onValueChange={(value) => update(index, { name: value })}
                  maxLength={32}
                  placeholder="jira"
                  spellCheck={false}
                />
              </Field>
              <Field invalid={problem === "url" ? true : undefined}>
                <FieldLabel>{t("presets.mcpUrl")}</FieldLabel>
                <Input
                  value={server.url}
                  onValueChange={(value) => update(index, { url: value })}
                  inputMode="url"
                  placeholder="https://mcp.exemplo.com/mcp"
                  spellCheck={false}
                />
              </Field>
            </div>
            <div className="flex items-end gap-2">
              <Field invalid={problem === "token" ? true : undefined} className="min-w-0 flex-1">
                <FieldLabel>{t("presets.mcpToken")}</FieldLabel>
                <Input
                  value={server.token_env ?? ""}
                  onValueChange={(value) => update(index, { token_env: value })}
                  maxLength={64}
                  placeholder={t("presets.mcpTokenPlaceholder")}
                  spellCheck={false}
                  className="font-mono"
                />
              </Field>
              <Button
                aria-label={t("presets.mcpRemove", { name: server.name.trim() || row })}
                title={t("presets.mcpRemove", { name: server.name.trim() || row })}
                onClick={() => onChange(servers.filter((_, i) => i !== index))}
              >
                <Trash2Icon aria-hidden="true" />
              </Button>
            </div>
            {problem && (
              <p role="alert" className="text-failed text-sm">
                {t(`presets.mcpError.${problem}`)}
              </p>
            )}
          </div>
        );
      })}
      <Button
        className="self-start"
        disabled={servers.length >= MAX_MCP_SERVERS}
        onClick={() => onChange([...servers, { name: "", url: "", token_env: null }])}
      >
        <PlusIcon aria-hidden="true" /> {t("presets.mcpAdd")}
      </Button>
    </FieldSet>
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
  if (!usage) return <span className="text-muted-fg text-xs">{t("presets.usageNone")}</span>;
  return (
    <span className="text-muted-fg text-xs tabular-nums">
      {t("presets.usage", { count: usage.tasks, cost: money(usage.cost_usd), tasks: count(usage.tasks) })}
      {usage.failed > 0 && <span className="text-failed"> · {t("presets.usageFailed", { count: usage.failed })}</span>}
    </span>
  );
}
