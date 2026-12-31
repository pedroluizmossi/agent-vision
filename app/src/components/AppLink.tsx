import type { ReactNode } from "react";
import { useNavigate } from "@tanstack/react-router";
import { ArrowUpRightIcon, BookOpenIcon } from "lucide-react";
import { PlainButton } from "@/components/PlainButton";
import { runAction } from "@/lib/actions";
import { appLink } from "@/lib/app-links";
import { validateRootSearch } from "@/router-search";

/** A tag `av-app` do Markdown (`Content.tsx`): leva a uma tela ou à documentação. O endereço vem do texto do agent. */
export function AppLink(props: Record<string, unknown>) {
  const navigate = useNavigate();
  const link = typeof props.to === "string" ? appLink(props.to) : null;
  const children = props.children as ReactNode;
  if (!link) return <>{children}</>;
  const open = () => {
    if (link.kind === "doc") runAction("help.docs", link.target, "button");
    else if (link.kind === "screen") void navigate({ to: link.to, search: (s) => validateRootSearch(s) });
    else if (link.kind === "task") void navigate({ to: "/tasks/$taskId", params: { taskId: link.id } });
    else void navigate({ to: "/projects/$projectId", params: { projectId: link.id } });
  };
  const Icon = link.kind === "doc" ? BookOpenIcon : ArrowUpRightIcon;
  return (
    <PlainButton onClick={open}
      className="border-line bg-muted/50 hover:bg-muted text-fg inline-flex max-w-full items-center gap-1 rounded-md border px-1.5 py-0.5 align-baseline text-[0.92em] font-medium">
      <Icon aria-hidden className="text-primary size-3.5 shrink-0" />
      <span className="min-w-0 truncate">{children}</span>
    </PlainButton>
  );
}
