// Os avisos que o agent recebeu junto da mensagem (ADR 0105), nas palavras do app: o texto que o modelo leu fica no core.
import type { TurnNote } from "@/api";
import i18n from "@/lib/i18n";

const list = (items: string[]) => new Intl.ListFormat(i18n.resolvedLanguage, { style: "long", type: "conjunction" }).format(items);

export function turnNoteText(note: TurnNote): string {
  switch (note.kind) {
    case "pull_merged":
      return i18n.t("turnNotes.pull_merged", { repo: note.repo, number: note.number });
    case "branch_changed":
      return i18n.t("turnNotes.branch_changed", { from: note.from, to: note.to });
    case "shared_folder":
      return i18n.t("turnNotes.shared_folder", { count: note.tasks.length, tasks: list(note.tasks.map((task) => task.title)) });
    case "interrupted":
      return note.commands.length
        ? i18n.t("turnNotes.interruptedWith", { commands: list(note.commands) })
        : i18n.t("turnNotes.interrupted");
    case "command_ran":
      return i18n.t("turnNotes.command_ran", { count: note.commands.length, commands: list(note.commands.map((ran) => `/${ran.command}`)) });
    case "mcp_down":
      return i18n.t("turnNotes.mcp_down", { count: note.servers.length, servers: list(note.servers.map((server) => server.name)) });
  }
}
