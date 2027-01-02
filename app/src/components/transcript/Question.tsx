// A pergunta do agent que a mensagem responde, como citação no balão.

import type { PartOf } from "@/lib/message";

export const Question = ({ answer }: { answer?: PartOf<"answer"> }) => answer?.question
  ? <blockquote className="border-primary text-muted-fg mb-1.5 border-s-2 ps-2 text-xs wrap-anywhere">{answer.question}</blockquote>
  : null;
