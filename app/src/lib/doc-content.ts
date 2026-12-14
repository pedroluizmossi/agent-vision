export const withoutMetadata = (raw: string) => raw.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n/, "");

// Os exemplos em cercas de código continuam sendo exemplos, inclusive no guia de contribuição.
export function docParts(body: string) {
  const parts: Array<{ text: string; diagram?: boolean } | { block: string }> = [];
  let fence = "";
  let start = 0;
  let section: "static" | "diagram" | undefined;
  for (const line of body.matchAll(/^.*$/gm)) {
    const match = /^ {0,3}(`{3,}|~{3,})/.exec(line[0]);
    if (fence) {
      if (match?.[1].startsWith(fence) && line[0].trim() === match[1]) fence = "";
    } else if (match) {
      fence = match[1];
    } else {
      if (section) {
        if (line[0].trim() === `<!-- /av:${section} -->`) {
          if (section === "diagram") parts.push({ text: body.slice(start, line.index), diagram: true });
          start = line.index + line[0].length;
          section = undefined;
        }
        continue;
      }
      const tag = line[0].trim();
      if (tag === "<!-- av:diagram -->" || tag === "<!-- av:static -->") {
        parts.push({ text: body.slice(start, line.index) });
        section = tag === "<!-- av:diagram -->" ? "diagram" : "static";
        start = line.index + line[0].length;
        continue;
      }
      const marker = /^<!-- av:interactive ([a-z0-9-]+) -->\s*$/.exec(line[0]);
      if (!marker) continue;
      parts.push({ text: body.slice(start, line.index) }, { block: marker[1] });
      start = line.index + line[0].length;
    }
  }
  parts.push({ text: body.slice(start) });
  return parts;
}
