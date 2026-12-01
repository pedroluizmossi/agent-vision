import { BookOpenIcon, BugIcon, CircleDotIcon, CrownIcon, FlaskConicalIcon, OctagonAlertIcon, SquareCheckIcon, TrophyIcon } from "lucide-react";
import { cx } from "@/lib/cx";

// O tipo é texto da fonte e cada processo tem os seus: o que nada reconhece fica com o ícone neutro.
const ICONS = [
  [/bug|defect|defeito/i, BugIcon, "bug"],
  [/epic|épico/i, CrownIcon, "epic"],
  [/feature|funcionalidade/i, TrophyIcon, "feature"],
  [/story|requirement|backlog|história|requisito/i, BookOpenIcon, "story"],
  [/test|teste/i, FlaskConicalIcon, "test"],
  [/impediment|risk/i, OctagonAlertIcon, "impediment"],
  [/task|tarefa/i, SquareCheckIcon, "task"],
] as const;

/** Ícone do tipo do item, na cor dele (`--kind-*`); o nome aparece no tooltip (quem lê a tela o recebe no número do item). */
export function WorkItemKind({ kind, className }: { kind: string | null; className?: string }) {
  const [, Icon, color] = ICONS.find(([pattern]) => kind && pattern.test(kind)) ?? [null, CircleDotIcon, undefined];
  return (
    <span title={kind ?? undefined} data-kind={color} className={cx("text-kind inline-flex shrink-0", className)}>
      <Icon aria-hidden className="size-4" />
    </span>
  );
}
