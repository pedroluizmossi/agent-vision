import { useQuery } from "@tanstack/react-query";
import { api, type PlannedWorkKind } from "@/api";

export const WORK_KINDS = ["epic", "feature", "task"] as const;

export const PARENT_KIND: Record<PlannedWorkKind, PlannedWorkKind | null> = {
  epic: null,
  feature: "epic",
  task: "feature",
};

export const plannedWorkKey = (projectId: string) => ["planned-work", projectId] as const;

export function usePlannedWork(projectId: string, enabled: boolean) {
  return useQuery({
    queryKey: plannedWorkKey(projectId),
    queryFn: ({ signal }) => api.plannedWork(projectId, signal),
    enabled,
    refetchOnMount: "always",
    refetchInterval: 5_000,
  });
}

export interface DelegatePlannedWork {
  kind: "planned-work";
  projectId: string;
  id: string;
  title: string;
  prompt: string;
}

export function isDelegatePlannedWork(value: unknown): value is DelegatePlannedWork {
  return typeof value === "object" && value !== null &&
    "kind" in value && value.kind === "planned-work" &&
    "projectId" in value && typeof value.projectId === "string" &&
    "id" in value && typeof value.id === "string" &&
    "title" in value && typeof value.title === "string" &&
    "prompt" in value && typeof value.prompt === "string";
}
