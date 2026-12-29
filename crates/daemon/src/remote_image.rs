//! Download de imagem externa de um work item (Zendesk, GitHub...), que o app mostra na descrição, ou da resposta de
//! um agent (`GET /api/tasks/{id}/remote-image`, ADR 0030), que o app mostra quando o usuário pede.
//!
//! A URL vem de conteúdo não confiável, então o daemon não pode virar ponte para a rede interna (SSRF):
//!
//! - só `https` na porta padrão, sem usuário na URL; quem chama confere antes que a URL está no item (ou numa
//!   mensagem do agent da tarefa);
//! - o nome é resolvido aqui, **todos** os endereços precisam ser públicos, e a conexão usa exatamente eles
//!   (sem nova consulta de DNS). Cada redirecionamento passa pelas mesmas regras, no máximo [`MAX_HOPS`];
//! - sem proxy, cookie, credencial ou `Referer`; corpo até [`MAX_BYTES`] e prazo total [`TIMEOUT`];
//! - o tipo sai dos bytes (`av_core::images::mime` com `Svg::Refuse`), nunca do servidor. AVIF passa; SVG (conteúdo
//!   de terceiros, que pode levar script) e HTML não.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::{Client, Url, header::LOCATION, redirect::Policy};

const MAX_BYTES: usize = 10 * 1024 * 1024;
static DOWNLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
const MAX_HOPS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(20);

/// A URL está no texto do item? Compara já normalizada, porque o Markdown escapa e o app reescreve.
pub(crate) fn mentions(text: &str, url: &str) -> bool {
    let Ok(wanted) = check(url) else { return false };
    text.match_indices("https://").any(|(at, _)| {
        let rest = &text[at..];
        // Como no Markdown, o parêntese com par é do endereço (`Mapa_(2020).png`); o que sobra fecha a imagem.
        let mut open = 0usize;
        let end = rest.find(|c: char| match c {
            '(' => { open += 1; false }
            ')' if open > 0 => { open -= 1; false }
            ')' | '<' | '>' | '"' | '\'' | '`' => true,
            c => c.is_whitespace(),
        }).unwrap_or(rest.len());
        let found = rest[..rest.floor_char_boundary(end.min(4096))].replace('\\', "").replace("&amp;", "&");
        // URL solta no fim da frase ("veja https://x/a.png."): a pontuação não faz parte dela.
        let trimmed = found.trim_end_matches(['.', ',', ';', ':', '!', '?', ']']);
        // Um `(` sem par no endereço levaria junto o que fecha a imagem.
        let closed = found.split(')').next().unwrap_or_default();
        [found.as_str(), trimmed, closed].iter().any(|found| Url::parse(found).is_ok_and(|found| found == wanted))
    })
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

/// Em IPv6 só o unicast global (2000::/3), fora das faixas de documentação e das que embutem um IPv4.
fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    (s[0] & 0xe000) == 0x2000
        && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        && s[0] != 0x2002
        && !(s[0] == 0x3fff && s[1] < 0x1000)
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(v4) => public_v4(v4),
            None => public_v6(ip),
        },
    }
}

/// A URL que o daemon aceita buscar, ou o motivo da recusa.
pub(crate) fn check(url: &str) -> Result<Url, String> {
    let url = Url::parse(url).map_err(|_| "endereço da imagem inválido".to_owned())?;
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() || url.host_str().is_none() {
        return Err("só imagens https, na porta padrão, são baixadas".into());
    }
    Ok(url)
}

pub(crate) async fn addresses(url: &Url) -> Result<Vec<SocketAddr>, String> {
    let host = url.host_str().unwrap_or_default();
    // `Url` já normaliza IPv4 escrito de outras formas (decimal, octal); IPv6 vem entre colchetes.
    let found: Vec<SocketAddr> = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, 443)],
        Err(_) => tokio::net::lookup_host((host, 443)).await.map_err(|_| format!("{host} não foi encontrado"))?.collect(),
    };
    if found.is_empty() || !found.iter().all(|a| public(a.ip())) {
        return Err(format!("{host} não é um endereço público"));
    }
    Ok(found)
}

/// Baixa a imagem. O erro é para mostrar no lugar dela.
pub(crate) async fn fetch(url: &str) -> Result<(Vec<u8>, &'static str), String> {
    let _permit = DOWNLOADS.acquire().await.map_err(|e| e.to_string())?;
    tokio::time::timeout(TIMEOUT, follow(url)).await.map_err(|_| "a imagem demorou demais".to_owned())?
}

async fn follow(url: &str) -> Result<(Vec<u8>, &'static str), String> {
    let mut url = check(url)?;
    for _ in 0..=MAX_HOPS {
        let addrs = addresses(&url).await?;
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .referer(false)
            .https_only(true)
            .resolve_to_addrs(url.host_str().unwrap_or_default(), &addrs)
            .build()
            .map_err(|e| e.to_string())?;
        let mut response = client
            .get(url.clone())
            .header("accept", "image/avif,image/png,image/jpeg,image/gif,image/webp,*/*;q=0.8")
            .send()
            .await
            .map_err(|e| format!("falha ao baixar a imagem: {}", e.without_url()))?;
        if response.status().is_redirection() {
            let next = response.headers().get(LOCATION).and_then(|v| v.to_str().ok()).ok_or("redirecionamento sem destino")?;
            let next = url.join(next).map_err(|_| "redirecionamento inválido".to_owned())?;
            url = check(next.as_str())?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("a origem da imagem respondeu {}", response.status().as_u16()));
        }
        let bytes = crate::mcp_client::read_body(&mut response, MAX_BYTES).await.map_err(|e| match e {
            crate::mcp_client::BodyError::TooLarge => "a imagem passa de 10 MB".to_owned(),
            crate::mcp_client::BodyError::Transport(e) => format!("falha ao baixar a imagem: {e}"),
        })?;
        return image_kind(&bytes).map(|kind| (bytes, kind));
    }
    Err("redirecionamentos demais".into())
}

/// O tipo da imagem baixada. Ela é de terceiros: SVG não passa, mesmo bem formado.
fn image_kind(bytes: &[u8]) -> Result<&'static str, String> {
    av_core::images::mime(bytes, av_core::images::Svg::Refuse).ok_or_else(|| "a origem não respondeu uma imagem (pode exigir login)".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imagem_de_fora_aceita_avif_e_recusa_svg() {
        assert_eq!(image_kind(b"\x89PNG\r\n\x1a\n..."), Ok("image/png"));
        assert_eq!(image_kind(b"\0\0\0\x14ftypavif\0\0\0\0mif1"), Ok("image/avif"));
        for bytes in [&br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#[..], b"<!DOCTYPE html><html></html>"] {
            assert!(image_kind(bytes).is_err());
        }
    }

    #[test]
    fn so_endereco_publico_passa() {
        for ip in ["8.8.8.8", "104.16.51.111", "2606:4700::6810:336f", "::ffff:8.8.8.8"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "0.0.0.0", "10.1.2.3", "100.64.0.1", "127.0.0.1", "169.254.169.254", "172.16.0.1", "172.31.255.255", "192.0.0.1",
            "192.0.2.1", "192.168.0.1", "198.18.0.1", "198.51.100.1", "203.0.113.1", "224.0.0.1", "255.255.255.255", "::", "::1",
            "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::127.0.0.1", "64:ff9b::a00:1", "fe80::1", "fc00::1", "fd12::1", "ff02::1",
            "2001::1", "2001:db8::1", "2002:7f00:1::", "3fff::1",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn url_so_https_sem_porta_nem_usuario() {
        assert!(check("https://exemplo.com/a.png?name=x").is_ok());
        for url in ["http://exemplo.com/a.png", "https://exemplo.com:8443/a", "https://u:p@exemplo.com/a", "https://u@exemplo.com/a",
            "file:///etc/passwd", "data:image/png;base64,AA", "//exemplo.com/a", ""] {
            assert!(check(url).is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn endereco_interno_e_recusado_sem_conectar() {
        for url in ["https://127.0.0.1/a", "https://localhost/a", "https://[::1]/a", "https://2130706433/a", "https://0x7f.1/a",
            "https://169.254.169.254/latest/meta-data", "https://[::ffff:192.168.0.1]/a"] {
            let error = fetch(url).await.unwrap_err();
            assert!(error.contains("público") || error.contains("encontrado"), "{url}: {error}");
        }
    }

    #[test]
    fn so_url_que_esta_no_texto() {
        let text = "Veja ![tela](https://cdn.exemplo.com/a/b.png?x=1&amp;y=2) e <img src=\"https://exemplo.com/c\\_d.png\"> ção";
        assert!(mentions(text, "https://cdn.exemplo.com/a/b.png?x=1&y=2"));
        assert!(mentions(text, "https://exemplo.com/c_d.png"));
        for url in ["https://cdn.exemplo.com/a/b.png", "https://cdn.exemplo.com/", "https://exemplo.com/c_d.png2", "https://x.com/a.png", "http://exemplo.com/c_d.png"] {
            assert!(!mentions(text, url), "{url}");
        }
        assert!(!mentions(&format!("https://{}", "é".repeat(5000)), "https://exemplo.com/"));
        // URL solta seguida de pontuação.
        assert!(mentions("veja https://cdn.exemplo.com/a.png.", "https://cdn.exemplo.com/a.png"));
        assert!(mentions("https://x.com/a.png, https://x.com/b.png!", "https://x.com/b.png"));
        // Parênteses no endereço, com e sem par.
        assert!(mentions("![mapa](https://x.com/mapa_(2020).png) e mais", "https://x.com/mapa_(2020).png"));
        assert!(mentions("![a](https://x.com/a(.png)", "https://x.com/a(.png"));
    }
}
