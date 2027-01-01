import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { useActionCatalog, type ActionCategory, type ActionDef } from "@/lib/actions";
import { bindingsFor, chordOf, findConflicts, formatBinding, isApple, isModified, keysOf, wheelChordOf, type Chord, type Keymap } from "@/lib/keymap";
import { BindingList } from "./ActionKeys";

const CATEGORIES: ActionCategory[] = ["go", "view", "window", "tasks", "services", "terminal", "help", "board"];
const SECOND_KEY_WAIT = 1000;

/**
 * Configurações → Atalhos: o atalho de cada ação do catálogo, com gravação pela tecla pressionada,
 * restaurar o padrão, tirar o atalho e aviso de conflito. Só mexe no rascunho das configurações.
 */
export function KeymapSettings({ value, onChange }: { value: Keymap; onChange: (keymap: Keymap) => void }) {
  const { t } = useTranslation();
  const catalog = useActionCatalog();
  const [filter, setFilter] = useState("");
  const conflicts = useMemo(() => {
    const out = new Map<string, Set<string>>();
    for (const [a, b] of findConflicts(bindingsFor(catalog, value))) {
      out.set(a.action, (out.get(a.action) ?? new Set()).add(b.action));
      out.set(b.action, (out.get(b.action) ?? new Set()).add(a.action));
    }
    return out;
  }, [catalog, value]);
  const title = (id: string) => {
    const def = catalog.find((d) => d.id === id);
    return def ? def.label ?? t(def.description ?? def.title) : id;
  };
  // A tecla se procura como aparece na lista ("Ctrl+F", "ctrl f"), e não só como é guardada ("mod+f").
  const query = filter.trim().toLocaleLowerCase();
  const typedKeys = query.replace(/[\s+]+/g, " ").trim();
  const apple = isApple();
  const visible = catalog.filter((def) => !query || title(def.id).toLocaleLowerCase().includes(query) ||
    keysOf(def, value).some((k) => k.includes(query)
      || (typedKeys !== "" && formatBinding(k, apple).join(" ").replace(/\+/g, " ").toLocaleLowerCase().includes(typedKeys))));

  return (
    <div className="flex flex-col gap-4">
      <Field>
        <FieldLabel>{t("keymap.filter")}</FieldLabel>
        <Input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t("keymap.filterPlaceholder")} />
      </Field>
      {CATEGORIES.map((category) => {
        const defs = visible.filter((def) => def.category === category);
        if (defs.length === 0) return null;
        return (
          <section key={category} aria-label={t(`keymap.category.${category}`)} className="flex flex-col gap-1">
            <h3 className="text-sm font-semibold">{t(`keymap.category.${category}`)}</h3>
            <ul className="divide-line flex flex-col divide-y">
              {defs.map((def) => (
                <KeymapRow
                  key={def.id}
                  def={def}
                  label={title(def.id)}
                  keymap={value}
                  conflicts={[...(conflicts.get(def.id) ?? [])].map(title)}
                  onChange={onChange}
                />
              ))}
            </ul>
          </section>
        );
      })}
      {Object.keys(value).length > 0 && (
        <div>
          <Button onClick={() => onChange({})}>{t("keymap.resetAll")}</Button>
        </div>
      )}
    </div>
  );
}

function KeymapRow({ def, label, keymap, conflicts, onChange }: {
  def: ActionDef;
  label: string;
  keymap: Keymap;
  conflicts: string[];
  onChange: (keymap: Keymap) => void;
}) {
  const { t } = useTranslation();
  const keys = keysOf(def, keymap);
  const changed = Object.hasOwn(keymap, def.id);
  const [recording, setRecording] = useState(false);
  const chords = useRef<Chord[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);

  const set = (next: string[] | null) => {
    const { [def.id]: _, ...rest } = keymap;
    onChange(next === null ? rest : { ...rest, [def.id]: next });
  };
  const commit = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    if (chords.current.length > 0) set([chords.current.join(" ")]);
    chords.current = [];
    setRecording(false);
  };
  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!recording) return;
    const chord = chordOf(event.nativeEvent);
    if (!chord) return;
    event.preventDefault();
    event.stopPropagation();
    // Esc desiste, mesmo depois da primeira tecla de uma sequência.
    if (chord === "escape") {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
      chords.current = [];
      setRecording(false);
      return;
    }
    if (chord === "tab" || chord === "shift+tab") return;
    chords.current = [...chords.current, chord];
    // Com modificador é um acorde só; teclas soltas podem formar uma sequência de duas (`g h`).
    if (isModified(chord) || chords.current.length >= 2) commit();
    else {
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(commit, SECOND_KEY_WAIT);
    }
  };

  const latestCommit = useRef(commit);
  latestCommit.current = commit;
  // Gravando, a rodinha com um modificador também vale, nas ações que a aceitam. O `onWheel` do React não impede a rolagem.
  useEffect(() => {
    if (!recording || !def.wheel) return;
    const onWheel = (event: WheelEvent) => {
      const chord = wheelChordOf(event);
      if (!chord) return;
      event.preventDefault();
      event.stopPropagation();
      chords.current = [chord];
      latestCommit.current();
    };
    window.addEventListener("wheel", onWheel, { passive: false, capture: true });
    return () => window.removeEventListener("wheel", onWheel, { capture: true });
  }, [recording, def.wheel]);

  return (
    <li className="flex flex-wrap items-center gap-2 py-2">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm">{label}</span>
        {conflicts.length > 0 && (
          <span role="status" className="text-failed text-xs">{t("keymap.conflict", { actions: conflicts.join(", ") })}</span>
        )}
      </div>
      {keys.length > 0 ? <BindingList bindings={keys} /> : <span className="text-muted-fg text-xs">{t("keymap.none")}</span>}
      <Button
        ref={button}
        data-keys-recorder=""
        aria-pressed={recording}
        aria-label={recording ? t("keymap.recordingLabel", { action: label }) : t("keymap.record", { action: label })}
        onClick={() => {
          chords.current = [];
          setRecording(!recording);
        }}
        onKeyDown={onKeyDown}
        onBlur={() => recording && commit()}
        className="h-auto px-2 py-1 text-xs"
      >
        {recording ? t(def.wheel ? "keymap.recordingWheel" : "keymap.recording") : t("keymap.change")}
      </Button>
      {keys.length > 0 && (
        <Button aria-label={t("keymap.remove", { action: label })} onClick={() => set([])} className="h-auto px-2 py-1 text-xs">
          {t("keymap.removeShort")}
        </Button>
      )}
      {changed && (
        <Button aria-label={t("keymap.reset", { action: label })} onClick={() => set(null)} className="h-auto px-2 py-1 text-xs">
          {t("keymap.resetShort")}
        </Button>
      )}
    </li>
  );
}
