import { useState } from "react";
import { useTranslation } from "react-i18next";
import { GitBranch, GitMerge, RotateCcw, Trash2 } from "lucide-react";
import { CodeReference } from "./Inspector";
import "./architecture.css";

export default function Worktree() {
  const { t } = useTranslation();
  const [changed, setChanged] = useState(false);
  const [result, setResult] = useState<"review" | "conflict" | "merged" | "discarded">("review");
  const open = result === "review" || result === "conflict";
  const value = result === "merged" ? 30 : changed ? 15 : 10;
  return (
    <section className="av-architecture arch-git" aria-label={t("arch.git.title")}>
      <div className="arch-bar">
        <strong>{t("arch.git.title")}</strong>
        <button className="arch-link" onClick={() => { setChanged(false); setResult("review"); }}>
          <RotateCcw aria-hidden size={14} />{t("arch.reset")}
        </button>
      </div>
      <div className="arch-lab-body">
        <div className="arch-branches">
          <div>
            <strong><GitBranch aria-hidden size={15} />main</strong>
            <code>config.ts</code>
            <pre>timeout = {value}</pre>
          </div>
          <div>
            <strong><GitBranch aria-hidden size={15} />av/7d42c3ab</strong>
            {open ? <>
              <code>config.ts</code>
              <pre className="text-failed">− timeout = 10</pre>
              <pre className="text-completed">+ timeout = 30</pre>
            </> : <span>{t("arch.git.removed")}</span>}
          </div>
        </div>
        <label>
          <input type="checkbox" checked={changed} disabled={!open} onChange={(e) => {
            setChanged(e.target.checked);
            setResult("review");
          }} />
          {t("arch.git.change")}
        </label>
        <div className="arch-options">
          <button disabled={!open} onClick={() => setResult(changed ? "conflict" : "merged")}>
            <GitMerge aria-hidden size={15} />{t("arch.git.merge")}
          </button>
          <button disabled={!open} onClick={() => setResult("discarded")}>
            <Trash2 aria-hidden size={15} />{t("arch.git.discard")}
          </button>
        </div>
        <p aria-live="polite"><code>{open ? "review" : "completed"}</code> · {t("arch.git." + result)}</p>
        <CodeReference source="crates/core/src/git.rs" />
      </div>
    </section>
  );
}
