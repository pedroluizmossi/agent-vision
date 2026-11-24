import { cx } from "@/lib/cx";

// Pula o cabeçalho do git (`diff --git`, `index`, `---`, `+++`): o caminho já está no título.
export function FilePatch({ text }: { text: string }) {
  const lines = text.split("\n");
  const start = Math.max(0, lines.findIndex((line) => line.startsWith("@@")));
  if (lines.at(-1) === "") lines.pop();
  return (
    <pre className="overflow-x-auto py-2 font-mono text-xs leading-5">
      {lines.slice(start).map((line, i) => (
        <span
          // As linhas de um patch não têm identidade além da posição.
          key={i}
          className={cx(
            "block min-w-max px-3",
            line.startsWith("+") && "bg-completed/15",
            line.startsWith("-") && "bg-failed/15",
            line.startsWith("@@") && "text-muted-fg",
          )}
        >
          {line || " "}
        </span>
      ))}
    </pre>
  );
}
