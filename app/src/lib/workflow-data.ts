// O pedido de um passo de workflow: o daemon põe cada valor que entrou no lugar de uma referência entre `<data>`.

/** O pedido de um passo em trechos: o que o autor do workflow escreveu e os dados que entraram no lugar das referências. */
export function splitData(text: string): { data: boolean; text: string }[] {
  return text.split(/(<data>[\s\S]*?<\/data>)/).flatMap((part) => {
    const inner = /^<data>([\s\S]*)<\/data>$/.exec(part)?.[1]?.trim();
    if (inner === undefined) return part.trim() ? [{ data: false, text: part }] : [];
    return [{ data: true, text: inner.replaceAll("<\\/data>", "</data>") }];
  }).reduce<{ data: boolean; text: string }[]>((out, part) => {
    // Um valor curto (o número de um PR) é parte da frase.
    const short = part.data && part.text.length <= 80 && !/[\n{[]/.test(part.text);
    const last = out.at(-1);
    if (last && !last.data && (short || !part.data)) last.text += part.text;
    else out.push(short ? { data: false, text: part.text } : part);
    return out;
  }, []);
}
