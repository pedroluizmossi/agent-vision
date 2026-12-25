//! O estilo próprio do app (ADR 0067): o CSS que o usuário pede ao assistente ou escreve à mão. Aqui, só as partes
//! puras; quem lê e grava o arquivo é `manager/appearance.rs`.
//!
//! # Regras
//!
//! - **O CSS é livre no visual e fechado para fora** ([`check`]): nada de `@import` nem de endereço, porque uma regra
//!   como `[value^="a"] { background: url(https://...) }` conta para fora o que está na tela. Imagem só embutida
//!   (`data:image/`).
//! - **Sem barra invertida.** O CSS deixa escrever `url` com escapes, e a conferência é pelo texto.
//! - **A ferramenta do assistente só mostra uma prévia.** Quem grava é o usuário, numa rota do token mestre.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Maior CSS aceito.
pub const MAX_CSS_BYTES: usize = 64 * 1024;
/// Maior descrição de uma prévia.
pub const MAX_SUMMARY_CHARS: usize = 200;

/// O estilo em vigor e a prévia à espera do usuário.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Appearance {
    /// O CSS gravado; vazio sem estilo próprio ou com o arquivo recusado.
    pub css: String,
    /// Por que o arquivo não vale (editado à mão com algo proibido).
    pub problem: Option<String>,
    /// O arquivo, para quem quer editar à mão.
    pub file: String,
    /// Há uma versão anterior para onde voltar.
    pub can_undo: bool,
    pub draft: Option<AppearanceDraft>,
}

/// Uma prévia do assistente. Só em memória: reiniciar o daemon a descarta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AppearanceDraft {
    /// Diz qual prévia estava na tela quando o usuário respondeu.
    pub id: Uuid,
    /// O CSS inteiro, no lugar do gravado.
    pub css: String,
    pub summary: String,
    /// A conversa que pediu.
    pub task_id: Uuid,
}

/// Confere um CSS; o erro diz o que trocar.
pub fn check(css: &str) -> Result<(), String> {
    if css.len() > MAX_CSS_BYTES {
        return Err(format!("o CSS passa de {} KiB", MAX_CSS_BYTES / 1024));
    }
    if css.contains('\0') || css.contains('\\') {
        return Err("o CSS não pode ter barra invertida: escreva o caractere direto (“→”, não o código dele)".into());
    }
    let lower = css.to_ascii_lowercase();
    if lower.contains("@import") {
        return Err("`@import` não é aceito: escreva as regras aqui".into());
    }
    // `image-set` e `src` aceitam um endereço como texto, sem `url(`.
    if let Some(found) = ["image-set(", "src("].iter().find(|found| lower.contains(**found)) {
        return Err(format!("`{found}...)` não é aceito: use `url(\"data:image/...\")`"));
    }
    let outside = lower
        .match_indices("url(")
        .any(|(at, found)| !lower[at + found.len()..].trim_start().trim_start_matches(['"', '\'']).starts_with("data:image/"));
    if outside {
        return Err("`url(...)` só com imagem embutida (`data:image/...`): nada é carregado de fora".into());
    }
    Ok(())
}

/// O que o assistente precisa saber para escrever o CSS. Os ids das peças são os de `app/src/lib/chat-layout.ts`, e um
/// teste do app confere que estão todos aqui.
pub const GUIDE: &str = r#"O CSS entra depois do estilo do app e fora de camadas: quase sempre vence sem `!important`. Mande sempre o arquivo inteiro: o que já existe em `css`, mais a mudança.

Onde mirar:
- `[data-piece="<id>"]` é um invólucro sem caixa (`display: contents`) de cada botão ou informação da conversa: estilize o que está dentro, como `[data-piece="send"] button`. Ids: state, pin, origin, folder, mode, cost, alerts, result, review, terminal, export, cancel, close, promote, open, more, level, files, details, plan, coordination, queue, activity, attach, reference, commands, model, stop, send, agent, directory, autonomy, answered, context. A de um plugin é `plugin.<id>/<ação>`.
- `[data-ui="<área>"]` são as áreas da conversa: header (cabeçalho), messages (a coluna das mensagens), user-message, agent-message, composer (tudo o que fica embaixo) e message-box (a caixa do campo).
- `[data-action-id="<ação>"]` são botões de ações em qualquer tela.
- Não mire nas classes utilitárias (`px-4`, `text-sm`): mudam a cada versão.

Cores do tema, que acompanham claro e escuro: `var(--ui-primary)`, `var(--ui-primary-foreground)`, `var(--ui-background)`, `var(--ui-foreground)`, `var(--ui-muted)`, `var(--ui-muted-foreground)`, `var(--ui-border)`. Prefira-as, com `color-mix()` para tons, ou use `light-dark(claro, escuro)`. Os cantos seguem `--ui-radius`. Mudar uma variável em `:root:root:root` muda o app todo (repetido assim para vencer o tema escolhido); as fontes são `--ui-font-sans` (interface), `--av-font-text` (conversa), `--av-font-display` (títulos) e `--ui-font-mono`.

Cuidados: mantenha o texto legível e o foco do teclado visível; animação só dentro de `@media (prefers-reduced-motion: no-preference)`. Não esconda, não disfarce e não troque o sentido de um botão. Sem `@import`, sem `url()` que não seja `data:image/` e sem barra invertida. Pedido de permissão e aprovação aparecem sempre com o visual original."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aceita_visual_livre_e_imagem_embutida() {
        for css in [
            "",
            ":root { --ui-radius: 12px }",
            r#"[data-piece="send"] button { background: linear-gradient(red, blue); box-shadow: 0 0 12px pink }"#,
            "@media (prefers-reduced-motion: no-preference) { @keyframes a { to { rotate: 1turn } } }",
            r#"body { background: url( "data:image/png;base64,AAAA" ) } i { background: URL(data:image/svg+xml,x) }"#,
            r#"a::after { content: "→" }"#,
        ] {
            assert_eq!(check(css), Ok(()), "{css}");
        }
    }

    #[test]
    fn recusa_tudo_o_que_busca_fora() {
        for css in [
            "@import 'https://x.test/a.css';",
            "@IMPORT url(data:image/x);",
            "a { background: url(https://x.test) }",
            "a { background: url('//x.test') }",
            "a { background: Url(\n/api/tasks) }",
            "a { background: url(data:text/html,x) }",
            "a { background: url(data:image/png,x), url(http://x.test) }",
            "a { background: image-set('https://x.test' 1x) }",
            "a { background: -webkit-image-set('https://x.test' 1x) }",
            "@font-face { src: src('https://x.test') }",
            r"a { background: u\72l(https://x.test) }",
        ] {
            assert!(check(css).is_err(), "{css}");
        }
        assert!(check(&"a".repeat(MAX_CSS_BYTES + 1)).is_err());
    }
}
