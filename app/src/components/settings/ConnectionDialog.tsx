import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, PlayIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Connection, ConnectionInput, ConnectionTestResult, Credential } from "@/api";
import { connectionCatalog } from "@/lib/connection-catalog";
import { formatEnv, joinCommand, parseEnv, splitCommand, useSaveConnection, useTestConnection } from "@/lib/connections";
import { VaultSecretField } from "./VaultSecretField";
import { cx } from "@/lib/cx";
import { usePlugins } from "@/lib/plugins";

type Kind = "http" | "stdio";
type CredKind = "none" | "env" | "command" | "vault";
type Target = "bearer" | "header" | "env";

interface Draft {
  name: string;
  description: string;
  kind: Kind;
  url: string;
  command: string;
  env: string;
  cwd: string;
  cred: CredKind;
  credVar: string;
  credCommand: string;
  /** O nome do segredo no cofre (fonte "Cofre"). */
  credVault: string;
  target: Target;
  header: string;
  envVar: string;
  everywhere: boolean;
  terminal: boolean;
  enabled: boolean;
  tools: string[];
  readTools: string[] | null;
}

function draftOf(input: ConnectionInput | null): Draft {
  const transport = input?.transport;
  const credential = input?.credential ?? null;
  return {
    name: input?.name ?? "",
    description: input?.description ?? "",
    kind: transport?.kind ?? "http",
    url: transport?.kind === "http" ? transport.url : "",
    command: transport?.kind === "stdio" ? joinCommand(transport.command) : "",
    env: transport?.kind === "stdio" ? formatEnv(transport.env as Record<string, string> | undefined) : "",
    cwd: transport?.kind === "stdio" ? (transport.cwd ?? "") : "",
    cred: credential ? credential.source.from : "none",
    credVar: credential?.source.from === "env" ? credential.source.var : "",
    credCommand: credential?.source.from === "command" ? joinCommand(credential.source.command) : "",
    credVault: credential?.source.from === "vault" ? credential.source.name : "",
    target: credential?.target.to ?? (transport?.kind === "stdio" ? "env" : "bearer"),
    header: credential?.target.to === "header" ? credential.target.name : "",
    envVar: credential?.target.to === "env" ? credential.target.var : "",
    everywhere: input?.everywhere ?? false,
    terminal: input?.terminal ?? true,
    enabled: input?.enabled ?? true,
    tools: input?.tools ?? [],
    readTools: input?.read_tools ?? null,
  };
}

/** Os campos que dizem qual é o servidor: o resultado de um teste só vale para eles. */
const serverOf = (d: Draft) => JSON.stringify([d.kind, d.url, d.command, d.env, d.cwd]);

/** O que vai para o daemon (ele valida e normaliza). */
function inputOf(d: Draft, note: string | null = null): ConnectionInput {
  let credential: Credential | null = null;
  if (d.cred !== "none") {
    const source: Credential["source"] =
      d.cred === "env"
        ? { from: "env", var: d.credVar.trim() }
        : d.cred === "vault"
          ? { from: "vault", name: d.credVault }
          : { from: "command", command: splitCommand(d.credCommand) };
    const target: Credential["target"] =
      d.kind === "stdio"
        ? { to: "env", var: d.envVar.trim() }
        : d.target === "header"
          ? { to: "header", name: d.header.trim() }
          : { to: "bearer" };
    credential = { source, target };
  }
  const env = parseEnv(d.env);
  return {
    name: d.name.trim(),
    description: d.description.trim(),
    transport:
      d.kind === "http"
        ? { kind: "http", url: d.url.trim() }
        : { kind: "stdio", command: splitCommand(d.command), env, cwd: d.cwd.trim() || null },
    credential,
    tools: d.tools,
    read_tools: d.readTools,
    everywhere: d.everywhere,
    terminal: d.terminal,
    enabled: d.enabled,
    note,
  };
}

/**
 * Cria ou muda uma conexão. `editing` nulo: nova (com o catálogo de servidores conhecidos para começar).
 * O botão Testar fala com a configuração da tela; a lista que ele traz escolhe as ferramentas oferecidas e
 * as que contam como leitura.
 */
export function ConnectionDialog({ open, editing, onClose }: { open: boolean; editing: Connection | null; onClose: () => void }) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      {open && <ConnectionDialogForm key={editing?.name ?? "new"} editing={editing} onClose={onClose} />}
    </Dialog>
  );
}

function ConnectionDialogForm({ editing, onClose }: { editing: Connection | null; onClose: () => void }) {
  const { t } = useTranslation();
  const catalog = connectionCatalog(usePlugins().data);
  const save = useSaveConnection();
  const test = useTestConnection();
  const [draft, setDraft] = useState<Draft>(() => draftOf(editing));
  const [error, setError] = useState<string | null>(null);
  const [approved, approve] = useState("");
  const destination = JSON.stringify([draft.name, draft.kind, draft.url, draft.command, draft.env, draft.cwd, draft.credVault, draft.target, draft.header, draft.envVar]);
  const blocked = draft.cred === "vault" && (!draft.credVault || approved !== destination);
  // As ferramentas testadas são do servidor de antes: marcá-las gravaria nomes que o novo não tem. O teste pode
  // demorar, e o endereço mudar antes da resposta.
  const [lastTest, setLastTest] = useState<{ server: string; result: ConnectionTestResult } | null>(null);
  const tested = lastTest?.server === serverOf(draft) ? lastTest.result : null;

  const set = <K extends keyof Draft>(key: K, value: Draft[K]) => setDraft((d) => ({ ...d, [key]: value }));
  // Uma credencial que veio sem segredo na importação perde o aviso quando o usuário define uma.
  const note = editing?.note && draft.cred === "none" ? editing.note : null;

  const runTest = async () => {
    setError(null);
    const server = serverOf(draft);
    try {
      setLastTest({ server, result: await test.mutateAsync(inputOf(draft)) });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("connections.testError"));
    }
  };

  const submit = async () => {
    setError(null);
    try {
      await save.mutateAsync({ previous: editing?.name ?? null, input: inputOf(draft, note) });
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("connections.saveError"));
    }
  };

  const offered = (tool: string) => draft.tools.length === 0 || draft.tools.includes(tool);
  const toggleOffered = (tool: string, on: boolean, all: string[]) => {
    const current = draft.tools.length === 0 ? all : draft.tools;
    const next = on ? [...current.filter((x) => x !== tool), tool] : current.filter((x) => x !== tool);
    // A ferramenta que o servidor não tem mais sai da conta: com ela, uma lista parcial passaria por "todas".
    const known = next.filter((x) => all.includes(x));
    // Lista vazia quer dizer "todas": desmarcar a última ligaria todas de novo. A última fica marcada.
    if (known.length === 0) return;
    set("tools", known.length === all.length ? [] : known);
  };
  const readsOnly = (tool: string, hint: boolean) => (draft.readTools ? draft.readTools.includes(tool) : hint);
  const toggleRead = (tool: string, on: boolean) => {
    const hinted = (tested?.tools ?? []).filter((x) => x.read_only_hint).map((x) => x.name);
    const current = draft.readTools ?? hinted;
    set("readTools", on ? [...current.filter((x) => x !== tool), tool] : current.filter((x) => x !== tool));
  };

  return (
    <DialogContent className="modal-md max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">
            {editing ? t("connections.editTitle", { name: editing.name }) : t("connections.newTitle")}
          </DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("connections.dialogDescription")}</DialogDescription>
        </div>

        {!editing && catalog.length > 0 && (
          <Field>
            <FieldLabel>{t("connections.catalog")}</FieldLabel>
            <Select
              value={null}
              onValueChange={(id) => {
                const entry = catalog.find((e) => e.id === id);
                if (entry) setDraft(draftOf(entry.input));
              }}
              items={catalog.map((e) => ({ value: e.id, label: e.label }))}
            >
              <SelectTrigger className="w-full justify-between">
                <SelectValue placeholder={t("connections.catalogPlaceholder")} />
              </SelectTrigger>
              <SelectContent>
                {catalog.map((e) => (
                  <SelectItem key={e.id} value={e.id}>{e.label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            <FieldDescription>{t("connections.catalogHint")}</FieldDescription>
          </Field>
        )}

        {editing?.note && (
          <p role="note" className="border-line bg-muted rounded-lg border p-2 text-sm">{editing.note}</p>
        )}

        <div className="grid gap-3 sm:grid-cols-2">
          <Field>
            <FieldLabel>{t("connections.name")}</FieldLabel>
            <Input value={draft.name} onChange={(e) => set("name", e.currentTarget.value)} placeholder="jira" autoComplete="off" spellCheck={false} />
            <FieldDescription>{t("connections.nameHint")}</FieldDescription>
          </Field>
          <Field>
            <FieldLabel>{t("connections.description")}</FieldLabel>
            <Input value={draft.description} onChange={(e) => set("description", e.currentTarget.value)} />
          </Field>
        </div>

        <Field>
          <FieldLabel>{t("connections.transport")}</FieldLabel>
          <SegmentedControl
            aria-label={t("connections.transport")}
            value={draft.kind}
            onValueChange={(v) => {
              if (v !== "http" && v !== "stdio") return;
              setDraft((d) => ({ ...d, kind: v, target: v === "stdio" ? "env" : d.target === "env" ? "bearer" : d.target }));
            }}
            className="w-full"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="http" className="flex-1">{t("connections.http")}</SegmentedControlItem>
            <SegmentedControlItem value="stdio" className="flex-1">{t("connections.stdio")}</SegmentedControlItem>
          </SegmentedControl>
        </Field>

        {draft.kind === "http" ? (
          <Field>
            <FieldLabel>{t("connections.url")}</FieldLabel>
            <Input value={draft.url} onChange={(e) => set("url", e.currentTarget.value)} placeholder="https://mcp.example.com/mcp" spellCheck={false} />
          </Field>
        ) : (
          <>
            <Field>
              <FieldLabel>{t("connections.command")}</FieldLabel>
              <Input
                value={draft.command}
                onChange={(e) => set("command", e.currentTarget.value)}
                placeholder="npx -y @org/mcp-server"
                className="font-mono"
                spellCheck={false}
              />
              <FieldDescription>{t("connections.commandHint")}</FieldDescription>
            </Field>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field>
                <FieldLabel>{t("connections.env")}</FieldLabel>
                <Textarea rows={2} value={draft.env} onChange={(e) => set("env", e.currentTarget.value)} placeholder="LOG_LEVEL=info" className="font-mono" spellCheck={false} />
                <FieldDescription>{t("connections.envHint")}</FieldDescription>
              </Field>
              <Field>
                <FieldLabel>{t("connections.cwd")}</FieldLabel>
                <Input value={draft.cwd} onChange={(e) => set("cwd", e.currentTarget.value)} placeholder="~" spellCheck={false} />
              </Field>
            </div>
          </>
        )}

        <FieldSet className="flex flex-col gap-3">
          <FieldLegend>{t("connections.credential")}</FieldLegend>
          <FieldDescription>{t("connections.credentialHint")}</FieldDescription>
          <SegmentedControl
            aria-label={t("connections.credential")}
            value={draft.cred}
            onValueChange={(v) => (v === "none" || v === "env" || v === "command" || v === "vault") && set("cred", v)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="none" className="flex-1">{t("connections.credNone")}</SegmentedControlItem>
            <SegmentedControlItem value="command" className="flex-1">{t("connections.credCommand")}</SegmentedControlItem>
            <SegmentedControlItem value="env" className="flex-1">{t("connections.credEnv")}</SegmentedControlItem>
            <SegmentedControlItem value="vault" className="flex-1">{t("vault.cred")}</SegmentedControlItem>
          </SegmentedControl>
          {draft.cred === "vault" && <VaultSecretField open value={draft.credVault} onChange={(v) => set("credVault", v)} />}
          {draft.cred === "vault" && draft.credVault && (
            <label className="flex items-center gap-2 break-all text-sm">
              <Checkbox checked={!blocked} onCheckedChange={(v) => approve(v === true ? destination : "")}>
                <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
              </Checkbox>
              {t("vault.authorize", { name: draft.credVault, target: draft.kind === "http" ? draft.url : draft.command })}
            </label>
          )}
          {draft.cred === "command" && (
            <Field>
              <FieldLabel>{t("connections.credCommandLabel")}</FieldLabel>
              <Input value={draft.credCommand} onChange={(e) => set("credCommand", e.currentTarget.value)} placeholder="pass show jira" className="font-mono" spellCheck={false} />
              <FieldDescription>{t("connections.credCommandHint")}</FieldDescription>
            </Field>
          )}
          {draft.cred === "env" && (
            <Field>
              <FieldLabel>{t("connections.credEnvLabel")}</FieldLabel>
              <Input value={draft.credVar} onChange={(e) => set("credVar", e.currentTarget.value)} placeholder="JIRA_TOKEN" className="font-mono" spellCheck={false} />
              <FieldDescription>{t("connections.credEnvHint")}</FieldDescription>
            </Field>
          )}
          {draft.cred !== "none" &&
            (draft.kind === "stdio" ? (
              <Field>
                <FieldLabel>{t("connections.targetEnv")}</FieldLabel>
                <Input value={draft.envVar} onChange={(e) => set("envVar", e.currentTarget.value)} placeholder="API_KEY" className="font-mono" spellCheck={false} />
              </Field>
            ) : (
              <div className="grid gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel>{t("connections.target")}</FieldLabel>
                  <SegmentedControl
                    aria-label={t("connections.target")}
                    value={draft.target === "header" ? "header" : "bearer"}
                    onValueChange={(v) => (v === "bearer" || v === "header") && set("target", v)}
                    className="w-full"
                  >
                    <SegmentedControlIndicator />
                    <SegmentedControlItem value="bearer" className="flex-1">Bearer</SegmentedControlItem>
                    <SegmentedControlItem value="header" className="flex-1">{t("connections.targetHeader")}</SegmentedControlItem>
                  </SegmentedControl>
                </Field>
                {draft.target === "header" && (
                  <Field>
                    <FieldLabel>{t("connections.headerName")}</FieldLabel>
                    <Input value={draft.header} onChange={(e) => set("header", e.currentTarget.value)} placeholder="X-Api-Key" spellCheck={false} />
                  </Field>
                )}
              </div>
            ))}
        </FieldSet>

        <FieldSet className="flex flex-col gap-2">
          <FieldLegend>{t("connections.where")}</FieldLegend>
          <ToggleRow label={t("connections.enabled")} checked={draft.enabled} onChange={(v) => set("enabled", v)} />
          <ToggleRow
            label={t("connections.everywhere")}
            description={t("connections.everywhereHint")}
            checked={draft.everywhere}
            onChange={(v) => set("everywhere", v)}
          />
          <ToggleRow
            label={t("connections.terminal")}
            description={t("connections.terminalHint")}
            checked={draft.terminal}
            onChange={(v) => set("terminal", v)}
          />
        </FieldSet>

        <section aria-labelledby="connection-tools" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <h3 id="connection-tools" className="text-sm font-medium">{t("connections.tools")}</h3>
            <Button onClick={() => void runTest()} disabled={blocked || test.isPending}>
              <PlayIcon aria-hidden className="size-4" /> {test.isPending ? t("connections.testing") : t("connections.test")}
            </Button>
          </div>
          {!tested && <p className="text-muted-fg text-sm">{t("connections.toolsHint")}</p>}
          {tested && !tested.ok && <p role="alert" className="text-failed text-sm break-words">{tested.error}</p>}
          {tested?.ok && tested.tools.length === 0 && <p className="text-muted-fg text-sm">{t("connections.noTools")}</p>}
          {tested?.ok && tested.tools.length > 0 && (
            <ul aria-label={t("connections.tools")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
              {tested.tools.map((tool) => {
                const all = tested.tools.map((x) => x.name);
                return (
                  <li key={tool.name} className="flex items-start gap-3 p-2 text-sm">
                    <div className="flex min-w-0 flex-1 flex-col">
                      <code className="font-mono text-xs break-all">{tool.name}</code>
                      {tool.description && <span className="text-muted-fg line-clamp-2 text-xs">{tool.description}</span>}
                    </div>
                    <CheckRow
                      label={t("connections.offer")}
                      name={tool.name}
                      checked={offered(tool.name)}
                      disabled={offered(tool.name) && all.filter(offered).length === 1}
                      onChange={(v) => toggleOffered(tool.name, v, all)}
                    />
                    <CheckRow
                      label={t("connections.readOnly")}
                      name={tool.name}
                      checked={readsOnly(tool.name, tool.read_only_hint)}
                      onChange={(v) => toggleRead(tool.name, v)}
                    />
                  </li>
                );
              })}
            </ul>
          )}
          <p className="text-muted-fg text-xs">{t("connections.readOnlyHint")}</p>
        </section>

        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("connections.cancel")}</DialogClose>
          <Button
            onClick={() => void submit()} disabled={blocked || save.isPending || draft.name.trim() === ""}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("connections.save")}
          </Button>
        </div>
      </DialogContent>
  );
}



function ToggleRow({ label, description, checked, onChange }: { label: string; description?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <Field>
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <FieldLabel>{label}</FieldLabel>
          {description && <FieldDescription>{description}</FieldDescription>}
        </div>
        <Switch checked={checked} onCheckedChange={onChange}>
          <SwitchThumb />
        </Switch>
      </div>
    </Field>
  );
}

function CheckRow({ label, name, checked, disabled, onChange }: { label: string; name: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className={cx("flex shrink-0 items-center gap-1.5 text-xs", !checked && "text-muted-fg")}>
      <Checkbox checked={checked} disabled={disabled} onCheckedChange={(v) => onChange(v === true)} aria-label={`${label}: ${name}`}>
        <CheckboxIndicator>
          <CheckIcon aria-hidden="true" />
        </CheckboxIndicator>
      </Checkbox>
      {label}
    </label>
  );
}
