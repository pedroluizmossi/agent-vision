//! O formato do pacote em trânsito, e os tetos dele (ADR 0130).
//!
//! # Regras
//!
//! - **É um pacote v2 só com objetos inteiros**, cada um uma vez, comprimidos com zlib. Delta não existe aqui: resolvê-lo faz o tamanho e o trabalho
//!   serem escolhidos por quem mandou, e um delta que repete um objeto do pacote põe a libgit2 num laço sem fim.
//! - **[`inspect`] vem antes da libgit2.** Ele lê o arquivo em pedaços e guarda só os ids e uma árvore de cada vez. Nenhum tamanho anunciado reserva memória.
//! - **Os tetos são os mesmos nos dois lados** ([`Limits`]): quem monta recusa antes, com o motivo, o que o outro recusaria.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Take};
use std::time::{Duration, Instant};

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use git2::{ObjectType, Oid, Repository};
use sha1::{Digest, Sha1};
use sha2::Sha256;

use super::{CORRUPT, Partial, invalid, megabytes};
use crate::git::GitError;
use crate::remote::DEFAULT_CODE_MB;

/// Quantas vezes o limite do pacote os objetos podem ocupar descomprimidos. Código comprime perto de quatro para um.
const EXPANSION: u64 = 4;
/// O maior commit, árvore ou tag: ao contrário do arquivo, eles vão inteiros para a memória.
const STRUCTURE: u64 = 16 * 1024 * 1024;
/// Objetos de um pacote. Os ids deles ficam em memória.
const OBJECTS: usize = 500_000;
/// Commits de um pacote: a ordenação da libgit2 custa o quadrado deles num histórico feito para isso.
const COMMITS: usize = 50_000;
/// Menos que a espera do central (`machines/code.rs`): a troca acaba recusada, com o motivo, em vez de se repetir.
const TIME: Duration = Duration::from_secs(4 * 60);

/// Chaves que caem no mesmo lugar de uma tabela da libgit2. Numa de verdade são um punhado.
const CROWD: u32 = 100;
const TRAILER: u64 = 20;
/// Um byte de cabeçalho e oito do menor zlib.
const SMALLEST: u64 = 9;
const BUFFER: usize = 64 * 1024;

/// Os tetos de uma montagem ou de uma conferência, a partir do limite do pacote.
pub(super) struct Limits {
    pub packed: u64,
    /// Um arquivo, descomprimido.
    pub blob: u64,
    /// Todos os objetos, descomprimidos.
    pub total: u64,
    /// O que os arquivos repetidos podem ocupar numa pasta de trabalho. Vale também sem limite de pacote.
    pub repeated: u64,
    pub objects: usize,
    pub commits: usize,
    pub until: Instant,
}

impl Limits {
    /// `packed` em bytes; `u64::MAX` é sem limite.
    pub fn of(packed: u64) -> Self {
        let total = packed.saturating_mul(EXPANSION);
        Self {
            packed,
            blob: packed,
            total,
            repeated: if packed == u64::MAX { DEFAULT_CODE_MB * 1024 * 1024 * EXPANSION } else { total },
            objects: OBJECTS,
            commits: COMMITS,
            until: Instant::now() + TIME,
        }
    }

    /// Objeto grande demais e soma grande demais, antes de ler o conteúdo. Devolve a soma nova.
    fn admit(&self, kind: ObjectType, size: u64, before: u64) -> Result<u64, GitError> {
        let most = if kind == ObjectType::Blob { self.blob } else { STRUCTURE };
        if size > most {
            let what = if kind == ObjectType::Blob { "um arquivo (o teto é o AV_REMOTE_CODE_MB)" } else { "um commit, uma pasta ou uma tag" };
            return Err(invalid(format!("o pacote tem {what} de {} MB, acima do limite de {} MB", size.div_ceil(1024 * 1024), megabytes(most))));
        }
        before.checked_add(size).filter(|sum| *sum <= self.total).ok_or_else(|| {
            let most = megabytes(self.total);
            invalid(format!("o pacote passa de {most} MB descomprimido, {EXPANSION} vezes o AV_REMOTE_CODE_MB; atualize o projeto do outro lado, para faltar menos"))
        })
    }

    pub fn count(&self, objects: usize, commits: usize) -> Result<(), GitError> {
        for (n, most, what) in [(objects, self.objects, "objetos"), (commits, self.commits, "commits")] {
            if n > most {
                return Err(invalid(format!("o pacote tem {what} demais (o máximo é {most}); atualize o projeto do outro lado, para faltar menos")));
            }
        }
        Ok(())
    }

    pub fn on_time(&self) -> Result<(), GitError> {
        if Instant::now() > self.until { Err(invalid("os commits demoraram demais para ser conferidos ou empacotados")) } else { Ok(()) }
    }
}

fn corrupt(why: &str) -> GitError {
    invalid(format!("{CORRUPT}: {why}"))
}

/// O que um pacote traz.
#[derive(Default)]
pub(super) struct Arrived {
    pub objects: HashSet<Oid>,
    pub commits: HashSet<Oid>,
}

/// O pacote sem o resumo do fim; o que se consome entra no resumo.
struct Body {
    file: BufReader<Take<File>>,
    hash: Sha1,
}

impl Body {
    /// Vazio só no fim.
    fn peek(&mut self) -> std::io::Result<&[u8]> {
        loop {
            match self.file.fill_buf() {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
                Ok(_) => return Ok(self.file.buffer()),
            }
        }
    }

    fn consume(&mut self, n: usize) {
        self.hash.update(&self.file.buffer()[..n]);
        self.file.consume(n);
    }

    fn byte(&mut self) -> Result<u8, GitError> {
        let byte = *self.peek()?.first().ok_or_else(|| corrupt("ele acaba antes da hora"))?;
        self.consume(1);
        Ok(byte)
    }

    fn word(&mut self) -> Result<u32, GitError> {
        Ok(u32::from_be_bytes([self.byte()?, self.byte()?, self.byte()?, self.byte()?]))
    }

    /// O tipo e o tamanho do próximo objeto.
    fn header(&mut self) -> Result<(ObjectType, u64), GitError> {
        let mut byte = self.byte()?;
        let kind = match byte >> 4 & 7 {
            1 => ObjectType::Commit,
            2 => ObjectType::Tree,
            3 => ObjectType::Blob,
            4 => ObjectType::Tag,
            6 | 7 => return Err(corrupt("ele tem um delta, e só vão objetos inteiros")),
            _ => return Err(corrupt("ele tem um objeto de tipo desconhecido")),
        };
        let (mut size, mut shift) = (u64::from(byte & 15), 4);
        while byte & 0x80 != 0 {
            byte = self.byte()?;
            // Até 2^60: nenhum objeto chega perto, e a conta não transborda.
            if shift > 53 {
                return Err(corrupt("o tamanho de um objeto não serve"));
            }
            size |= u64::from(byte & 0x7f) << shift;
            shift += 7;
        }
        Ok((kind, size))
    }
}

/// Estas chaves deixariam uma tabela da libgit2 quadrática. A função de espalhar dela é fixa: quem manda consegue escolher nomes que caem todos juntos.
fn crowded(hashes: &[u32]) -> bool {
    let mask = hashes.len().next_power_of_two() - 1;
    let mut places = vec![0u32; mask + 1];
    hashes.iter().any(|hash| {
        let place = &mut places[*hash as usize & mask];
        *place += 1;
        *place > CROWD
    })
}

/// O que a libgit2 calcula para cada nome de uma árvore, ao procurar os repetidos (`git_hashmap_str_hash`). Para onde ela pararia de ler.
fn name_hashes(mut tree: &[u8]) -> Vec<u32> {
    let mut hashes = Vec::new();
    while let Some(space) = tree.iter().position(|b| *b == b' ') {
        tree = &tree[space + 1..];
        let Some(end) = tree.iter().position(|b| *b == 0) else { break };
        let hash = |hash: u32, byte: &u8| hash.wrapping_mul(31).wrapping_add(*byte as std::ffi::c_char as u32);
        hashes.push(tree[..end].iter().fold(0, hash));
        let Some(rest) = tree.get(end + 1 + TRAILER as usize..) else { break };
        tree = rest;
    }
    hashes
}

/// Lê o pacote inteiro, de `size` bytes, e recusa tudo o que não for o formato daqui. Não diz nada do que os objetos contêm.
pub(super) fn inspect(file: File, size: u64, limits: &Limits) -> Result<Arrived, GitError> {
    let body = size.checked_sub(TRAILER).ok_or_else(|| corrupt("ele é pequeno demais"))?;
    let mut body = Body { file: BufReader::with_capacity(BUFFER, file.take(body)), hash: Sha1::new() };
    if (body.word()?, body.word()?) != (u32::from_be_bytes(*b"PACK"), 2) {
        return Err(corrupt("não é um pacote do git"));
    }
    let count = body.word()?;
    if u64::from(count) * SMALLEST > size {
        return Err(corrupt("ele anuncia mais objetos do que cabem nele"));
    }
    limits.count(count as usize, 0)?;
    let (mut arrived, mut total) = (Arrived::default(), 0);
    let (mut zlib, mut out) = (Decompress::new(true), vec![0; BUFFER]);
    for _ in 0..count {
        let (kind, size) = body.header()?;
        total = limits.admit(kind, size, total)?;
        let mut hash = Sha1::new();
        hash.update(format!("{} {size}\0", kind.str()));
        zlib.reset(true);
        // Só a árvore é guardada, até [`STRUCTURE`].
        let mut tree = Vec::new();
        loop {
            limits.on_time()?;
            let (read, wrote) = (zlib.total_in(), zlib.total_out());
            let status = zlib.decompress(body.peek()?, &mut out, FlushDecompress::None).map_err(|_| corrupt("um objeto não descomprime"))?;
            let (read, wrote) = ((zlib.total_in() - read) as usize, (zlib.total_out() - wrote) as usize);
            body.consume(read);
            hash.update(&out[..wrote]);
            if kind == ObjectType::Tree {
                tree.extend_from_slice(&out[..wrote]);
            }
            let done = status == Status::StreamEnd;
            if zlib.total_out() > size || (done && zlib.total_out() < size) {
                return Err(corrupt("um objeto não tem o tamanho anunciado"));
            }
            if done {
                break;
            }
            if read == 0 && wrote == 0 {
                return Err(corrupt("ele acaba antes da hora"));
            }
        }
        if crowded(&name_hashes(&tree)) {
            return Err(invalid("o pacote tem uma pasta com nomes escolhidos para travar quem a lê"));
        }
        let id = Oid::from_bytes(&hash.finalize())?;
        if !arrived.objects.insert(id) {
            return Err(corrupt("ele tem um objeto repetido"));
        }
        if kind == ObjectType::Commit {
            arrived.commits.insert(id);
            limits.count(0, arrived.commits.len())?;
        }
    }
    // A dos ids usa os quatro primeiros bytes.
    let starts: Vec<u32> = arrived.objects.iter().map(|id| u32::from_ne_bytes(id.as_bytes()[..4].try_into().expect("um id tem 20 bytes"))).collect();
    if crowded(&starts) {
        return Err(invalid("o pacote tem objetos escolhidos para travar quem os lê"));
    }
    if !body.peek()?.is_empty() {
        return Err(corrupt("sobram bytes no fim"));
    }
    let mut trailer = [0; TRAILER as usize];
    // O arquivo pode ter encolhido: o que falta é do disco, e não de quem mandou.
    body.file.into_inner().into_inner().read_exact(&mut trailer)?;
    if body.hash.finalize()[..] != trailer {
        return Err(corrupt("o resumo do fim não é o do conteúdo"));
    }
    Ok(arrived)
}

/// O pacote que está sendo escrito.
struct Out<'a> {
    partial: &'a mut Partial,
    buffer: Vec<u8>,
    sha1: Sha1,
    sha256: Sha256,
    limit: u64,
}

impl Out<'_> {
    fn put(&mut self, data: &[u8]) -> Result<(), GitError> {
        self.sha1.update(data);
        self.raw(data)
    }

    fn raw(&mut self, data: &[u8]) -> Result<(), GitError> {
        if self.partial.received() + (self.buffer.len() + data.len()) as u64 > self.limit {
            return Err(invalid(format!("o pacote passa do limite de {} MB (AV_REMOTE_CODE_MB) de quem o manda", megabytes(self.limit))));
        }
        self.sha256.update(data);
        self.buffer.extend_from_slice(data);
        if self.buffer.len() >= BUFFER { self.flush() } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), GitError> {
        self.partial.append(&self.buffer)?;
        self.buffer.clear();
        Ok(())
    }
}

/// Escreve os `objects` e devolve o SHA-256 do arquivo. Um objeto por vez na memória: a libgit2 não lê em pedaços o que já está num pacote.
pub(super) fn write(repo: &Repository, objects: &[Oid], partial: &mut Partial, limits: &Limits) -> Result<Sha256, GitError> {
    limits.count(objects.len(), 0)?;
    let mut out = Out { partial, buffer: Vec::new(), sha1: Sha1::new(), sha256: Sha256::new(), limit: limits.packed };
    out.put(b"PACK")?;
    out.put(&2u32.to_be_bytes())?;
    out.put(&(objects.len() as u32).to_be_bytes())?;
    let odb = repo.odb()?;
    let (mut zlib, mut buffer, mut total) = (Compress::new(Compression::default(), true), vec![0; BUFFER], 0);
    for id in objects {
        let (size, kind) = odb.read_header(*id)?;
        total = limits.admit(kind, size as u64, total)?;
        let code = match kind {
            ObjectType::Commit => 1,
            ObjectType::Tree => 2,
            ObjectType::Blob => 3,
            _ => return Err(invalid("o trabalho tem um objeto que não viaja")),
        };
        let object = odb.read(*id)?;
        let (data, mut left) = (object.data(), size >> 4);
        let mut header = vec![code << 4 | (size & 15) as u8];
        while left > 0 {
            *header.last_mut().expect("nunca vazio") |= 0x80;
            header.push((left & 0x7f) as u8);
            left >>= 7;
        }
        out.put(&header)?;
        zlib.reset();
        loop {
            limits.on_time()?;
            let before = zlib.total_out();
            // Aos pedaços, para o relógio e o limite valerem também no meio de um arquivo grande.
            let rest = &data[zlib.total_in() as usize..];
            let piece = &rest[..rest.len().min(1024 * 1024)];
            let flush = if piece.len() == rest.len() { FlushCompress::Finish } else { FlushCompress::None };
            let status = zlib.compress(piece, &mut buffer, flush).map_err(|e| GitError::Other(e.into()))?;
            out.put(&buffer[..(zlib.total_out() - before) as usize])?;
            if status == Status::StreamEnd {
                break;
            }
        }
    }
    let trailer = out.sha1.finalize_reset();
    out.raw(&trailer)?;
    out.flush()?;
    Ok(out.sha256)
}
