import { VaultSecretField } from "./VaultSecretField";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type PluginAction } from "@/api";
import { PluginDiagnostics } from "./PluginDiagnostics";
import { PLUGINS_KEY, invalidatePluginSurfaces } from "@/lib/plugins";
import { useProjects } from "@/lib/daemon";

type Policy = Record<string, unknown>;
const numbers = ["interval_secs", "cpu_secs", "address_space_mib", "file_mib"] as const;
// Os mínimos que o daemon aceita (`Extensions::validate`, `Limits::validate`).
const MIN: Record<(typeof numbers)[number], number> = { interval_secs: 60, cpu_secs: 1, address_space_mib: 32, file_mib: 1 };
const fields = ["credentials", "http", "projects", "actions"] as const;
// Os campos que são listas; os outros são objetos.
const lists: readonly string[] = ["http", "actions"];
const flags = ["live_events", "only_listed_projects", "tools_without_preset", "before_submit", "before_merge"] as const;
const pretty = (value: unknown) => JSON.stringify(value, null, 2);
const key = (id: string) => [...PLUGINS_KEY, id, "extensions"];

/** O que muda num plugin que já vem com o app: o resto existe para abrir o sandbox, que ele não tem. */
const embeddedFlags = ["only_listed_projects", "tools_without_preset"] as const;

export function PluginExtensions({ id, embedded = false, suggestions = [] }: { id: string; embedded?: boolean; suggestions?: PluginAction[] }) {
  const { t } = useTranslation();
  const query = useQuery({ queryKey: key(id), queryFn: () => api.pluginExtensions(id), retry: false, gcTime: 0 });
  if (query.isError) return <p role="alert">{query.error.message}</p>;
  if (!query.data) return <p role="status">{t("plugins.loading")}</p>;
  return <Editor key={id} id={id} embedded={embedded} suggestions={suggestions} initial={query.data} />;
}

function draft(policy: Policy): Record<string, string | boolean> {
  const limits = (policy.limits ?? {}) as Policy;
  const hooks = (policy.hooks ?? []) as string[];
  return {
    ...Object.fromEntries(fields.map((k) => [k, pretty(policy[k] ?? (lists.includes(k) ? [] : {}))])),
    ...Object.fromEntries(numbers.map((k) => [k, String((k === "interval_secs" ? policy[k] : limits[k]) ?? "")])),
    ...Object.fromEntries(flags.map((k) => [k, hooks.includes(k) || policy[k] === true])),
    cron: String(policy.cron ?? ""),
    hosts: ((limits.https_hosts ?? []) as string[]).join("\n"),
  };
}

function Editor({ id, embedded, initial, suggestions }: { id: string; embedded: boolean; initial: Policy; suggestions: PluginAction[] }) {
  const { t } = useTranslation();
  const projects = useProjects();
  const client = useQueryClient();
  const [values, setValues] = useState(() => draft(initial));
  const [binding, setBinding] = useState<string | null>(null);
  const [secret, setSecret] = useState("");
  function addCredential() {
    if (!binding || !secret) return;
    try {
      const credentials = JSON.parse(String(values.credentials));
      if (!credentials || typeof credentials !== "object" || Array.isArray(credentials)) throw new Error();
      change("credentials", pretty({ ...credentials, [binding]: { from: "vault", name: secret } }));
      setSecret("");
      setBinding(null);
    } catch {
      setInvalid(true);
    }
  }
  const [review, setReview] = useState<Policy>();
  const [invalid, setInvalid] = useState(false);
  const save = useMutation({
    mutationFn: (policy: Policy) => api.setPluginExtensions(id, policy),
    onSuccess: (policy) => {
      client.setQueryData(key(id), policy);
      void client.invalidateQueries({ queryKey: PLUGINS_KEY, exact: true });
      invalidatePluginSurfaces(client, id);
      setValues(draft(policy));
      setReview(undefined);
    },
  });
  function change(name: string, value: string | boolean) {
    setValues((old) => ({ ...old, [name]: value }));
    setInvalid(false);
    save.reset();
  }
  function preview() {
    try {
      const policy: Policy = {};
      for (const name of embedded ? ["projects"] as const : fields) {
        const data: unknown = JSON.parse(String(values[name]));
        if (!data || typeof data !== "object" || Array.isArray(data) !== lists.includes(name)) throw new Error();
        policy[name] = data;
      }
      if (embedded) {
        setReview({ ...policy, ...Object.fromEntries(embeddedFlags.map((name) => [name, values[name]])) });
        return;
      }
      const limits: Policy = { https_hosts: String(values.hosts).split("\n").map((h) => h.trim().toLowerCase()).filter(Boolean) };
      for (const name of numbers) {
        if (!values[name]) continue;
        const value = Number(values[name]);
        if (!Number.isSafeInteger(value) || value <= 0) throw new Error();
        (name === "interval_secs" ? policy : limits)[name] = value;
      }
      if (String(values.cron).trim()) policy.cron = String(values.cron).trim();
      setReview({ ...policy, limits, tools_without_preset: values.tools_without_preset, hooks: flags.slice(3).filter((name) => values[name]),
        live_events: values.live_events, only_listed_projects: values.only_listed_projects });
    } catch {
      setInvalid(true);
    }
  }
  return (
    <div className="border-line space-y-3 border-t pt-3 text-sm">
      {!embedded && <p className="text-muted-fg">{t("plugins.policyHint")}</p>}
      {review ? (
        <>
          <pre className="bg-muted max-h-72 overflow-auto rounded-md p-3 text-xs">{pretty(review)}</pre>
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => { setReview(undefined); save.reset(); }} disabled={save.isPending}>{t("plugins.back")}</Button>
            <Button className="bg-primary text-primary-fg" onClick={() => save.mutate(review)} disabled={save.isPending}>{t("plugins.apply")}</Button>
          </div>
        </>
      ) : (
        <>
          <PluginDiagnostics id={id} />
          {(embedded ? embeddedFlags : flags).map((name) => (
            <label className="flex items-center justify-between gap-2" key={name}>
              {t(`plugins.${name}`)}
              <Switch checked={!!values[name]} onCheckedChange={(checked) => change(name, checked)}><SwitchThumb /></Switch>
            </label>
          ))}
          {!embedded && <label className="grid gap-1">{t("plugins.cron")}
            <Input value={String(values.cron)} maxLength={128} placeholder="0 9 * * *"
              onChange={(e) => change("cron", e.currentTarget.value)} />
          </label>}
          {!embedded && <div className="grid grid-cols-2 gap-2">
            {numbers.map((name) => (
              <label key={name} className="grid gap-1">{t(`plugins.${name}`)}
                <Input type="number" min={MIN[name]} max={name === "interval_secs" ? 604800 : undefined} value={String(values[name])} onChange={(e) => change(name, e.currentTarget.value)} />
              </label>
            ))}
          </div>}
          {(embedded ? ["projects"] as const : ["hosts", ...fields] as const).map((name) => (
            <div key={name}>
              <label className="grid gap-1">{t(`plugins.${name}`)}
                <Textarea rows={3} className="font-mono text-xs" value={String(values[name])} onChange={(e) => change(name, e.currentTarget.value)} />
              </label>
              {name === "credentials" && (binding === null
                ? <Button onClick={() => setBinding("")}>{t("vault.addBinding")}</Button>
                : <div className="border-line grid gap-2 rounded-md border p-2">
                    <p className="text-muted-fg">{t("vault.pluginHint")}</p>
                    <Input aria-label={t("vault.bindingName")} placeholder={t("vault.bindingName")} value={binding} onChange={(e) => setBinding(e.currentTarget.value)} />
                    <VaultSecretField open value={secret} onChange={setSecret} />
                    <Button disabled={!secret || !/^[a-zA-Z0-9_]{1,64}$/.test(binding)} onClick={addCredential}>{t("vault.addBinding")}</Button>
                  </div>)}
              {name === "actions" && !!suggestions.length && <Button onClick={() => change("actions", pretty(suggestions))}>
                {t("plugins.useSuggestions")}
              </Button>}
              {name === "projects" && <div className="text-muted-fg mt-1 text-xs">
                {t("plugins.projectHelp")}
                {projects.data?.map((p) => <p key={p.id}>{p.name} · <code>{p.id}</code></p>)}
              </div>}
            </div>
          ))}
          {invalid && <p role="alert">{t("plugins.invalidPolicy")}</p>}
          <div className="flex flex-wrap gap-2">
            <Button onClick={preview}>{t("plugins.reviewPolicy")}</Button>
            {/* Revogar é um passo do formulário: mostra a política vazia para revisar antes de aplicar. */}
            <Button onClick={() => setReview({})}>{t("plugins.revoke")}</Button>
          </div>
          {save.isSuccess && <p role="status">{t("plugins.configSaved")}</p>}
        </>
      )}
      {save.isError && <p role="alert" className="text-failed">{save.error.message}</p>}
    </div>
  );
}
