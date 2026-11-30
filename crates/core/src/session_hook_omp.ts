import { spawn } from "node:child_process";
import type { ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";

export default function sessionHooks(api: ExtensionAPI): void {
  const events = {
    session_start: "start",
    before_agent_start: "prompt",
    agent_end: "stop",
    session_shutdown: "end",
  } as const;
  for (const [event, kind] of Object.entries(events) as [keyof typeof events, string][]) {
    api.on(event, async (_event: unknown, ctx: ExtensionContext) => {
      if (process.env.AV_TASK || ctx.agent?.kind === "sub") return;
      const id = ctx.sessionManager.getSessionId();
      if (!id) return;
      await new Promise<void>((resolve) => {
        const child = spawn(settings.av, ["--addr", settings.addr, "session-hook", "omp", kind, settings.db], {
          stdio: ["pipe", "ignore", "ignore"],
          timeout: 750,
        });
        child.once("error", () => resolve());
        child.once("close", () => resolve());
        child.stdin.on("error", () => {});
        child.stdin.end(JSON.stringify({ session_id: id, cwd: ctx.cwd }));
      });
    });
  }
}
