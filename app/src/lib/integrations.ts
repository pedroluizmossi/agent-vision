import type { BacklogLevel, IntegrationSettings } from "@/api";

type AzureFields = Pick<IntegrationSettings["azure_devops"], "organization" | "project" | "team"> & {
  backlog?: BacklogLevel;
};

/** Nome do nível na URL do board (`Stories`, `Backlog items`...) para a categoria de work item. */
const LEVELS: Record<string, BacklogLevel> = {
  stories: "requirements",
  "user stories": "requirements",
  "backlog items": "requirements",
  "product backlog items": "requirements",
  requirements: "requirements",
  issues: "requirements",
  features: "features",
  epics: "epics",
};

// Trechos de URL que vêm depois do projeto e antes do time.
const AREAS = new Set(["_boards", "_backlogs", "_sprints"]);
const VIEWS = new Set(["board", "backlog", "taskboard", "capacity", "t"]);

const decode = (segment: string) => {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
};

/**
 * Organização, projeto, time e nível de uma URL do Azure Boards, como
 * `https://dev.azure.com/org/Projeto/_boards/board/t/Time/Stories`. `null` se não for do Azure DevOps.
 */
export function parseBoardUrl(text: string): AzureFields | null {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return null;
  }
  if (url.protocol !== "https:") return null;
  const parts = url.pathname.split("/").filter(Boolean).map(decode);
  const host = url.hostname.toLowerCase();
  let organization: string;
  if (host === "dev.azure.com") {
    const org = parts.shift();
    if (!org) return null;
    organization = `https://dev.azure.com/${org}`;
  } else if (host.endsWith(".visualstudio.com")) {
    organization = `https://${host}`;
    if (parts[0]?.toLowerCase() === "defaultcollection") parts.shift();
  } else {
    return null;
  }
  const project = parts.shift();
  if (!project || project.startsWith("_")) return { organization, project: "", team: "" };

  let team = "";
  let backlog: BacklogLevel | undefined;
  if (parts[0] && AREAS.has(parts[0])) {
    const rest = parts.slice(1);
    while (rest[0] && VIEWS.has(rest[0])) rest.shift();
    team = rest[0] ?? "";
    backlog = rest[1] ? LEVELS[rest[1].toLowerCase()] : undefined;
  }
  return { organization, project, team, ...(backlog && { backlog }) };
}
