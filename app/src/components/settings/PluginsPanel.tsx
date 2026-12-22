import { MenuItem } from "@ui-sdk/react/menu";
import { ActionButton, ActionMenuItem } from "@/components/ActionButton";
import { RowMenu } from "@/components/menus/ActionMenu";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CheckIcon, RefreshCwIcon, ShieldAlertIcon, ShieldCheckIcon } from "lucide-react";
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
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type PluginInfo, type PluginManifest, type PluginRuntime, type PluginSettingField, type PluginStatus } from "@/api";
import { PluginCatalog } from "./PluginCatalog";
import { PluginExtensions } from "./PluginExtensions";
import { CodeIndexSettings } from "@/components/CodeIndexSettings";
import { InlineField } from "@/components/settings/custom";
import { cx } from "@/lib/cx";
import { useSystem } from "@/lib/daemon";
import { dateTime } from "@/lib/format";
import {
  runsCode,
  scopeLabel,
  useApiScopes,
  useEnablePlugin,
  usePluginConfig,
  usePluginLogs,
  usePluginOpError,
  usePlugins,
  useSavePluginConfig,
} from "@/lib/plugins";

/**
 * Plugins da pasta do daemon: estado, estado de execução, aprovação das
 * permissões, configuração e logs. O conteúdo vem de terceiros e o daemon já limita os textos.
 */
export function PluginsPanel() {
  const { t } = useTranslation();
  const plugins = usePlugins();
  const list = plugins.data ?? [];

  return (
    <section aria-labelledby="plugins-title" className="flex flex-col gap-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h3 id="plugins-title" className="text-sm font-medium">{t("plugins.title")}</h3>
          <p className="text-muted-fg text-sm">{t("plugins.description")}</p>
        </div>
        <Button
          aria-label={t("plugins.reload")}
          title={t("plugins.reload")}
          onClick={() => void plugins.refetch()}
          disabled={plugins.isFetching}
          className="shrink-0"
        >
          <RefreshCwIcon aria-hidden className={cx("size-4", plugins.isFetching && "animate-spin motion-reduce:animate-none")} />
        </Button>
      </div>

      <SandboxStatus />
      <PluginCatalog installed={list} />

      {plugins.isError ? (
        <p role="alert" className="text-failed text-sm">{plugins.error.message || t("plugins.loadError")}</p>
      ) : plugins.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("plugins.loading")}</p>
      ) : list.length === 0 ? (
        <EmptyPlugins />
      ) : (
        <ul className="flex flex-col gap-3" aria-label={t("plugins.list")}>
          {list.map((plugin) => (
            <PluginCard key={plugin.dir} plugin={plugin} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** O sandbox dos plugins (`GET /api/system`) e o aviso de confiança por plugin no Windows. */
function SandboxStatus() {
  const { t } = useTranslation();
  const system = useSystem(true).data;
  const sandbox = system?.plugin_sandbox;
  if (system?.windows_plugin_trust) {
    return (
      <p role="alert" className="text-failed flex items-start gap-2 text-sm">
        <ShieldAlertIcon aria-hidden className="mt-0.5 size-4 shrink-0" />
        {t("plugins.windows.notice")}
      </p>
    );
  }
  if (!sandbox) return null;
  if (sandbox.available) {
    return (
      <p className="text-muted-fg flex items-start gap-1.5 text-xs">
        <ShieldCheckIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
        <span className="break-all">{t("plugins.sandbox.ready", { tool: sandbox.tool, version: sandbox.version })}</span>
      </p>
    );
  }
  return (
    <p role="alert" className="text-failed flex items-start gap-1.5 text-sm">
      <ShieldAlertIcon aria-hidden className="mt-0.5 size-4 shrink-0" />
      <span className="break-words">{t("plugins.sandbox.unavailable", { reason: sandbox.reason })}</span>
    </p>
  );
}

/** Onde pôr um plugin: a pasta vem da aba Sistema (`GET /api/system`), só consultada aqui. */
function EmptyPlugins() {
  const { t } = useTranslation();
  const dir = useSystem(true).data?.plugins_dir;
  return <p className="text-muted-fg text-sm">{dir ? t("plugins.empty", { dir }) : t("plugins.emptyNoDir")}</p>;
}

/** Ligar, reiniciar e desligar são ações do plugin (`PluginAdminActionHost`); abrir os painéis é estado daqui. */
function PluginCard({ plugin }: { plugin: PluginInfo }) {
  const { t } = useTranslation();
  const error = usePluginOpError(plugin.id);
  const target = { kind: "plugin" as const, plugin };
  const [open, setOpen] = useState<"config" | "logs" | "extensions" | null>(null);
  const manifest = plugin.manifest;
  const name = manifest?.name ?? plugin.id;
  const toggle = (panel: "config" | "logs" | "extensions") => setOpen((current) => (current === panel ? null : panel));
  return (
    <RowMenu disabled={!manifest} items={<>
      {plugin.status === "enabled" ? <>
        <MenuItem onSelect={() => toggle("extensions")}>{t("plugins.extensions")}</MenuItem>
        <ActionMenuItem id="plugins.restart" target={target}>{t("plugins.restart")}</ActionMenuItem>
      </> : <ActionMenuItem id="plugins.approve" target={target} />}
      {plugin.has_settings && <MenuItem onSelect={() => toggle("config")}>{t("plugins.settings")}</MenuItem>}
      <MenuItem onSelect={() => toggle("logs")}>{t("plugins.logs")}</MenuItem>
      <ActionMenuItem id="plugins.disable" target={target}>{t("plugins.disable")}</ActionMenuItem>
    </>}><li
      data-plugin={plugin.id}
      aria-label={name}
      className="border-line flex flex-col gap-2 rounded-lg border p-3"
    >
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <span className="text-sm font-medium break-all">{name}</span>
        {manifest && <span className="text-muted-fg text-xs tabular-nums">{manifest.version}</span>}
        <StatusPill status={plugin.status} />
      </div>
      {manifest?.description && <p className="text-muted-fg text-sm whitespace-pre-line">{manifest.description}</p>}
      {plugin.status === "invalid" && (
        <p role="alert" className="text-failed text-sm whitespace-pre-line break-words">
          {t("plugins.invalidError", { error: plugin.error ?? "" })}
        </p>
      )}
      {plugin.status === "needs_approval" && (
        <p className="text-failed flex items-start gap-1.5 text-sm">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {plugin.changes.length > 0
              ? t("plugins.changed", { fields: plugin.changes.map((c) => t(`plugins.change.${c}`)).join(", ") })
              : t("plugins.changedUnknown")}
          </span>
        </p>
      )}
      {plugin.status === "enabled" && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
          <RuntimePill runtime={plugin.runtime} />
          {plugin.approved_at && (
            <span className="text-muted-fg">{t("plugins.approvedAt", { date: dateTime(plugin.approved_at) })}</span>
          )}
        </div>
      )}
      {plugin.status === "enabled" && plugin.content_changed && (
        <p className="text-muted-fg flex items-start gap-1.5 text-xs">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span>{t("plugins.contentChanged")}</span>
        </p>
      )}
      {plugin.status === "enabled" && (plugin.runtime === "blocked" || plugin.runtime === "crashed") && (
        <p role="alert" className="text-failed flex items-start gap-1.5 text-sm">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span className="break-words whitespace-pre-line">
            {t(`plugins.runtimeReason.${plugin.runtime}`, { reason: plugin.runtime_reason ?? "" })}
          </span>
        </p>
      )}
      <p className="text-muted-fg font-mono text-xs break-all">{plugin.dir}</p>

      {manifest && (
        <div className="flex flex-wrap items-center gap-2">
          {plugin.status === "enabled" ? (
            <>
              <ActionButton id="plugins.disable" target={target} />
              <Button aria-expanded={open === "extensions"} onClick={() => toggle("extensions")}>
                <ShieldCheckIcon aria-hidden /> {t("plugins.extensions")}
              </Button>
              <ActionButton id="plugins.restart" target={target} />
            </>
          ) : (
            <ActionButton id="plugins.approve" target={target} className="bg-primary text-primary-fg border-primary" />
          )}
          {plugin.status === "needs_approval" && (
            <ActionButton id="plugins.disable" target={target} />
          )}
          {plugin.has_settings && (
            <Button aria-expanded={open === "config"} onClick={() => toggle("config")}>
              {t("plugins.settings")}
            </Button>
          )}
          <Button aria-expanded={open === "logs"} onClick={() => toggle("logs")}>
            {t("plugins.logs")}
          </Button>
        </div>
      )}
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {open === "extensions" && plugin.status === "enabled" && <PluginExtensions id={plugin.id} suggestions={plugin.manifest?.contributes.actions} />}
      {open === "config" && <PluginConfigForm id={plugin.id} name={name} active={plugin.status === "enabled"} />}
      {open === "config" && plugin.id === "code-index" && plugin.status === "enabled" && <CodeIndexSettings />}
      {open === "logs" && <PluginLogs id={plugin.id} name={name} />}
    </li></RowMenu>
  );
}

function StatusPill({ status }: { status: PluginStatus }) {
  const { t } = useTranslation();
  return (
    <span
      className={cx(
        "rounded-pill border px-2 text-xs leading-5 font-medium",
        status === "enabled" && "border-primary text-primary",
        status === "disabled" && "border-line bg-muted text-muted-fg",
        (status === "invalid" || status === "needs_approval") && "border-failed/50 text-failed",
      )}
    >
      {t(`plugins.status.${status}`)}
    </span>
  );
}

/** Estado de execução: o processo do plugin no daemon. */
function RuntimePill({ runtime }: { runtime: PluginRuntime }) {
  const { t } = useTranslation();
  return (
    <span
      data-runtime={runtime}
      className={cx(
        "rounded-pill inline-flex items-center gap-1.5 border px-2 leading-5 font-medium",
        runtime === "running" && "border-primary text-primary",
        (runtime === "not_started" || runtime === "stopped" || runtime === "starting") && "border-line text-muted-fg",
        (runtime === "blocked" || runtime === "crashed") && "border-failed/50 text-failed",
      )}
    >
      <span aria-hidden className={cx("rounded-pill size-1.5 bg-current", runtime === "starting" && "animate-pulse motion-reduce:animate-none")} />
      {t(`plugins.runtime.${runtime}`, { defaultValue: runtime })}
    </span>
  );
}

/** O que o plugin pede, em linguagem clara. Confirmar manda de volta exatamente o que foi mostrado. */
export function ApprovalDialog({ plugin, onClose }: { plugin: PluginInfo | null; onClose: () => void }) {
  const { t } = useTranslation();
  // Descrição de reserva para um escopo que o app ainda não traduz.
  const knownScopes = useApiScopes().data;
  const enable = useEnablePlugin();
  const windows = useSystem(!!plugin).data?.windows_plugin_trust === true;
  const [trusted, setTrusted] = useState(false);
  // Fica com o último plugin enquanto o diálogo fecha, para o conteúdo não sumir na animação.
  const [shown, setShown] = useState<PluginInfo | null>(plugin);
  // As ações de interface do manifesto que já ficam liberadas ao ligar: todas marcadas de início.
  const [granted, setGranted] = useState<string[]>([]);
  useEffect(() => {
    if (plugin) {
      setTrusted(false);
      setShown(plugin);
      setGranted(plugin.digest ? (plugin.manifest?.contributes.actions ?? []).map((a) => a.id) : []);
      enable.reset();
    }
    // `enable.reset` muda a cada render; só a troca de plugin importa.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugin]);
  const manifest: PluginManifest | undefined = shown?.manifest;
  const permissions = manifest?.permissions;
  const offered = manifest?.contributes.actions ?? [];
  const toggle = (id: string, on: boolean) =>
    setGranted((current) => (on ? [...current.filter((a) => a !== id), id] : current.filter((a) => a !== id)));
  const confirm = async () => {
    if (!shown || !manifest || (windows && (!trusted || !shown.digest))) return;
    try {
      await enable.mutateAsync({ id: shown.id, manifest, digest: shown.digest, actions: granted, windowsTrusted: windows && trusted });
      onClose();
    } catch {
      // O erro aparece no diálogo; a lista é relida para mostrar o manifesto atual.
    }
  };

  return (
    <Dialog open={plugin !== null} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        {shown && manifest && permissions && (
          <div className="flex flex-col gap-4">
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("plugins.approve.title", { name: manifest.name })}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("plugins.approve.description")}</DialogDescription>
            </div>

            {shown.status === "needs_approval" && shown.changes.length > 0 && (
              <p className="text-failed flex items-start gap-1.5 text-sm">
                <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
                <span>{t("plugins.changed", { fields: shown.changes.map((c) => t(`plugins.change.${c}`)).join(", ") })}</span>
              </p>
            )}

            {runsCode(permissions) && (
              <div role="note" className="border-primary bg-primary/10 flex items-start gap-2 rounded-lg border p-3 text-sm">
                <AlertTriangleIcon aria-hidden className="text-primary mt-0.5 size-4 shrink-0" />
                <div className="flex flex-col gap-0.5">
                  <strong className="font-semibold">{t("plugins.approve.runsCode")}</strong>
                  <span>
                    {t("plugins.approve.runsCodeDetail", {
                      autonomy: t(`task.autonomy.${permissions.max_autonomy ?? "read_only"}`),
                    })}
                  </span>
                </div>
              </div>
            )}

            <dl className="border-line grid grid-cols-[fit-content(10rem)_minmax(0,1fr)] gap-x-4 gap-y-3 rounded-lg border p-3 text-sm">
              <dt className="text-muted-fg">{t("plugins.approve.network")}</dt>
              <dd>{windows ? t("plugins.windows.network") : t(permissions.network ? "plugins.approve.networkOn" : "plugins.approve.networkOff")}</dd>

              <dt className="text-muted-fg">{t("plugins.approve.scopes")}</dt>
              <dd>
                {permissions.scopes.length === 0 ? (
                  t("plugins.approve.noScopes")
                ) : (
                  <ul className="flex flex-col gap-1.5" aria-label={t("plugins.approve.scopes")}>
                    {permissions.scopes.map((scope) => (
                      <li key={scope} className="flex flex-col">
                        <code className="font-mono text-xs">{scope}</code>
                        <span className="text-muted-fg text-xs">{scopeLabel(t, scope, knownScopes)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </dd>

              {permissions.max_autonomy && (
                <>
                  <dt className="text-muted-fg">{t("plugins.approve.maxAutonomy")}</dt>
                  <dd>{t(`task.autonomy.${permissions.max_autonomy}`)}</dd>
                </>
              )}

              <dt className="text-muted-fg">{t("plugins.approve.offers")}</dt>
              <dd>
                {[
                  manifest.contributes.events && t("plugins.approve.offersEvents"),
                  manifest.contributes.tools && t("plugins.approve.offersTools"),
                  manifest.contributes.work_items &&
                    t("plugins.approve.offersWorkItems", { label: manifest.contributes.work_items.label }),
                ]
                  .filter(Boolean)
                  .join("; ") || t("plugins.approve.offersNothing")}
              </dd>

              <dt className="text-muted-fg">{t("plugins.approve.command")}</dt>
              <dd>
                <code className="bg-muted block rounded-sm px-2 py-1 font-mono text-xs break-all whitespace-pre-wrap">
                  {manifest.command.join(" ")}
                </code>
              </dd>

              {shown.digest && (
                <>
                  <dt className="text-muted-fg">{t("plugins.approve.digest")}</dt>
                  <dd className="flex flex-col gap-1">
                    <code className="font-mono text-xs break-all">{shown.digest}</code>
                    <span className="text-muted-fg text-xs">{t("plugins.approve.digestHelp")}</span>
                  </dd>
                </>
              )}
            </dl>

            {offered.length > 0 && (
              <fieldset className="border-line flex flex-col gap-2 rounded-lg border p-3 text-sm">
                <legend className="px-1 font-medium">{t("plugins.approve.actions")}</legend>
                <p className="text-muted-fg text-xs">
                  {t(shown.digest ? "plugins.approve.actionsHelp" : "plugins.approve.actionsUnavailable")}
                </p>
                {offered.map((action) => (
                  <label key={action.id} className="flex items-start gap-2">
                    <Checkbox
                      disabled={!shown.digest || enable.isPending}
                      checked={granted.includes(action.id)}
                      onCheckedChange={(on) => toggle(action.id, on === true)}
                      className="mt-0.5"
                    >
                      <CheckboxIndicator>
                        <CheckIcon aria-hidden="true" />
                      </CheckboxIndicator>
                    </Checkbox>
                    <span className="flex min-w-0 flex-col">
                      <span>{action.label}</span>
                      <span className="text-muted-fg text-xs">{t(`plugins.approve.where.${action.location}`)}</span>
                    </span>
                  </label>
                ))}
              </fieldset>
            )}

            {windows ? (
              <div className="border-failed flex flex-col gap-2 rounded-lg border p-3 text-sm">
                <strong className="text-failed flex items-center gap-2">
                  <ShieldAlertIcon aria-hidden className="size-4 shrink-0" />
                  {t("plugins.windows.title")}
                </strong>
                <p>{t("plugins.windows.risk")}</p>
                {shown.digest ? (
                  <label className="flex items-start gap-2 font-medium">
                    <Checkbox checked={trusted} disabled={enable.isPending}
                      onCheckedChange={(on) => setTrusted(on === true)} className="mt-0.5">
                      <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
                    </Checkbox>
                    {t("plugins.windows.consent", { id: shown.id })}
                  </label>
                ) : <p role="alert">{t("plugins.windows.noDigest")}</p>}
              </div>
            ) : (
              <p className="text-muted-fg flex items-start gap-1.5 text-xs">
                <ShieldCheckIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
                <span>{t("plugins.approve.sandbox")}</span>
              </p>
            )}

            {enable.isError && (
              <p role="alert" className="text-failed text-sm">
                {enable.error.message}
              </p>
            )}

            <div className="flex justify-end gap-2">
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button
                onClick={() => void confirm()}
                disabled={enable.isPending || enable.isError || (windows && (!trusted || !shown.digest))}
                className="bg-primary text-primary-fg border-primary"
              >
                {t("plugins.approve.confirm")}
              </Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** Formulário gerado do esquema do plugin; o daemon confere de novo ao salvar. */
function PluginConfigForm({ id, name, active }: { id: string; name: string; active: boolean }) {
  const [testing, setTesting] = useState(false);
  const { t } = useTranslation();
  const config = usePluginConfig(id, true);
  const save = useSavePluginConfig(id);
  const [draft, setDraft] = useState<Record<string, unknown> | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const probe = async () => {
    setTesting(true);
    setStatus(null);
    try {
      const result = await api.probePlugin(id);
      setStatus({ kind: "ok", text: t(result.transport === "cli" ? "plugins.cliReady" : "plugins.serverReady") });
    } catch (error) {
      setStatus({ kind: "error", text: error instanceof Error ? error.message : t("connections.testError") });
    } finally {
      setTesting(false);
    }
  };
  const saved = config.data?.values;
  const values = draft ?? saved ?? {};
  const fields = (config.data?.schema?.fields ?? []).filter((field) => id !== "ai-memory" || field.key === "transport");
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(saved);

  if (config.isError) return <p role="alert" className="text-failed text-sm">{config.error.message}</p>;
  if (!config.data) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("plugins.loading")}</p>;

  const set = (key: string, value: unknown) => {
    setDraft({ ...values, [key]: value });
    setStatus(null);
  };
  const submit = async () => {
    if (!draft) return;
    try {
      await save.mutateAsync(draft);
      setDraft(null);
      setStatus({ kind: "ok", text: t("plugins.configSaved") });
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("plugins.configError") });
    }
  };

  return (
    <form
      aria-label={t("plugins.settingsOf", { name })}
      className="border-line flex flex-col gap-3 border-t pt-3"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {fields.length === 0 && <p className="text-muted-fg text-sm">{t("plugins.noSettings")}</p>}
      {fields.map((field) => (
        <ConfigField key={field.key} field={field} value={values[field.key]} onChange={(v) => set(field.key, v)} />
      ))}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={cx("text-sm", status.kind === "error" ? "text-failed" : "text-muted-fg")}>
            {status.text}
          </p>
        )}
        {active && (id === "ai-memory" || id === "code-index") && (
          <Button type="button" disabled={dirty || testing || save.isPending} onClick={() => void probe()}>
            {t("plugins.probe")}
          </Button>
        )}
        <Button type="submit" disabled={!dirty || save.isPending || testing} className="bg-primary text-primary-fg border-primary">
          {t("plugins.saveSettings")}
        </Button>
      </div>
    </form>
  );
}

function ConfigField({ field, value, onChange }: { field: PluginSettingField; value: unknown; onChange: (v: unknown) => void }) {
  if (field.type === "boolean") {
    return (
      <InlineField label={field.label} description={field.description}>
        <Switch checked={value === true} onCheckedChange={(checked) => onChange(checked)}>
          <SwitchThumb />
        </Switch>
      </InlineField>
    );
  }
  if (field.type === "select") {
    const options = field.options ?? [];
    return (
      <InlineField label={field.label} description={field.description}>
        <Select
          value={typeof value === "string" ? value : null}
          onValueChange={(v) => typeof v === "string" && onChange(v)}
          items={options}
        >
          <SelectTrigger className="w-44 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
          </SelectContent>
        </Select>
      </InlineField>
    );
  }
  const number = field.type === "number";
  return (
    <InlineField label={field.label} description={field.description}>
      <Input
        className="w-44"
        type={number ? "number" : "text"}
        value={value == null ? "" : String(value)}
        onChange={(e) => {
          const text = e.currentTarget.value;
          if (!number) onChange(text);
          else onChange(text.trim() === "" || Number.isNaN(Number(text)) ? null : Number(text));
        }}
      />
    </InlineField>
  );
}

function PluginLogs({ id, name }: { id: string; name: string }) {
  const { t } = useTranslation();
  const logs = usePluginLogs(id, true);
  const lines = logs.data ?? [];
  return (
    <section aria-label={t("plugins.logsOf", { name })} className="border-line flex flex-col gap-2 border-t pt-3">
      {logs.isError ? (
        <p role="alert" className="text-failed text-sm">{logs.error.message}</p>
      ) : logs.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("plugins.loading")}</p>
      ) : lines.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("plugins.logsEmpty")}</p>
      ) : (
        <pre className="bg-muted max-h-64 overflow-auto rounded-sm p-2 font-mono text-xs whitespace-pre-wrap break-words">
          {lines.map((l) => `${dateTime(l.at)} [${l.stream}]${l.level ? ` ${l.level}` : ""} ${l.line}`).join("\n")}
        </pre>
      )}
    </section>
  );
}
