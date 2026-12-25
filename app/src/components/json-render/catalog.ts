import { defineCatalog } from "@json-render/core";
import { schema } from "@json-render/react/schema";
import { z } from "zod";

// O que o agent pode montar na conversa. Só dados: nada de URL, script ou comando, e HTML só num arquivo mostrado pelo
// `Preview`, isolado do app. Componente novo entra também em
// `docs/referencia/paineis.md`, de onde o agent aprende o catálogo (há um teste).
const tone = z.enum(["neutral", "info", "success", "warning", "danger"]);
const text = z.string().max(2000);

export const catalog = defineCatalog(schema, {
  components: {
    Stack: {
      props: z.object({ direction: z.enum(["vertical", "horizontal"]).nullish() }),
      slots: ["default"],
      description: "Agrupa filhos em coluna ou em linha.",
    },
    Grid: {
      props: z.object({ columns: z.number().int().min(1).max(4) }),
      slots: ["default"],
      description: "Grade de 1 a 4 colunas iguais; vira menos colunas em tela estreita.",
    },
    Card: {
      props: z.object({ title: text.nullish(), description: text.nullish(), tone: tone.nullish() }),
      slots: ["default"],
      description: "Cartão com título. Pode ficar dentro de uma Grid.",
    },
    Text: { props: z.object({ text, muted: z.boolean().nullish() }), description: "Parágrafo de texto simples." },
    Badge: { props: z.object({ label: text, tone: tone.nullish() }), description: "Etiqueta curta de estado." },
    Metric: {
      props: z.object({ label: text, value: z.union([z.string(), z.number()]), detail: text.nullish(), tone: tone.nullish() }),
      description: "Um número em destaque com rótulo.",
    },
    Table: {
      props: z.object({ columns: z.array(text).min(1).max(12), rows: z.array(z.array(z.union([z.string(), z.number()]))).max(100) }),
      description: "Tabela. Cada linha tem uma célula por coluna.",
    },
    BarChart: {
      props: z.object({ label: text, points: z.array(z.object({ label: text, value: z.number().min(0) })).min(1).max(50) }),
      description: "Barras horizontais com valores não negativos.",
    },
    Progress: { props: z.object({ label: text, value: z.number(), max: z.number().positive() }), description: "Barra de progresso." },
    TaskCard: {
      props: z.object({ id: z.string() }),
      description: "Uma tarefa do agent-vision pelo id completo (UUID). O app mostra título e estado atuais.",
    },
    Input: {
      props: z.object({ label: text, value: z.string().nullish(), placeholder: text.nullish(), multiline: z.boolean().nullish() }),
      description: "Campo de texto. Ligue value com $bindState.",
    },
    Select: {
      props: z.object({ label: text, value: z.string().nullish(), options: z.array(z.object({ value: z.string(), label: text })).min(1).max(32) }),
      description: "Escolha de uma opção. Ligue value com $bindState.",
    },
    Checkbox: {
      props: z.object({ label: text, checked: z.boolean().nullish() }),
      description: "Caixa de marcar. Ligue checked com $bindState.",
    },
    LineChart: {
      props: z.object({
        label: text, file: z.string(), x: z.string(), y: z.string(), name: text, unit: z.string().nullish(), xUnit: z.string().nullish(),
        reference: z.object({ name: text, file: z.string() }).nullish(), limit: z.object({ label: text, value: z.number() }).nullish(),
      }),
      description: "Linha lida de um arquivo JSON da pasta da tarefa.",
    },
    Image: {
      props: z.object({ path: z.string(), alt: text, caption: text.nullish() }),
      description: "Imagem PNG, JPEG ou WebP da pasta da tarefa.",
    },
    Preview: {
      props: z.object({ file: z.string(), label: text, height: z.number().int().min(40).max(600).nullish() }),
      description: "Prévia isolada de um arquivo HTML e CSS da pasta da tarefa.",
    },
    Slider: {
      props: z.object({ label: text, value: z.number().nullish(), min: z.number(), max: z.number(), step: z.number().positive().nullish(), unit: z.string().nullish() }),
      description: "Número numa faixa. Ligue value com $bindState.",
    },
    Tabs: {
      props: z.object({ label: text, value: z.string().nullish(), options: z.array(z.object({ value: z.string(), label: text })).min(2).max(8) }),
      description: "Abas. Ligue value com $bindState e mostre o conteúdo de cada uma com visible.",
    },
    Button: {
      props: z.object({ label: text, primary: z.boolean().nullish() }),
      events: ["press"],
      description: "Botão. No press, use a ação reply ou setState.",
    },
  },
  actions: {
    reply: {
      params: z.object({ text: z.string().max(4000), data: z.unknown().optional() }),
      description: "Envia text na conversa como mensagem do usuário. Monte com $template a partir do estado. data vai junto como JSON.",
    },
  },
});
