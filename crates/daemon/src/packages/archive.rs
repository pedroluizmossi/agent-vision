//! Lê o `.tar.gz` de um pacote para a memória. O conteúdo já passou pelo SHA-256, mas é lido como não confiável: só arquivo comum e pasta,
//! com caminho relativo dentro da pasta do pacote, sem repetir e com teto depois de descompactado. Fora disso, o arquivo inteiro é recusado.

use std::collections::BTreeMap;
use std::io::Read;

use av_core::packages::{MAX_BYTES, MAX_FILES, safe_path};

/// Os arquivos, pelo caminho dentro da pasta `id/` do pacote.
pub(super) fn read(bytes: &[u8], id: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let bad = |e: std::io::Error| format!("pacote ilegível: {e}");
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut files = BTreeMap::new();
    let mut total = 0;
    for entry in tar.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let raw = String::from_utf8(entry.path_bytes().into_owned()).map_err(|_| "nome de arquivo ilegível no pacote")?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            continue;
        }
        let path = raw.strip_prefix(id).and_then(|rest| rest.strip_prefix('/')).filter(|path| safe_path(path)).ok_or_else(|| format!("caminho recusado no pacote: {raw}"))?;
        if !kind.is_file() {
            return Err(format!("{path} não é um arquivo comum"));
        }
        let mut data = Vec::new();
        (&mut entry).take((MAX_BYTES - total + 1) as u64).read_to_end(&mut data).map_err(bad)?;
        total += data.len();
        if total > MAX_BYTES || files.len() == MAX_FILES {
            return Err(format!("o pacote passa de {MAX_FILES} arquivos ou de {} MiB", MAX_BYTES >> 20));
        }
        if files.insert(path.to_owned(), data).is_some() {
            return Err(format!("arquivo repetido no pacote: {path}"));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, kind, data) in entries {
            let mut header = tar::Header::new_ustar();
            // Direto no cabeçalho: `set_path` recusaria os caminhos que o teste quer ver recusados na leitura.
            header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
            header.set_entry_type(*kind);
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            if *kind == tar::EntryType::Symlink {
                header.set_link_name("/etc/passwd").unwrap();
            }
            header.set_cksum();
            tar.append(&header, *data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn le_os_arquivos_da_pasta_do_pacote() {
        use tar::EntryType::{Directory, Regular};
        let files = read(&pack(&[("x/", Directory, b""), ("x/a.png", Regular, b"1"), ("x/skin/b.svg", Regular, b"22")]), "x").unwrap();
        assert_eq!(files, BTreeMap::from([("a.png".into(), b"1".to_vec()), ("skin/b.svg".into(), b"22".to_vec())]));
    }

    #[test]
    fn recusa_inteiro_o_que_sai_da_pasta_repete_ou_nao_e_arquivo() {
        use tar::EntryType::{Regular, Symlink};
        for (what, entries) in [
            ("outra pasta", vec![("y/a", Regular, &b""[..])]),
            ("subir", vec![("x/../a", Regular, b"")]),
            ("absoluto", vec![("/x/a", Regular, b"")]),
            ("oculto", vec![("x/.a", Regular, b"")]),
            ("link", vec![("x/a", Symlink, b"")]),
            ("repetido", vec![("x/a", Regular, b"1"), ("x/a", Regular, b"2")]),
        ] {
            assert!(read(&pack(&entries), "x").is_err(), "{what}");
        }
        assert!(read(b"nada", "x").is_err());
    }

    #[test]
    fn o_teto_vale_depois_de_descompactar() {
        let big = vec![0; MAX_BYTES + 1];
        assert!(read(&pack(&[("x/a", tar::EntryType::Regular, &big)]), "x").unwrap_err().contains("20 MiB"));
    }
}
