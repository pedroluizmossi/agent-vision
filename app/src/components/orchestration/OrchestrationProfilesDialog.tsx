import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import {
  BotIcon,
  CopyIcon,
  PencilIcon,
  PlusIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import type { OrchestrationProfile, OrchestrationProfileInput, OrchestrationStage, StageFailure, StageGate } from "@/api";
import { useBots, usePresets } from "@/lib/daemon";
import {
  useDeleteOrchestrationProfile,
  useOrchestrationProfiles,
  useSaveOrchestrationProfile,
} from "@/lib/orchestration";

type DraftStage = {
  id: string;
  label: string;
  kindType: "bot" | "preset";
  targetId: string;
  prompt: string;
  gate: StageGate;
  on_failure: StageFailure;
};

type FormState = {
  id?: string;
  name: string;
  description: string;
  isolated: boolean;
  max_parallel: number;
  retries: number;
  corrections: number;
  reviewAgent: boolean;
  reviewHuman: boolean;
  onFinish: DraftStage[];
};

function toForm(profile: OrchestrationProfile, duplicate = false): FormState {
  return {
    id: duplicate ? undefined : profile.id,
    name: duplicate ? `${profile.name} (cópia)` : profile.name,
    description: profile.description,
    isolated: profile.isolated,
    max_parallel: profile.max_parallel,
    retries: profile.retries,
    corrections: profile.corrections,
    reviewAgent: profile.per_task.some((s) => s.kind.type === "review"),
    reviewHuman: profile.per_task.some((s) => s.kind.type === "human_review"),
    onFinish: profile.on_finish.flatMap<DraftStage>((s) => {
      if (s.kind.type === "bot") {
        return [{
          id: s.id,
          label: s.label,
          kindType: "bot" as const,
          targetId: s.kind.bot_id,
          prompt: s.kind.prompt ?? "",
          gate: s.gate,
          on_failure: s.on_failure,
        }];
      }
      if (s.kind.type === "preset") {
        return [{
          id: s.id,
          label: s.label,
          kindType: "preset" as const,
          targetId: s.kind.preset_id,
          prompt: s.kind.prompt,
          gate: s.gate,
          on_failure: s.on_failure,
        }];
      }
      return [];
    }),
  };
}

function emptyForm(): FormState {
  return {
    name: "",
    description: "",
    isolated: true,
    max_parallel: 4,
    retries: 1,
    corrections: 1,
    reviewAgent: false,
    reviewHuman: false,
    onFinish: [],
  };
}

export function OrchestrationProfilesDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [form, setForm] = useState<FormState | null>(null);
  const profiles = useOrchestrationProfiles(open).data ?? [];
  const bots = useBots().data ?? [];
  const presets = usePresets().data ?? [];
  const save = useSaveOrchestrationProfile();
  const remove = useDeleteOrchestrationProfile();

  const addStage = () => {
    const firstBot = bots[0];
    const firstPreset = presets[0];
    const kindType: "bot" | "preset" = firstBot ? "bot" : "preset";
    const targetId = firstBot?.id ?? firstPreset?.id ?? "";
    const n = (form?.onFinish.length ?? 0) + 1;
    setForm((cur) =>
      cur
        ? {
            ...cur,
            onFinish: [
              ...cur.onFinish,
              {
                id: `finish-${n}`,
                label: firstBot ? firstBot.name : t("orch.profiles.newStage"),
                kindType,
                targetId,
                prompt: "Abra um PR para `{plan.title}` na branch `{plan.branch}` com as evidências:\n{plan.evidence}",
                gate: "ask",
                on_failure: "block",
              },
            ],
          }
        : cur,
    );
  };

  const submit = () => {
    if (!form) return;
    const per_task: OrchestrationStage[] = [
      { id: "implement", label: "Implementar", kind: { type: "implement" }, gate: "auto", on_failure: "retry" },
      ...(form.reviewAgent
        ? [{ id: "review", label: "Revisor técnico", kind: { type: "review" as const }, gate: "auto" as const, on_failure: "block" as const }]
        : []),
      ...(form.reviewHuman
        ? [{ id: "human_review", label: "Revisão humana", kind: { type: "human_review" as const }, gate: "ask" as const, on_failure: "block" as const }]
        : []),
      { id: "integrate", label: "Integrar", kind: { type: "integrate" }, gate: "auto", on_failure: "block" },
    ];
    const on_finish: OrchestrationStage[] = [];
    for (const st of form.onFinish) {
      if (!st.targetId) {
        toast.error(t("orch.profiles.selectTarget"));
        return;
      }
      on_finish.push({
        id: st.id,
        label: st.label,
        kind:
          st.kindType === "bot"
            ? { type: "bot", bot_id: st.targetId, prompt: st.prompt.trim() || null }
            : { type: "preset", preset_id: st.targetId, prompt: st.prompt.trim() },
        gate: st.gate,
        on_failure: st.on_failure,
      });
    }
    const payload: OrchestrationProfileInput = {
      id: form.id ?? null,
      name: form.name,
      description: form.description,
      isolated: form.isolated,
      max_parallel: form.max_parallel,
      retries: form.retries,
      corrections: form.corrections,
      per_task,
      on_finish,
    };
    save.mutate(payload, {
      onSuccess: () => {
        toast.success(t("orch.profiles.saved"));
        setForm(null);
      },
      onError: (err) => toast.error(err.message),
    });
  };

  return (
    <Dialog open={open} onOpenChange={(next) => { setOpen(next); if (!next) setForm(null); }}>
      <DialogTrigger render={<Button type="button" />}>
        <SlidersHorizontalIcon aria-hidden className="size-3.5" />
        <span>{t("orch.profiles.button")}</span>
      </DialogTrigger>
      <DialogContent className="max-h-[85dvh] max-w-2xl overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle>{t("orch.profiles.title")}</DialogTitle>
          <DialogDescription>{t("orch.profiles.subtitle")}</DialogDescription>
        </div>

        {!form ? (
          <div className="space-y-3 pt-2">
            <div className="flex justify-end">
              <Button type="button" onClick={() => setForm(emptyForm())} className="bg-primary text-primary-fg border-primary">
                <PlusIcon aria-hidden className="size-3.5" />
                {t("orch.profiles.new")}
              </Button>
            </div>
            <ul className="space-y-2">
              {profiles.map((profile) => (
                <li key={profile.id} className="border-line bg-surface flex flex-col gap-2 rounded-xl border p-3 text-xs">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="flex items-center gap-2">
                        <strong className="text-fg text-sm font-semibold">{profile.name}</strong>
                        {profile.builtin && (
                          <span className="bg-muted text-muted-fg rounded-pill px-1.5 py-0.5 text-[10px]">
                            {t("orch.profiles.builtin")}
                          </span>
                        )}
                      </div>
                      {profile.description && <p className="text-muted-fg">{profile.description}</p>}
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <Button type="button" onClick={() => setForm(toForm(profile, true))} className="h-7 px-2 text-xs">
                        <CopyIcon aria-hidden className="size-3" />
                        {t("orch.profiles.duplicate")}
                      </Button>
                      {!profile.builtin && (
                        <>
                          <Button type="button" onClick={() => setForm(toForm(profile, false))} className="h-7 px-2 text-xs">
                            <PencilIcon aria-hidden className="size-3" />
                          </Button>
                          <Button
                            type="button"
                            disabled={remove.isPending}
                            onClick={() =>
                              remove.mutate(profile.id, {
                                onError: (err) => toast.error(err.message),
                              })
                            }
                            className="text-failed h-7 px-2 text-xs"
                          >
                            <Trash2Icon aria-hidden className="size-3" />
                          </Button>
                        </>
                      )}
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                    {profile.per_task.map((st) => (
                      <span key={st.id} className="bg-muted/60 border-line text-fg rounded-md border px-2 py-0.5">
                        {st.label}
                      </span>
                    ))}
                    {profile.on_finish.map((st) => (
                      <span key={st.id} className="bg-primary/12 border-primary/30 text-primary inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-medium">
                        {st.kind.type === "bot" ? <BotIcon aria-hidden className="size-3" /> : <SparklesIcon aria-hidden className="size-3" />}
                        {st.label}
                      </span>
                    ))}
                  </div>
                </li>
              ))}
            </ul>
          </div>
        ) : (
          <div className="space-y-4 pt-2 text-xs">
            <div className="grid gap-3 sm:grid-cols-2">
              <Field>
                <FieldLabel>{t("orch.profiles.name")}</FieldLabel>
                <Input value={form.name} onValueChange={(name) => setForm({ ...form, name })} placeholder="Ex.: Rápido + Abrir PR" />
              </Field>
              <Field>
                <FieldLabel>{t("orch.profiles.parallel")}</FieldLabel>
                <Input
                  type="number"
                  min={1}
                  max={16}
                  value={String(form.max_parallel)}
                  onValueChange={(v) => setForm({ ...form, max_parallel: Math.max(1, Math.min(16, Number(v) || 1)) })}
                />
              </Field>
            </div>
            <Field>
              <FieldLabel>{t("orch.profiles.description")}</FieldLabel>
              <Input value={form.description} onValueChange={(description) => setForm({ ...form, description })} />
            </Field>

            <div className="border-line bg-muted/20 grid gap-2.5 rounded-xl border p-3 sm:grid-cols-3">
              <label className="flex items-center justify-between gap-2">
                <span>{t("assistant.plan.isolated")}</span>
                <Switch checked={form.isolated} onCheckedChange={(isolated) => setForm({ ...form, isolated })}>
                  <SwitchThumb />
                </Switch>
              </label>
              <label className="flex items-center justify-between gap-2">
                <span>{t("orch.profiles.reviewAgent")}</span>
                <Switch checked={form.reviewAgent} onCheckedChange={(reviewAgent) => setForm({ ...form, reviewAgent })}>
                  <SwitchThumb />
                </Switch>
              </label>
              <label className="flex items-center justify-between gap-2">
                <span>{t("orch.profiles.reviewHuman")}</span>
                <Switch checked={form.reviewHuman} onCheckedChange={(reviewHuman) => setForm({ ...form, reviewHuman })}>
                  <SwitchThumb />
                </Switch>
              </label>
            </div>

            <div className="space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <h4 className="text-fg font-semibold">{t("orch.profiles.onFinish")}</h4>
                  <p className="text-muted-fg text-[11px]">{t("orch.profiles.onFinishHint")}</p>
                </div>
                <Button type="button" onClick={addStage} disabled={!bots.length && !presets.length}>
                  <PlusIcon aria-hidden className="size-3.5" />
                  {t("orch.profiles.addStage")}
                </Button>
              </div>

              {form.onFinish.map((st, idx) => (
                <div key={idx} className="border-line bg-surface space-y-2.5 rounded-xl border p-3">
                  <div className="flex items-center justify-between gap-2">
                    <Input
                      className="min-w-0 flex-1"
                      value={st.label}
                      onValueChange={(label) =>
                        setForm({
                          ...form,
                          onFinish: form.onFinish.map((item, i) => (i === idx ? { ...item, label } : item)),
                        })
                      }
                      placeholder={t("orch.profiles.stageLabel")}
                    />
                    <Button
                      type="button"
                      onClick={() => setForm({ ...form, onFinish: form.onFinish.filter((_, i) => i !== idx) })}
                      className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none"
                    >
                      <XIcon aria-hidden className="size-3.5" />
                    </Button>
                  </div>

                  <div className="grid gap-2 sm:grid-cols-3">
                    <Select
                      value={st.kindType}
                      items={[
                        { value: "bot", label: "Bot" },
                        { value: "preset", label: "Preset" },
                      ]}
                      onValueChange={(v) => {
                        if (v !== "bot" && v !== "preset") return;
                        const nextTarget = v === "bot" ? (bots[0]?.id ?? "") : (presets[0]?.id ?? "");
                        setForm({
                          ...form,
                          onFinish: form.onFinish.map((item, i) =>
                            i === idx ? { ...item, kindType: v, targetId: nextTarget } : item,
                          ),
                        });
                      }}
                    >
                      <SelectTrigger><SelectValue /></SelectTrigger>
                      <SelectContent>
                        <SelectItem value="bot">Bot</SelectItem>
                        <SelectItem value="preset">Preset</SelectItem>
                      </SelectContent>
                    </Select>

                    <Select
                      value={st.targetId}
                      items={
                        st.kindType === "bot"
                          ? bots.map((b) => ({ value: b.id, label: b.name }))
                          : presets.map((p) => ({ value: p.id, label: p.name }))
                      }
                      onValueChange={(targetId) =>
                        targetId &&
                        setForm({
                          ...form,
                          onFinish: form.onFinish.map((item, i) => (i === idx ? { ...item, targetId } : item)),
                        })
                      }
                    >
                      <SelectTrigger><SelectValue placeholder={t("orch.profiles.selectTarget")} /></SelectTrigger>
                      <SelectContent>
                        {st.kindType === "bot"
                          ? bots.map((b) => <SelectItem key={b.id} value={b.id}>{b.name}</SelectItem>)
                          : presets.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}
                      </SelectContent>
                    </Select>

                    <Select
                      value={st.gate}
                      items={[
                        { value: "ask", label: t("orch.profiles.gate.ask") },
                        { value: "auto", label: t("orch.profiles.gate.auto") },
                      ]}
                      onValueChange={(gate) =>
                        (gate === "ask" || gate === "auto") &&
                        setForm({
                          ...form,
                          onFinish: form.onFinish.map((item, i) => (i === idx ? { ...item, gate } : item)),
                        })
                      }
                    >
                      <SelectTrigger><SelectValue /></SelectTrigger>
                      <SelectContent>
                        <SelectItem value="ask">{t("orch.profiles.gate.ask")}</SelectItem>
                        <SelectItem value="auto">{t("orch.profiles.gate.auto")}</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>

                  <Textarea
                    rows={2}
                    value={st.prompt}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        onFinish: form.onFinish.map((item, i) => (i === idx ? { ...item, prompt: e.target.value } : item)),
                      })
                    }
                    placeholder="{plan.title} · {plan.branch} · {plan.items} · {plan.evidence}"
                  />
                </div>
              ))}
            </div>

            <div className="flex justify-end gap-2 border-t border-line pt-3">
              <Button type="button" onClick={() => setForm(null)}>{t("plan.back")}</Button>
              <Button type="button" disabled={save.isPending || !form.name.trim()} onClick={submit} className="bg-primary text-primary-fg border-primary">
                {t("orch.profiles.save")}
              </Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
