// O serviço que o agent propôs pelo `service_propose` (ADR 0032) ou cadastrou pelo `service_add` (ADR 0082), à vista na conversa de uma tarefa ou
// de uma sessão local. No rascunho nada foi salvo: o botão abre o diálogo de serviço preenchido, e quem salva é o usuário.
import { createContext, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckIcon, ServerIcon } from "lucide-react";
import { useProjects, useTask } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import type { Service, ServiceInput } from "@/api";
import type { ServiceProposal as Proposal } from "@/lib/service-proposal";
import { selectService, useServices } from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";
import { ServiceDialog } from "./ServiceDialog";

const same = (a: string, b: string) => a.toLocaleLowerCase() === b.toLocaleLowerCase();

/**
 * O que o agent propôs já está no cadastro. Das variáveis vale só o nome, porque o valor é do usuário (ou do cofre); o
 * que a proposta não traz não conta, para um campo que o usuário acrescentou não reabrir a revisão.
 */
const applied = (draft: ServiceInput, current: Service) =>
  current.command === draft.command && current.cwd === draft.cwd
  && (!draft.env_file || current.env_file === draft.env_file)
  && (!draft.health_url || current.health_url === draft.health_url)
  && (!draft.prepare || current.prepare?.command === draft.prepare.command)
  && Object.keys(draft.env).every((key) => key in current.env || key in (current.vault_env ?? {}));

/** A pasta da conversa sem tarefa (a sessão local), para o cartão achar o projeto. */
export const ProposalFolder = createContext<string | null>(null);

function Code({ label, children }: { label?: string; children: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      {label && <span className="text-muted-fg text-xs">{label}</span>}
      <code className="bg-bg border-line block overflow-x-auto rounded-md border px-2 py-1 font-mono text-xs whitespace-pre">{children}</code>
    </div>
  );
}

/** O projeto é o que o rascunho nomeia (ADR 0082); sem ele, vem da pasta da tarefa ou, numa sessão local, da pasta da sessão (`cwd`). */
export function ServiceProposal({ proposal, taskId, cwd }: { proposal: Proposal; taskId?: string; cwd?: string | null }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const task = useTask(taskId ?? "").data;
  const projects = useProjects().data ?? [];
  const folder = task?.cwd ?? cwd ?? null;
  const other = proposal.project;
  const project = other ? projects.find((p) => p.id === other.id) : folder ? projectOf(folder, projects) : undefined;
  const services = (useServices().data ?? []).filter((s) => s.project_id === project?.id);
  const { service: draft, envKept, notes } = proposal;
  const current = services.find((s) => same(s.name, draft.name));
  const saved = current && applied(draft, current);
  const { prepare } = draft;
  const env = Object.entries(draft.env);
  // Os valores que ficam vêm do cadastro: sem eles, salvar a mudança apagaria as variáveis.
  const keptEnv = Object.fromEntries(Object.entries(current?.env ?? {}).filter(([name]) => envKept.includes(name)));
  const meta = [
    draft.cwd && t("serviceProposal.cwd", { cwd: draft.cwd }),
    project?.name,
    draft.env_file && t("serviceProposal.envFile", { file: draft.env_file }),
    draft.health_url && t("serviceProposal.health", { url: draft.health_url }),
  ].filter(Boolean).join(" · ");

  return (
    <section
      aria-label={t("serviceProposal.label", { name: draft.name })}
      className="border-line bg-muted/40 my-1 flex flex-col gap-2 rounded-lg border px-3 py-2 text-sm"
    >
      <div className="flex min-w-0 items-center gap-2">
        <ServerIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <span className="min-w-0 flex-1 truncate font-medium">
          {t(proposal.created ? "serviceProposal.titleCreated" : current ? "serviceProposal.titleChange" : "serviceProposal.title", { name: draft.name })}
        </span>
        {saved && (
          <span className="text-completed flex shrink-0 items-center gap-1 text-xs">
            <CheckIcon aria-hidden className="size-3.5" />
            {t("serviceProposal.saved")}
          </span>
        )}
      </div>
      {/* Tudo o que vai rodar fica à vista: o serviço que o agent cadastrou não passa pelo diálogo. */}
      {prepare?.command && (
        <Code label={prepare.cwd ? t("serviceProposal.prepareIn", { cwd: prepare.cwd }) : t("serviceProposal.prepare")}>{prepare.command}</Code>
      )}
      <Code label={prepare?.command ? t("serviceProposal.command") : undefined}>{draft.command}</Code>
      {env.length > 0 && <Code label={t("serviceProposal.env")}>{env.map(([name, value]) => `${name}=${value}`).join("\n")}</Code>}
      {envKept.length > 0 && <p className="text-muted-fg text-xs">{t("serviceProposal.envKept", { names: envKept.join(", ") })}</p>}
      {meta && <p className="text-muted-fg text-xs">{meta}</p>}
      {notes && <p className="text-muted-fg text-xs">{notes}</p>}
      <div className="flex flex-wrap gap-2">
        {/* O cadastrado pela conversa e editado depois continua dando para abrir. */}
        {current && (saved || proposal.created) ? (
          <Button
            className="h-7 px-2 text-xs"
            onClick={() => {
              selectService(current.id);
              toolWindows.show("services", { focus: true });
            }}
          >
            {t("serviceProposal.open")}
          </Button>
        ) : proposal.created ? null : (
          <Button className="h-7 px-2 text-xs" onClick={() => setOpen(true)} disabled={!project}>
            {t(current ? "serviceProposal.reviewChange" : "serviceProposal.review")}
          </Button>
        )}
        {!project && (task || cwd) && <span className="text-muted-fg self-center text-xs">{other ? t("serviceProposal.projectGone", { name: other.name }) : t("serviceProposal.noProject")}</span>}
      </div>
      {open && project && (
        <ServiceDialog
          open
          onOpenChange={setOpen}
          service={current ? { ...current, ...draft, env: { ...keptEnv, ...draft.env } } : null}
          initial={current ? null : draft}
          projects={projects}
          projectId={project.id}
        />
      )}
    </section>
  );
}
