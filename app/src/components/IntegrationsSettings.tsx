import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { CircleDotIcon, ClipboardListIcon, PlugZapIcon } from "lucide-react";
import {
  api,
  type BacklogLevel,
  type CliStatus,
  type BuiltinProvider,
  type IntegrationSettings,
} from "@/api";
import { INTEGRATION_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { parseBoardUrl } from "@/lib/integrations";
import { defineControl } from "@/lib/control-actions";

const testNamedAction = defineControl("integrationsSettings.testNamed", "integrations.testNamed");


const BACKLOG_LEVELS: BacklogLevel[] = ["all", "requirements", "features", "epics"];

type TestState = { status: "testing" } | { status: "ok"; message: string } | { status: "error"; message: string };

// Edita um rascunho; quem grava no daemon é o Salvar do painel (`components/settings/panels.tsx`).
export function IntegrationsSettings({
  value,
  clis,
  onChange,
}: {
  value: IntegrationSettings;
  clis: CliStatus[];
  onChange: (next: IntegrationSettings) => void;
}) {
  const { t } = useTranslation();
  const [boardUrl, setBoardUrl] = useState("");
  const [tests, setTests] = useState<Partial<Record<BuiltinProvider, TestState>>>({});
  const github = value.github;
  const azure = value.azure_devops;
  const setGithub = (patch: Partial<IntegrationSettings["github"]>) =>
    onChange({ ...value, github: { ...github, ...patch } });
  const setAzure = (patch: Partial<IntegrationSettings["azure_devops"]>) =>
    onChange({ ...value, azure_devops: { ...azure, ...patch } });
  const cli = (provider: BuiltinProvider) => clis.find((c) => c.provider === provider);

  const test = async (provider: BuiltinProvider) => {
    setTests((current) => ({ ...current, [provider]: { status: "testing" } }));
    try {
      const result = await api.testIntegration(provider, value);
      const message = result.account
        ? t("integrations.connectedAs", { account: result.account })
        : t("integrations.itemsFound", { count: result.items ?? 0 });
      setTests((current) => ({ ...current, [provider]: { status: "ok", message } }));
    } catch (e) {
      const message = e instanceof Error ? e.message : t("integrations.testFailed");
      setTests((current) => ({ ...current, [provider]: { status: "error", message } }));
    }
  };

  return (
    <>
      <p className="text-muted-fg text-sm">{t("integrations.description")}</p>

      <Section
        provider="github"
        title="GitHub"
        icon={<CircleDotIcon aria-hidden className="size-4" />}
        cli={cli("github")}
        test={tests.github}
        onTest={() => void test("github")}
        testDisabled={!github.enabled}
      >
        <Toggle
          label={t("integrations.github.enabled")}
          description={t("integrations.github.enabledHint")}
          checked={github.enabled}
          onChange={(enabled) => setGithub({ enabled })}
        />
        <Toggle
          label={t("integrations.assignedToMe")}
          description={t("integrations.github.assignedHint")}
          checked={github.assigned_to_me}
          disabled={!github.enabled}
          onChange={(assigned_to_me) => setGithub({ assigned_to_me })}
        />
      </Section>

      <Section
        provider="azure_devops"
        title="Azure DevOps"
        icon={<ClipboardListIcon aria-hidden className="size-4" />}
        cli={cli("azure_devops")}
        test={tests.azure_devops}
        onTest={() => void test("azure_devops")}
        testDisabled={!azure.enabled || !azure.organization.trim() || !azure.project.trim()}
      >
        <Toggle
          label={t("integrations.azure.enabled")}
          description={t("integrations.azure.enabledHint")}
          checked={azure.enabled}
          onChange={(enabled) => setAzure({ enabled })}
        />
        <Field>
          <FieldLabel>{t("integrations.azure.boardUrl")}</FieldLabel>
          <Input
            value={boardUrl}
            disabled={!azure.enabled}
            onValueChange={(text) => {
              setBoardUrl(text);
              const parsed = parseBoardUrl(text);
              if (parsed) setAzure(parsed);
            }}
            placeholder="https://dev.azure.com/org/Projeto/_boards/board/t/Time/Stories"
            spellCheck={false}
            className="font-mono text-xs"
          />
          <FieldDescription>{t("integrations.azure.boardUrlHint")}</FieldDescription>
        </Field>
        <div className="grid gap-3 sm:grid-cols-2">
          <TextField
            label={t("integrations.azure.organization")}
            value={azure.organization}
            disabled={!azure.enabled}
            placeholder="https://dev.azure.com/org"
            onChange={(organization) => setAzure({ organization })}
          />
          <TextField
            label={t("integrations.azure.project")}
            value={azure.project}
            disabled={!azure.enabled}
            onChange={(project) => setAzure({ project })}
          />
          <TextField
            label={t("integrations.azure.team")}
            value={azure.team}
            disabled={!azure.enabled}
            placeholder={t("integrations.azure.teamPlaceholder")}
            onChange={(team) => setAzure({ team, current_sprint: team.trim() ? azure.current_sprint : false })}
          />
          <Field>
            <FieldLabel>{t("integrations.azure.backlog")}</FieldLabel>
            <Select
              value={azure.backlog}
              disabled={!azure.enabled}
              onValueChange={(level) => {
                const backlog = BACKLOG_LEVELS.find((l) => l === level);
                if (backlog) setAzure({ backlog });
              }}
              items={BACKLOG_LEVELS.map((level) => ({ value: level, label: t(`integrations.backlog.${level}`) }))}
            >
              <SelectTrigger className="w-full justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {BACKLOG_LEVELS.map((level) => (
                  <SelectItem key={level} value={level}>{t(`integrations.backlog.${level}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>
        </div>
        <Toggle
          label={t("integrations.assignedToMe")}
          description={t("integrations.azure.assignedHint")}
          checked={azure.assigned_to_me}
          disabled={!azure.enabled}
          onChange={(assigned_to_me) => setAzure({ assigned_to_me })}
        />
        <Toggle
          label={t("integrations.azure.currentSprint")}
          description={t(azure.team.trim() ? "integrations.azure.currentSprintHint" : "integrations.azure.currentSprintNeedsTeam")}
          checked={azure.current_sprint}
          disabled={!azure.enabled || !azure.team.trim()}
          onChange={(current_sprint) => setAzure({ current_sprint })}
        />
      </Section>
      <p className="text-muted-fg text-sm">{t("integrations.pluginSources")}</p>
    </>
  );
}

function Section({
  provider,
  title,
  icon,
  cli,
  test,
  onTest,
  testDisabled,
  children,
}: {
  provider: BuiltinProvider;
  title: string;
  icon: React.ReactNode;
  cli: CliStatus | undefined;
  test: TestState | undefined;
  onTest: () => void;
  testDisabled: boolean;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  const id = `settings-integration-${provider}`;
  return (
    <section aria-labelledby={id} className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <h3 id={id} data-brand={INTEGRATION_BRAND[provider]} className="flex items-center gap-2 text-sm font-semibold">
        <span className="text-brand">{icon}</span>
        {title}
      </h3>
      {children}
      <div className="border-line flex flex-wrap items-center gap-x-3 gap-y-2 border-t pt-3 text-xs">
        {cli?.path ? (
          <code className="text-muted-fg min-w-0 truncate font-mono" title={cli.path}>{cli.path}</code>
        ) : (
          <span className="text-failed">{t("integrations.cliMissing", { binary: cli?.binary ?? "" })}</span>
        )}
        <Button
          {...testNamedAction.button(onTest, { disabled: testDisabled || !cli?.path || test?.status === "testing" })}
          aria-label={t("integrations.testNamed", { name: title })}
          className="ms-auto text-xs"
        >
          <PlugZapIcon aria-hidden className="size-3.5" />
          <span>{t(test?.status === "testing" ? "integrations.testing" : "integrations.test")}</span>
        </Button>
        {test && test.status !== "testing" && (
          <p
            role="status"
            className={cx("w-full break-words", test.status === "ok" ? "text-completed" : "text-failed")}
          >
            {test.message}
          </p>
        )}
      </div>
    </section>
  );
}

function Toggle({
  label,
  description,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  description: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <Field>
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <FieldLabel>{label}</FieldLabel>
          <FieldDescription>{description}</FieldDescription>
        </div>
        <Switch checked={checked} onCheckedChange={onChange} disabled={disabled}>
          <SwitchThumb />
        </Switch>
      </div>
    </Field>
  );
}

function TextField({
  label,
  value,
  disabled,
  placeholder,
  onChange,
}: {
  label: string;
  value: string;
  disabled: boolean;
  placeholder?: string;
  onChange: (value: string) => void;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Input value={value} disabled={disabled} placeholder={placeholder} onValueChange={onChange} spellCheck={false} />
    </Field>
  );
}
