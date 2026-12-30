import type { ServiceAction } from "./services";
import type { Bot, Service } from "@/api";
import type { SessionTarget } from "@/lib/actions/sessions";
import type { ProjectTarget } from "@/lib/actions/projects";
import type { TaskTarget } from "@/lib/actions/tasks";
import type { ScheduleTarget } from "@/lib/actions/schedules";
import type { PlannedTarget } from "@/lib/actions/planned";
import type { WorkItemTarget } from "@/lib/actions/work-items";
import type { LinkTarget } from "@/lib/actions/links";
import type { ConnectionTarget } from "@/lib/actions/connections";
import type { SkillTarget } from "@/lib/actions/skills";
import type { OfficialPluginTarget, PluginTarget } from "@/lib/actions/plugins";
import type { PackageTarget } from "@/lib/actions/packages";
import type { ApiTokenTarget } from "@/lib/actions/api-tokens";
import type { PresetTarget, TemplateTarget } from "@/lib/actions/presets";
import type { CliLinkTarget } from "@/lib/actions/cli-links";
import type { JobTarget } from "@/lib/actions/jobs";

export type Open = { open: () => void };
type Copy = { copy: (text: string) => void };

export type ActionTarget =
  // Só dado: as ações do domínio (`lib/actions/`) e o host dele fazem o resto.
  | ProjectTarget
  | SessionTarget
  | TaskTarget
  | ScheduleTarget
  | PlannedTarget
  | WorkItemTarget
  | LinkTarget
  | ConnectionTarget
  | SkillTarget
  | PluginTarget
  | OfficialPluginTarget
  | PackageTarget
  | ApiTokenTarget
  | PresetTarget
  | TemplateTarget
  | CliLinkTarget
  | JobTarget
  | ({ kind: "file"; path: string; scope: { kind: "task" | "project"; id: string }; view?: () => void; diff?: () => void; ask?: () => void; reference?: () => void; close?: () => void; closeOthers?: () => void; closeRight?: () => void } & Open & Copy)
  | ({ kind: "code"; text: string; cwd?: string } & Copy)
  // Um trecho selecionado da conversa. Os opcionais só existem quando valem para ela, para o trecho ou para o bloco sob o ponteiro.
  | ({ kind: "selection"; text: string; cwd: string; quote?: (text: string) => void; aside?: () => void; chat: () => void; file?: () => void; run?: () => void } & Copy)
  | ({ kind: "message"; text: string; cwd: string; chat?: () => void; quote?: (text: string) => void } & Copy)
  | { kind: "service"; id: string; prepare?: boolean; service?: Service;
      source?: { service: Service; busy: boolean; perform: (action: ServiceAction) => void } }
  | { kind: "bot"; id: string; bot?: Bot }
  | {
      kind: "tab";
      terminal: boolean;
      close: () => void;
      closeOthers?: () => void;
      closeRight?: () => void;
      duplicate?: () => void;
      restart?: () => void;
      copyPath?: () => void;
      maximize: () => void;
      maximized: boolean;
    }
  | ({
      kind: "image";
      src: string;
      filename: string;
      path?: string;
      url?: string;
    } & Open & Copy);

export function isTarget<K extends "bot" | "service">(value: unknown, kind: K): value is Extract<ActionTarget, { kind: K }> {
  return !!value && typeof value === "object" && "kind" in value && value.kind === kind
    && "id" in value && typeof value.id === "string" && value.id.length > 0;
}
