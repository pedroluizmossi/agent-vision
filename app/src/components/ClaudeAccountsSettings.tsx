import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { FolderOpenIcon, PlusIcon, TrashIcon } from "lucide-react";
import type { CacheTtl, ClaudeAccount, ClaudeAccounts, ClaudeAccountsSetting } from "@/api";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { cx } from "@/lib/cx";
import { useClaudeAccounts, useSetClaudeAccounts, useSetClaudeCacheTtl, useSetClaudeStatusline } from "@/lib/daemon";
import { basename, relative } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import { canPickDirectory, pickDirectory } from "@/lib/projects";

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

/** O que salvar o formulário gravaria, em texto, para comparar. */
const formOf = (automatic: boolean, rows: Pick<Row, "path" | "label">[]) =>
  JSON.stringify({ automatic, folders: rows.map((r) => ({ path: r.path, label: r.label.trim() || null })) });
const savedForm = (data: ClaudeAccounts) => formOf(data.automatic, rowsOf(data));

/**
 * Contas do Claude Code: cada uma é uma pasta de configuração (`CLAUDE_CONFIG_DIR`). O daemon acha
 * sozinho `~/.claude` e `~/.claude-*`; aqui dá para escolher outras pastas e dar apelidos. `compact` (o
 * assistente de configuração) deixa só os apelidos: sem o título, a escolha das pastas e o statusline. `children` são as linhas que abrem o grupo (a conta das tarefas novas).
 * Acrescentar e tirar pastas editam o formulário, que só vale ao salvar; o statusline e o prazo do cache são
 * controles da conta, com o erro ao lado: nenhum deles passa pelo catálogo de ações.
 */
export function ClaudeAccountsSettings({ compact = false, children }: { compact?: boolean; children?: ReactNode }) {
  const { t } = useTranslation();
  const saved = useClaudeAccounts();
  const save = useSetClaudeAccounts();
  const [automatic, setAutomatic] = useState(true);
  const [rows, setRows] = useState<Row[] | null>(null);
  const [newPath, setNewPath] = useState("");
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const seen = useRef<ClaudeAccounts>(undefined);
  useEffect(() => {
    const data = saved.data;
    if (!data || data === seen.current) return;
    const before = seen.current;
    seen.current = data;
    // Uma releitura atualiza o formulário (o que abriu do cache pode ser antigo), menos com edição por salvar.
    if (before && rows && formOf(automatic, rows) !== savedForm(before)) return;
    setRows(rowsOf(data));
    setAutomatic(data.automatic);
  }, [saved.data, rows, automatic]);

  const group = (content: ReactNode) => (
    <SettingsGroup id="claudeAccounts" title={t("settings.agents.accounts")} description={t("claudeAccounts.description")}>
      {children}
      {content}
    </SettingsGroup>
  );
  if (saved.isError || !rows || !saved.data) {
    const text = saved.isError
      ? <p role="alert" className={cx("text-failed text-xs", !compact && "px-3 py-3")}>{t("claudeAccounts.loadError")}</p>
      : <p role="status" className={cx("av-shimmer text-muted-fg text-xs", !compact && "px-3 py-3")}>{t("claudeAccounts.loading")}</p>;
    return compact ? text : group(text);
  }

  const setting = (): ClaudeAccountsSetting => ({
    automatic,
    folders: rows.map((r) => ({ path: r.path, label: r.label.trim() || null })),
  });
  const dirty = formOf(automatic, rows) !== savedForm(saved.data);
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

  const list = (
    <ul aria-label={t("claudeAccounts.list")} className={cx("border-line divide-line flex flex-col divide-y", compact && "rounded-lg border")}>
      {rows.map((row, index) => {
        const name = accountName(row.path);
        // Só para contas já salvas: o daemon escreve no settings.json da pasta conhecida.
        const account = compact ? undefined : saved.data.accounts.find((a) => a.path === row.path);
        return (
          <li key={row.path} aria-label={name} className="flex flex-col py-1.5">
            <SettingLine className="py-1.5" hint={<span className="font-mono break-all">{row.path}</span>} label={
              <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                <span className="font-mono">{name}</span>
                {row.primary && <span className="text-muted-fg text-xs font-normal">{t("claudeAccounts.primary")}</span>}
                {!row.primary && row.detected && <span className="text-muted-fg text-xs font-normal">{t("claudeAccounts.detected")}</span>}
                {row.hasSessions === false && <span className="text-cancelled text-xs font-normal">{t("claudeAccounts.noSessions")}</span>}
              </span>
            }>
              {/* O rótulo visível é o mesmo em todas as linhas; o nome acessível diz de qual conta. */}
              <label className="text-muted-fg flex items-center gap-2 text-xs">
                <span>{t("claudeAccounts.label")}</span>
                <Input value={row.label} maxLength={40} placeholder={t("claudeAccounts.labelPlaceholder")} className="text-fg w-48 max-w-full"
                  aria-label={t("claudeAccounts.labelOf", { name })}
                  onChange={(e) => change(rows.map((r, i) => (i === index ? { ...r, label: e.currentTarget.value } : r)))} />
              </label>
              {!automatic && !row.primary && (
                <Button aria-label={t("claudeAccounts.remove", { name })} onClick={() => change(rows.filter((_, i) => i !== index))}>
                  <TrashIcon aria-hidden="true" /> {t("claudeAccounts.removeShort")}
                </Button>
              )}
            </SettingLine>
            {account && <StatuslineControl account={account} />}
            {account && <CacheTtlControl account={account} />}
          </li>
        );
      })}
    </ul>
  );
  const footer = (dirty || save.isPending || status) && (
    <div className={cx("flex flex-wrap items-center gap-2", !compact && "px-3 py-3")}>
      {(dirty || save.isPending) && (
        <Button onClick={() => void submit()} disabled={save.isPending} className="bg-primary text-primary-fg border-primary">
          {t("claudeAccounts.save")}
        </Button>
      )}
      {status && (
        <p role={status.kind === "error" ? "alert" : "status"} className={cx("text-xs", status.kind === "error" ? "text-failed" : "text-muted-fg")}>
          {status.text}
        </p>
      )}
    </div>
  );
  if (compact) return <section aria-label={t("claudeAccounts.title")} className="flex flex-col gap-3">{list}{footer}</section>;

  return group(<>
    <SettingLine inline label={t("claudeAccounts.automatic")} hint={t("claudeAccounts.automaticHint")} help={t("claudeAccounts.automaticHelp")}>
      <Switch aria-label={t("claudeAccounts.automatic")} checked={automatic} onCheckedChange={(v) => { setAutomatic(v); setStatus(null); }}>
        <SwitchThumb />
      </Switch>
    </SettingLine>
    {list}
    {!automatic && (
      <div className="flex flex-wrap items-end gap-2 px-3 py-3">
        <Field className="min-w-48 flex-1">
          <FieldLabel>{t("claudeAccounts.addFolder")}</FieldLabel>
          <Input value={newPath} placeholder="~/.claude-work"
            onChange={(e) => setNewPath(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                add(newPath);
              }
            }} />
        </Field>
        {canPickDirectory() && (
          <Button onClick={async () => {
            const picked = await pickDirectory(t("claudeAccounts.pick"));
            if (picked) add(picked);
          }}>
            <FolderOpenIcon aria-hidden="true" /> {t("claudeAccounts.pickShort")}
          </Button>
        )}
        <Button onClick={() => add(newPath)} disabled={!newPath.trim()}>
          <PlusIcon aria-hidden="true" /> {t("claudeAccounts.add")}
        </Button>
      </div>
    )}
    {footer}
  </>);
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
    <SettingLine className="py-1.5" label={t("claudeAccounts.cacheTtl.label")} hint={t("claudeAccounts.cacheTtl.hint")} help={t("claudeAccounts.cacheTtl.help")}
      detail={error && <p role="alert" className="text-failed text-xs">{error}</p>}>
      <SegmentedControl
        aria-label={t("claudeAccounts.cacheTtl.labelOf", { name: account.name })}
        value={value}
        disabled={choose.isPending}
        onValueChange={(next) => next && void run(next as TtlChoice)}
        className="text-xs"
      >
        <SegmentedControlIndicator />
        <SegmentedControlItem value="default" aria-label={t("claudeAccounts.cacheTtl.default", { ttl: ttlName(account.cache_ttl_default) })}>
          {t("claudeAccounts.cacheTtl.defaultShort", { ttl: ttlName(account.cache_ttl_default) })}
        </SegmentedControlItem>
        <SegmentedControlItem value="5m">{ttlName("5m")}</SegmentedControlItem>
        <SegmentedControlItem value="1h">{ttlName("1h")}</SegmentedControlItem>
      </SegmentedControl>
    </SettingLine>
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
    <SettingLine className="py-1.5"
      label={installed
        ? account.limits_at
          ? t("claudeAccounts.statusline.on", { when: relative(account.limits_at, now) })
          : t("claudeAccounts.statusline.waiting")
        : t("claudeAccounts.statusline.off")}
      hint={!installed && t(account.statusline === "other" ? "claudeAccounts.statusline.hintOther" : "claudeAccounts.statusline.hintNone")}
      help={installed ? undefined : t("claudeAccounts.statusline.help")}
      detail={error && <p role="alert" className="text-failed text-xs">{error}</p>}>
      <Button onClick={() => void run(!installed)} disabled={toggle.isPending}
        aria-label={t(installed ? "claudeAccounts.statusline.removeOf" : "claudeAccounts.statusline.installOf", { name: account.name })}>
        {t(installed ? "claudeAccounts.statusline.remove" : "claudeAccounts.statusline.install")}
      </Button>
    </SettingLine>
  );
}
