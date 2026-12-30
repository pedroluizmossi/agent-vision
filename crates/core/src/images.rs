//! O tipo de uma imagem pelos bytes, nunca pelo que a origem diz (extensão, `Content-Type`, `mimeType` da
//! ferramenta).
//!
//! Regras:
//! - PNG, JPEG, GIF, WebP e AVIF valem em todo lugar que aceita imagem. Fora disso (BMP, ICO, TIFF, HEIC, PDF),
//!   nada.
//! - **SVG é texto que pode levar script e buscar recurso de fora**: só entra com [`Svg::Accept`], e só quem lida
//!   com o que nasce na máquina pede (imagens das ferramentas, anexos do chat, arquivos da tarefa, sessões locais),
//!   mais os pacotes da loja, que vêm de um catálogo assinado ([`crate::packages`]).
//!   Imagem baixada da internet, anexo de work item e avatar usam [`Svg::Refuse`].
//! - O SVG aceito não fica "limpo": o script continua no arquivo. Quem protege é o modo de mostrar (o app só põe a
//!   imagem num `<img>` com URL `blob:`, onde o navegador não roda script nem busca nada) e as respostas do daemon,
//!   com `nosniff` e `Content-Security-Policy: sandbox` para quem abrir a URL direto. A conferência aqui só garante
//!   que é mesmo um SVG, e não HTML com outro nome.
//! - SVG não tem assinatura fixa: pula BOM, espaços, a declaração `<?xml ...?>`, comentários e um DOCTYPE `svg` sem
//!   subconjunto interno (`[...]`, onde moram as entidades) até o elemento raiz, que precisa ser `<svg` com o
//!   namespace do SVG. Só UTF-8, sem byte nulo, até [`MAX_SVG_BYTES`].

/// Se o SVG vale como imagem para quem pergunta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Svg {
    /// Imagem que nasce na máquina (ferramenta, anexo, arquivo da tarefa, sessão local) ou de um pacote da loja.
    Accept,
    /// Imagem de terceiros (internet, anexo de work item) ou avatar.
    Refuse,
}

/// Maior SVG aceito. Um diagrama exportado (Excalidraw com as fontes embutidas, Mermaid) fica bem abaixo.
pub const MAX_SVG_BYTES: usize = 5 << 20;

/// O namespace que o navegador exige para desenhar o SVG num `<img>`.
const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// O tipo da imagem pelos primeiros bytes (para SVG, pelo começo do texto).
pub fn mime(bytes: &[u8], svg: Svg) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if is_avif(bytes) {
        Some("image/avif")
    } else if svg == Svg::Accept && is_svg(bytes) {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// AVIF é um arquivo ISO BMFF: a primeira caixa é `ftyp`, com a marca principal e as compatíveis. Vale se uma
/// delas for `avif` (imagem) ou `avis` (sequência); HEIC (`heic`, `mif1` sem `avif`) e vídeo MP4 ficam de fora.
fn is_avif(bytes: &[u8]) -> bool {
    if bytes.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    // Tamanho, tipo, marca principal e versão: 16 bytes; depois, as marcas compatíveis de 4 em 4.
    if !(16..=4096).contains(&size) || size > bytes.len() || !size.is_multiple_of(4) {
        return false;
    }
    let (compatible, _) = bytes[16..size].as_chunks::<4>();
    std::iter::once(&[bytes[8], bytes[9], bytes[10], bytes[11]]).chain(compatible).any(|brand| brand == b"avif" || brand == b"avis")
}

/// Espaço em XML (`S` da especificação).
fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// O texto é um documento SVG: o prólogo (declaração, comentários, DOCTYPE `svg`) e o elemento raiz `<svg` com o
/// namespace do SVG. HTML (`<!DOCTYPE html>`, `<html>`) e qualquer outra raiz não passam.
fn is_svg(bytes: &[u8]) -> bool {
    if bytes.len() > MAX_SVG_BYTES || bytes.contains(&0) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut doctype = false;
    loop {
        rest = rest.trim_start_matches(xml_space);
        if let Some(after) = rest.strip_prefix("<?") {
            // A declaração `<?xml ...?>` e outras instruções de processamento.
            let Some(end) = after.find("?>") else { return false };
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else { return false };
            rest = &after[end + 3..];
        } else if let Some(after) = rest.strip_prefix("<!DOCTYPE") {
            if doctype {
                return false;
            }
            doctype = true;
            let Some(after) = svg_doctype(after) else { return false };
            rest = after;
        } else if let Some(after) = rest.strip_prefix("<svg") {
            return svg_start_tag(after);
        } else {
            return false;
        }
    }
}

/// O resto depois de um `<!DOCTYPE svg ...>`. Outro nome (`html`) e subconjunto interno (`[`, onde ficam as
/// declarações de entidade) não passam.
fn svg_doctype(after: &str) -> Option<&str> {
    let name = after.strip_prefix(xml_space)?.trim_start_matches(xml_space).strip_prefix("svg")?;
    if !name.starts_with(|c: char| xml_space(c) || c == '>') {
        return None;
    }
    let mut quote = None;
    for (at, c) in name.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => return None,
            (None, '>') => return Some(&name[at + 1..]),
            (None, _) => {}
        }
    }
    None
}

/// Os atributos de `<svg ...>` até o `>`: bem formados (nome, `=`, valor entre aspas, sem `<`) e com
/// `xmlns="http://www.w3.org/2000/svg"`.
fn svg_start_tag(mut rest: &str) -> bool {
    let mut namespaced = false;
    loop {
        let trimmed = rest.trim_start_matches(xml_space);
        let spaced = trimmed.len() != rest.len();
        rest = trimmed;
        if rest.starts_with('>') || rest.starts_with("/>") {
            return namespaced;
        }
        // Atributo grudado no nome (`<svgx`) ou no anterior não é XML.
        if !spaced {
            return false;
        }
        let Some(end) = rest.find(|c: char| c == '=' || c == '>' || c == '/' || xml_space(c)) else { return false };
        let name = &rest[..end];
        let Some(value) = rest[end..].trim_start_matches(xml_space).strip_prefix('=') else { return false };
        let value = value.trim_start_matches(xml_space);
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return false };
        let Some(close) = value[1..].find(quote) else { return false };
        let text = &value[1..1 + close];
        if name.is_empty() || text.contains('<') {
            return false;
        }
        namespaced |= name == "xmlns" && text == SVG_NS;
        rest = &value[close + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#;

    #[test]
    fn tipo_da_imagem_pelos_bytes() {
        for svg in [Svg::Accept, Svg::Refuse] {
            assert_eq!(mime(b"\x89PNG\r\n\x1a\n...", svg), Some("image/png"));
            assert_eq!(mime(b"\xff\xd8\xff\xe0", svg), Some("image/jpeg"));
            assert_eq!(mime(b"GIF89a", svg), Some("image/gif"));
            assert_eq!(mime(b"RIFF....WEBPVP8 ", svg), Some("image/webp"));
            for bytes in [&b""[..], b"<html>", b"RIFF....WAVE", b"\x89PNG", b"BM6\0\0\0", b"\0\0\x01\0", b"II*\0", b"%PDF-1.7"] {
                assert_eq!(mime(bytes, svg), None, "{:?}", String::from_utf8_lossy(bytes));
            }
        }
    }

    #[test]
    fn avif_pela_marca_do_ftyp() {
        let ftyp = |major: &[u8; 4], compatible: &[&[u8; 4]]| {
            let size = 16 + 4 * compatible.len() as u32;
            let mut bytes = size.to_be_bytes().to_vec();
            bytes.extend_from_slice(b"ftyp");
            bytes.extend_from_slice(major);
            bytes.extend_from_slice(&[0; 4]);
            for brand in compatible {
                bytes.extend_from_slice(*brand);
            }
            bytes.extend_from_slice(b"\0\0\0\x08meta");
            bytes
        };
        assert_eq!(mime(&ftyp(b"avif", &[b"mif1", b"miaf"]), Svg::Refuse), Some("image/avif"));
        assert_eq!(mime(&ftyp(b"avis", &[b"msf1"]), Svg::Refuse), Some("image/avif"));
        assert_eq!(mime(&ftyp(b"mif1", &[b"avif", b"miaf"]), Svg::Refuse), Some("image/avif"));
        // HEIC e vídeo têm a mesma caixa, com outras marcas.
        for other in [ftyp(b"heic", &[b"mif1", b"heic"]), ftyp(b"mif1", &[b"heic"]), ftyp(b"isom", &[b"mp41", b"avc1"])] {
            assert_eq!(mime(&other, Svg::Accept), None);
        }
        // Caixa maior que o arquivo ou fora do formato.
        let mut short = ftyp(b"mif1", &[b"avif"]);
        short.truncate(18);
        assert_eq!(mime(&short, Svg::Refuse), None);
        assert_eq!(mime(b"\0\0\0\x08ftypavif", Svg::Refuse), None);
    }

    #[test]
    fn svg_so_quando_aceito() {
        assert_eq!(mime(SVG.as_bytes(), Svg::Accept), Some("image/svg+xml"));
        assert_eq!(mime(SVG.as_bytes(), Svg::Refuse), None);
    }

    #[test]
    fn svg_pula_bom_declaracao_comentario_e_doctype() {
        let prologs = [
            "\u{feff}",
            "\n\t  ",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n",
            "\u{feff}<?xml version=\"1.0\"?>\r\n<!-- Generator: Inkscape -->\n<!-- outro -->",
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n",
            "<!DOCTYPE svg>",
            "<!-- <html> num comentário não conta -->",
        ];
        for prolog in prologs {
            let text = format!("{prolog}{SVG}");
            assert_eq!(mime(text.as_bytes(), Svg::Accept), Some("image/svg+xml"), "{prolog:?}");
        }
        // Mermaid: atributos com `>` entre aspas e aspas simples.
        let mermaid = r#"<svg aria-roledescription="flowchart-v2" style="max-width: 100px;" data-x='a > b' xmlns='http://www.w3.org/2000/svg' id="m"><style>#m{}</style></svg>"#;
        assert_eq!(mime(mermaid.as_bytes(), Svg::Accept), Some("image/svg+xml"));
        // O script continua no arquivo: quem protege é o `<img>` e a política das respostas.
        let script = r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert_eq!(mime(script.as_bytes(), Svg::Accept), Some("image/svg+xml"));
    }

    #[test]
    fn html_e_svg_mal_formado_nao_passam() {
        let bad = [
            "<!DOCTYPE html><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_owned(),
            "<html><body><svg xmlns=\"http://www.w3.org/2000/svg\"></svg></body></html>".to_owned(),
            "<!doctype html><html></html>".to_owned(),
            "<svg onload=alert(1)>".to_owned(),
            "<svg>sem namespace</svg>".to_owned(),
            "<svg xmlns=\"http://www.w3.org/1999/xhtml\"></svg>".to_owned(),
            "<svgx xmlns=\"http://www.w3.org/2000/svg\"></svgx>".to_owned(),
            "<SVG xmlns=\"http://www.w3.org/2000/svg\"></SVG>".to_owned(),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"".to_owned(),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" a=\"<b\"></svg>".to_owned(),
            "<svg a=\"1\"b=\"2\" xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_owned(),
            "texto <svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_owned(),
            "<!-- sem fim <svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_owned(),
            format!("<!DOCTYPE svg [<!ENTITY a \"aaaa\">]>{SVG}"),
            format!("<!DOCTYPE svg><!DOCTYPE svg>{SVG}"),
            format!("<!DOCTYPE svgx>{SVG}"),
            format!("{SVG}\0"),
        ];
        for text in bad {
            assert_eq!(mime(text.as_bytes(), Svg::Accept), None, "{text:?}");
        }
        assert_eq!(mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\">\xff</svg>", Svg::Accept), None);
        let big = format!("{SVG}{}", " ".repeat(MAX_SVG_BYTES));
        assert_eq!(mime(big.as_bytes(), Svg::Accept), None);
    }
}
