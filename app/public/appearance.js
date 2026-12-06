// Põe a aparência salva no <html> antes da primeira pintura. Sem isto, o tema só entra quando o React monta e
// a janela abre no claro do Grafite. É um arquivo à parte porque a CSP do desktop recusa script embutido na
// página, e não é módulo porque um módulo só roda depois da pintura.
// Os campos são os de `APPEARANCE` (`src/lib/user-settings.ts`); `appearance-boot.test.ts` confere. Valor
// inválido não casa com nenhuma regra do CSS e o app o corrige ao montar.
(function () {
  try {
    var saved = JSON.parse(localStorage.getItem("av.settings") || "null") || {};
    var fields = {
      "data-av-theme": "theme",
      "data-av-preset": "preset",
      "data-av-title-font": "titleFont",
      "data-av-figure-font": "figureFont",
      "data-av-ui-font": "uiFont",
      "data-av-text-font": "textFont",
      "data-av-code-font": "codeFont",
      "data-av-accent": "accent",
      "data-av-accent-places": "accentPlaces",
      "data-av-shape": "shape",
      "data-av-font-size": "fontSize",
      "data-av-density": "density",
      "data-av-radius": "radius",
      "data-av-motion": "reduceMotion",
      "data-av-code-size": "codeFontSize",
      "data-av-text-motion": "textAnimation",
    };
    for (var name in fields) {
      var value = saved[fields[name]];
      // Lista vira palavras separadas por espaço, como em `applyAppearance`.
      if (Array.isArray(value)) value = value.join(" ");
      if (typeof value === "string") document.documentElement.setAttribute(name, value);
    }
    // As fontes instaladas, pela mesma regra de `fontName` (`INSTALLED_FONTS`): só o nome, entre aspas.
    var fonts = {
      "--av-installed-ui": "uiFontName",
      "--av-installed-text": "textFontName",
      "--av-installed-code": "codeFontName",
    };
    for (var prop in fonts) {
      var font = saved[fonts[prop]];
      if (typeof font === "string") font = font.trim().replace(/\s+/g, " ");
      if (typeof font === "string" && font && font.length <= 60 && /^[\p{L}\p{N} ._-]+$/u.test(font)) {
        document.documentElement.style.setProperty(prop, '"' + font + '"');
      }
    }
  } catch {
    // Preferência ilegível: fica o padrão do CSS até o app montar.
  }
})();
