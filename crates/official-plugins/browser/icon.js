// O ícone do site como "data:", ou "" se não der: o servidor de outra origem pode recusar a leitura.
(async () => {
  const links = [...document.querySelectorAll('link[rel~="icon" i]')];
  const href = links.find((l) => l.type === "image/svg+xml" || /32|48|64/.test(l.sizes?.value ?? ""))?.href ?? links.at(-1)?.href ?? new URL("/favicon.ico", location.href).href;
  try {
    const reply = await fetch(href, { signal: AbortSignal.timeout(1500) });
    const blob = await reply.blob();
    if (!reply.ok || !blob.type.startsWith("image/") || blob.size > 65536) return "";
    return await new Promise((done) => {
      const reader = new FileReader();
      reader.onload = () => done(reader.result);
      reader.onerror = () => done("");
      reader.readAsDataURL(blob);
    });
  } catch {
    return "";
  }
})()
