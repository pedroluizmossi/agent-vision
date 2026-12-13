import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { FolderOpenIcon, GaugeIcon, PlusIcon, TimerIcon, TrashIcon } from "lucide-react";
import type { CacheTtl, ClaudeAccount, ClaudeAccounts, ClaudeAccountsSetting } from "@/api";
import { useClaudeAccounts, useSetClaudeAccounts, useSetClaudeCacheTtl, useSetClaudeStatusline } from "@/lib/daemon";
import { basename, relative } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import { canPickDirectory, pickDirectory } from "@/lib/projects";
import { defineControl } from "@/lib/control-actions";

const removeAction = defineControl("claudeAccountsSettings.remove", "claudeAccounts.remove");
const pickShortAction = defineControl("claudeAccountsSettings.pickShort", "claudeAccounts.pickShort");
const addAction = defineControl("claudeAccountsSettings.add", "claudeAccounts.add");
const saveAction = defineControl("claudeAccountsSettings.save", "claudeAccounts.save");
const installAction = defineControl("claudeAccountsSettings.install", "contextMenu.actions");


/** Nome da conta de uma pasta, como o daemon calcula (`~/.claude-work` → `claude-work`). */
export function accountName(path: string): string {
  const base = basename(path);
  return base.replace(/^\.+/, "") || path;
}

interface Row {
  path: string;
  label: string;
  primary: boolean;
  detected: boolean;
  /** `null`: pasta acrescentada agora, ainda não conferida pelo daemon. */
  hasSessions: boolean | null;
}

const rowsOf = (data: ClaudeAccounts): Row[] =>
  data.accounts.map((a) => ({ path: a.path, label: a.label ?? "", primary: a.primary, detected: a.detected, hasSessions: a.has_sessions }));

/**
 * Contas do Claude Code: cada uma é uma pasta de configuração (`CLAUDE_CONFIG_DIR`). O daemon acha
 * sozinho `~/.claude` e `~/.claude-*`; aqui dá para escolher outras pastas e dar apelidos. `compact` (o
 * assistente de configuração) deixa só os apelidos: sem o título, a escolha das pastas e o statusline.
 */
export function ClaudeAccountsSettings({ compact = false }: { compact?: boolean }) {
  const { t } = useTranslation();
  const saved = useClaudeAccounts();
  const save = useSetClaudeAccounts();
  const [automatic, setAutomatic] = useState(true);
  const [rows, setRows] = useState<Row[] | null>(null);
  const [newPath, setNewPath] = useState("");
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  useEffect(() => {
    if (saved.data && rows === null) {
      setRows(rowsOf(saved.data));
      setAutomatic(saved.data.automatic);
    }
  }, [saved.data, rows]);

  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("claudeAccounts.loadError")}</p>;
  if (!rows || !saved.data) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("claudeAccounts.loading")}</p>;

  const setting = (): ClaudeAccountsSetting => ({
    automatic,
    folders: rows.map((r) => ({ path: r.path, label: r.label.trim() || null })),
  });
  const dirty = JSON.stringify(setting()) !== JSON.stringify({
    automatic: saved.data.automatic,
    folders: saved.data.accounts.map((a) => ({ path: a.path, label: a.label?.trim() || null })),
  });
  const change = (next: Row[]) => {
    setRows(next);
    setStatus(null);
  };
  const add = (path: string) => {
    const clean = path.trim();
    if (!clean || rows.some((r) => r.path === clean)) return;
    change([...rows, { path: clean, label: "", primary: false, detected: false, hasSessions: null }]);
    setNewPath("");
  };
  const submit = async () => {
    setStatus(null);
    try {
      const next = await save.mutateAsync(setting());
      setRows(rowsOf(next));
      setAutomatic(next.automatic);
      setStatus({ kind: "ok", text: t("claudeAccounts.saved") });
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("claudeAccounts.error") });
    }
  };

  return (
    <section aria-labelledby={compact ? undefined : "claude-accounts-title"} aria-label={compact ? t("claudeAccounts.title") : undefined}
      className="flex flex-col gap-3">
      {!compact && (
        <div>
          <h3 id="claude-accounts-title" className="text-sm font-medium">{t("claudeAccounts.title")}</h3>
          <p className="text-muted-fg text-sm">{t("claudeAccounts.description")}</p>
        </div>
      )}

      {!compact && <Field>
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-1">
            <FieldLabel>{t("claudeAccounts.automatic")}</FieldLabel>
            <FieldDescription>{t("claudeAccounts.automaticHint")}</FieldDescription>
          </div>
          <Switch checked={automatic} onCheckedChange={(v) => { setAutomatic(v); setStatus(null); }}>
            <SwitchThumb />
          </Switch>
        </div>
      </Field>}

      <ul aria-label={t("claudeAccounts.list")} className="flex flex-col gap-2">
        {rows.map((row, index) => {
          const name = accountName(row.path);
          return (
            <li key={row.path} aria-label={name} className="border-line flex flex-col gap-2 rounded-md border p-3">
              <div className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
                <span className="font-mono font-medium">{name}</span>
                {row.primary && <span className="text-muted-fg text-xs">{t("claudeAccounts.primary")}</span>}
                {!row.primary && row.detected && <span className="text-muted-fg text-xs">{t("claudeAccounts.detected")}</span>}
                {row.hasSessions === false && <span className="text-cancelled text-xs">{t("claudeAccounts.noSessions")}</span>}
              </div>
              <p className="text-muted-fg font-mono text-xs break-all">{row.path}</p>
              <div className="flex flex-wrap items-end gap-2">
                {/* Sem Field: o rótulo visível é o mesmo em todas as linhas, o nome acessível diz de qual conta. */}
                <label className="flex min-w-40 flex-1 flex-col gap-1 text-sm">
                  <span className="font-medium">{t("claudeAccounts.label")}</span>
                  <Input value={row.label} maxLength={40} placeholder={t("claudeAccounts.labelPlaceholder")}
                    aria-label={t("claudeAccounts.labelOf", { name })}
                    onChange={(e) => change(rows.map((r, i) => (i === index ? { ...r, label: e.currentTarget.value } : r)))} />
                </label>
                {!automatic && !row.primary && (
                  <Button aria-label={t("claudeAccounts.remove", { name })} {...removeAction.button(() => change(rows.filter((_, i) => i !== index)))}>
                    <TrashIcon aria-hidden="true" /> {t("claudeAccounts.removeShort")}
                  </Button>
                )}
              </div>
              {/* Só para contas já salvas: o daemon escreve no settings.json da pasta conhecida. */}
              {(() => {
                const account = saved.data.accounts.find((a) => a.path === row.path);
                return account && !compact && (
                  <>
                    <StatuslineControl account={account} />
                    <CacheTtlControl account={account} />
                  </>
                );
              })()}
            </li>
          );
        })}
      </ul>

      {compact ? null : automatic ? (
        <p className="text-muted-fg text-sm">{t("claudeAccounts.automaticNote")}</p>
      ) : (
        <div className="flex flex-wrap items-end gap-2">
          <Field className="min-w-48 flex-1">
            <FieldLabel>{t("claudeAccounts.addFolder")}</FieldLabel>
            <Input value={newPath} placeholder="~/.claude-trabalho"
              onChange={(e) => setNewPath(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  add(newPath);
                }
              }} />
          </Field>
          {canPickDirectory() && (
            <Button {...pickShortAction.button(async () => {
              const picked = await pickDirectory(t("claudeAccounts.pick"));
              if (picked) add(picked);
            })}>
              <FolderOpenIcon aria-hidden="true" /> {t("claudeAccounts.pickShort")}
            </Button>
          )}
          <Button {...addAction.button(() => add(newPath), { disabled: !newPath.trim() })}>
            <PlusIcon aria-hidden="true" /> {t("claudeAccounts.add")}
          </Button>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button {...saveAction.button(() => void submit(), { disabled: save.isPending || !dirty })} className="bg-primary text-primary-fg border-primary">
          {t("claudeAccounts.save")}
        </Button>
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={status.kind === "error" ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            {status.text}
          </p>
        )}
      </div>
    </section>
  );
}

type TtlChoice = "default" | CacheTtl;

/**
 * Prazo do cache de prompt da conta (ADR 0028): o padrão do Claude Code (que o daemon não mexe), 5 minutos ou 1
 * hora. Vale a partir da mensagem seguinte de cada tarefa, que reabre a sessão viva.
 */
function CacheTtlControl({ account }: { account: ClaudeAccount }) {
  const { t } = useTranslation();
  const choose = useSetClaudeCacheTtl();
  const [error, setError] = useState<string | null>(null);
  const value: TtlChoice = account.cache_ttl ?? "default";
  const ttlName = (ttl: CacheTtl) => t(`claudeAccounts.cacheTtl.${ttl}`);
  const run = async (next: TtlChoice) => {
    if (next === value) return;
    setError(null);
    try {
      await choose.mutateAsync({ account: account.name, ttl: next === "default" ? null : next });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("claudeAccounts.cacheTtl.error"));
    }
  };
  return (
    <div className="border-line flex flex-col gap-1.5 border-t pt-2">
      <div className="flex flex-wrap items-center gap-2">
        <TimerIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 text-sm">{t("claudeAccounts.cacheTtl.label")}</span>
        <SegmentedControl
          aria-label={t("claudeAccounts.cacheTtl.labelOf", { name: account.name })}
          value={value}
          disabled={choose.isPending}
          onValueChange={(next) => next && void run(next as TtlChoice)}
          className="text-xs"
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="default">
            {t("claudeAccounts.cacheTtl.default", { ttl: ttlName(account.cache_ttl_default) })}
          </SegmentedControlItem>
          <SegmentedControlItem value="5m">{ttlName("5m")}</SegmentedControlItem>
          <SegmentedControlItem value="1h">{ttlName("1h")}</SegmentedControlItem>
        </SegmentedControl>
      </div>
      <p className="text-muted-fg text-xs">{t("claudeAccounts.cacheTtl.hint")}</p>
      {error && <p role="alert" className="text-failed text-xs">{error}</p>}
    </div>
  );
}

/**
 * Repasse dos limites do plano: o Claude Code entrega a porcentagem de uso só ao statusline, então o
 * app põe um script dele no statusline da conta (o que já existia continua aparecendo).
 */
function StatuslineControl({ account }: { account: ClaudeAccount }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const toggle = useSetClaudeStatusline();
  const [error, setError] = useState<string | null>(null);
  const installed = account.statusline === "installed";
  const run = async (on: boolean) => {
    setError(null);
    try {
      await toggle.mutateAsync({ account: account.name, on });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("claudeAccounts.statusline.error"));
    }
  };
  return (
    <div className="border-line flex flex-col gap-1.5 border-t pt-2">
      <div className="flex flex-wrap items-center gap-2">
        <GaugeIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 text-sm">
          {installed
            ? account.limits_at
              ? t("claudeAccounts.statusline.on", { when: relative(account.limits_at, now) })
              : t("claudeAccounts.statusline.waiting")
            : t("claudeAccounts.statusline.off")}
        </span>
        <Button {...installAction.button(() => void run(!installed), { disabled: toggle.isPending })}
          aria-label={t(installed ? "claudeAccounts.statusline.removeOf" : "claudeAccounts.statusline.installOf", { name: account.name })}>
          {t(installed ? "claudeAccounts.statusline.remove" : "claudeAccounts.statusline.install")}
        </Button>
      </div>
      {!installed && (
        <p className="text-muted-fg text-xs">
          {t(account.statusline === "other" ? "claudeAccounts.statusline.hintOther" : "claudeAccounts.statusline.hintNone")}
        </p>
      )}
      {error && <p role="alert" className="text-failed text-xs">{error}</p>}
    </div>
  );
}
