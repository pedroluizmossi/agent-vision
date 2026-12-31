//! Pacotes da loja no daemon (ADR 0099, 0100 para plugins e 0101 para o que vira algo do usuário): busca o catálogo, confere o que baixa e guarda o que está instalado. As regras do que vale
//! ficam em `av_core::packages`; as rotas, em `routes/store.rs`.
//!
//! # Regras
//!
//! - **O daemon nunca consulta a loja sozinho**: só quando o app pergunta, e a resposta vale por [`FRESH`]. O pedido não leva nada da
//!   máquina nem do usuário. `AV_STORE_URL=0` desliga em toda parte, e sem chave pública ninguém vai à rede.
//! - **Nada é gravado antes de conferir tudo.** O índice passa pela assinatura e pelo número, que só cresce. O pacote, pelo tamanho e
//!   pelo SHA-256 do índice, e cada imagem, pelos bytes. Falhou ou não deu para conferir, nada muda.
//! - **O pedido diz o que a pessoa viu** (`PackageRef`): se o catálogo mudou desde então, a resposta é `409`.
//! - **A pasta é o registro.** Um pacote instalado é `<dados>/packages/<id>/`, com o `package.json` e as imagens em `files/`. Ela é montada
//!   ao lado e só então toma o lugar da anterior, então nunca há instalação pela metade. O que o app usa continua ali sem rede.
//! - **Um plugin vai para a pasta dos plugins**, pelas mãos do registro deles ([`plugins`]). Aqui fica só o `package.json`, com o resumo da
//!   pasta como a loja a deixou.
//! - **O que vira algo do usuário fica com quem já cuida dele** ([`library`]): a conexão, a biblioteca de skills, os presets e os workflows.
//!   Aqui fica o `package.json`, com o que foi criado e o resumo de cada texto.
//! - **A imagem da vitrine é baixada quando a tela a pede**, e só a que o catálogo cita. Ela confere pelo SHA-256, fica em `.media/` e sai
//!   dali quando um catálogo novo não a cita mais.
//! - Todas as rotas são só do token mestre (sem linha em `scopes.rs`): nem plugin nem tarefa instala um pacote.

mod archive;
mod library;
mod plugins;

pub(crate) use library::Library;
pub(crate) use plugins::Plugins;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use av_core::packages::catalog::{self, Catalog, CatalogPackage, MAX_INDEX_BYTES, MAX_SIGNATURE_BYTES};
use av_core::packages::library::Texts;
use av_core::packages::showcase::{shown_collections, shown_featured};
use av_core::packages::{self, InstalledPackage, PackageContent, PackageFile, PackageInstall, PackageRef, StoreState, StoreView};
use base64::Engine;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Por quanto tempo uma consulta que deu certo vale, e uma que falhou.
const FRESH: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(60);

const CATALOG_FILE: &str = "catalog.json";
const RECORD_FILE: &str = "package.json";
const FILES: &str = "files";
const MEDIA: &str = ".media";

/// Baixa um endereço até um tamanho. Trocado nos testes.
type Fetch = Arc<dyn Fn(String, usize) -> BoxFuture<'static, anyhow::Result<Vec<u8>>> + Send + Sync>;
type Files = BTreeMap<String, Vec<u8>>;

/// Um pacote baixado e conferido.
struct Received {
    /// Só os arquivos que algum item usa.
    files: Files,
    /// Os textos do que vira algo do usuário, pelo item.
    texts: BTreeMap<String, Texts>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("pacote não encontrado: {0}")]
    NotFound(String),
    /// O que a pessoa viu não é mais o que o catálogo diz, ou não serve neste app.
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Disk(String),
}

type Result<T, E = StoreError> = std::result::Result<T, E>;

fn disk(what: &str) -> impl FnOnce(std::io::Error) -> StoreError {
    let what = what.to_owned();
    move |e| StoreError::Disk(format!("{what}: {e}"))
}

/// De onde vem o catálogo.
#[derive(Debug, Clone)]
struct Source {
    /// `None` com `AV_STORE_URL=0`.
    url: Option<String>,
    keys: Vec<String>,
}

impl Source {
    fn from_env() -> Self {
        let read = |name| std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let keys = catalog::PUBLIC_KEYS.iter().map(|key| (*key).to_owned()).chain(read("AV_STORE_KEY")).collect();
        match read("AV_STORE_URL") {
            Some(url) if url == "0" => Self { url: None, keys },
            Some(url) => Self { url: Some(url), keys },
            None => Self { url: Some(catalog::URL.into()), keys },
        }
    }

    fn state(&self) -> StoreState {
        match self.url {
            None => StoreState::Off,
            Some(_) if self.keys.is_empty() => StoreState::Unpublished,
            Some(_) => StoreState::Ready,
        }
    }

    fn open(&self, stored: &StoredCatalog) -> std::result::Result<Catalog, packages::PackageError> {
        Catalog::open(stored.index.as_bytes(), &stored.signature, &self.keys.iter().map(String::as_str).collect::<Vec<_>>())
    }
}

/// O último catálogo conferido, num arquivo só: o índice e a assinatura nunca se separam.
#[derive(Serialize, Deserialize)]
struct StoredCatalog {
    index: String,
    signature: String,
}

/// O catálogo em memória e a última consulta.
#[derive(Default)]
struct Known {
    /// O arquivo já foi lido nesta execução.
    loaded: bool,
    catalog: Option<Arc<Catalog>>,
    checked: Option<(Instant, DateTime<Utc>)>,
    error: Option<String>,
}

pub(crate) struct Packages {
    /// `None` com o banco em memória.
    dir: Option<PathBuf>,
    source: Source,
    app: semver::Version,
    fetch: Fetch,
    /// Quem cuida dos plugins. `None` nos testes que só têm aparência.
    plugins: Option<Plugins>,
    /// Quem cuida das conexões, skills, presets e workflows. `None` nos mesmos testes.
    library: Option<Library>,
    known: tokio::sync::Mutex<Known>,
    /// Uma instalação ou remoção por vez.
    changing: tokio::sync::Mutex<()>,
}

impl Packages {
    pub(crate) fn from_env(db: &Path, plugins: Plugins, library: Library) -> Arc<Self> {
        let fetch: Fetch = Arc::new(|url, max| {
            // O prazo é do pedido inteiro: um pacote grande numa conexão lenta (100 kB/s) ainda cabe nele.
            let timeout = TIMEOUT + Duration::from_secs(max as u64 / 100_000);
            Box::pin(async move { crate::update::fetch(&url, max, timeout, |_, _| {}).await })
        });
        let app = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("a versão do workspace");
        Arc::new(Self::new(crate::token::sibling(db, "packages"), Source::from_env(), app, fetch, Some(plugins), Some(library)))
    }

    fn new(dir: Option<PathBuf>, source: Source, app: semver::Version, fetch: Fetch, plugins: Option<Plugins>, library: Option<Library>) -> Self {
        Self { dir, source, app, fetch, plugins, library, known: Default::default(), changing: Default::default() }
    }

    fn dir(&self) -> Result<PathBuf> {
        self.dir.clone().ok_or_else(|| StoreError::Disk("sem pasta de dados: o banco está em memória".into()))
    }

    /// O catálogo guardado, sem ir à rede.
    async fn stored(&self, known: &mut Known) {
        if known.loaded {
            return;
        }
        known.loaded = true;
        let Some(path) = self.dir.as_ref().map(|dir| dir.join(CATALOG_FILE)) else { return };
        let text = tokio::task::spawn_blocking(move || std::fs::read(path)).await.ok().and_then(Result::ok);
        let Some(stored) = text.and_then(|text| serde_json::from_slice::<StoredCatalog>(&text).ok()) else { return };
        match self.source.open(&stored) {
            Ok(catalog) => known.catalog = Some(Arc::new(catalog)),
            // Uma chave trocada invalida o que estava guardado: a próxima consulta baixa de novo.
            Err(e) => tracing::info!("loja: o catálogo guardado não vale mais: {e}"),
        }
    }

    async fn download(&self, url: &str, last: Option<u64>) -> anyhow::Result<(StoredCatalog, Catalog)> {
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("o catálogo não é texto"));
        let index = text((self.fetch)(url.to_owned(), MAX_INDEX_BYTES).await?)?;
        let signature = text((self.fetch)(format!("{url}.minisig"), MAX_SIGNATURE_BYTES).await?)?;
        let stored = StoredCatalog { index, signature };
        let catalog = self.source.open(&stored)?;
        anyhow::ensure!(last.is_none_or(|last| catalog.sequence >= last), "o catálogo recebido é mais antigo que o que este app já tinha");
        Ok((stored, catalog))
    }

    /// Consulta a loja se preciso. A trava atravessa a consulta: várias janelas perguntando juntas fazem um pedido só.
    async fn catalog(&self, refresh: bool) -> tokio::sync::MutexGuard<'_, Known> {
        let mut known = self.known.lock().await;
        self.stored(&mut known).await;
        let fresh = known.checked.is_some_and(|(at, _)| at.elapsed() < if known.error.is_some() { RETRY } else { FRESH });
        if self.source.state() != StoreState::Ready || (fresh && !refresh) {
            return known;
        }
        let url = self.source.url.clone().unwrap_or_default();
        let downloaded = self.download(&url, known.catalog.as_ref().map(|catalog| catalog.sequence)).await;
        // Só depois da resposta: se quem pediu desistir no meio, a próxima leitura consulta de novo.
        known.checked = Some((Instant::now(), Utc::now()));
        match downloaded {
            Ok((stored, catalog)) => {
                let images: HashSet<String> = catalog.images().map(|(sha256, _)| sha256.to_owned()).collect();
                known.catalog = Some(Arc::new(catalog));
                known.error = None;
                if let Some(dir) = self.dir.clone() {
                    let saved = tokio::task::spawn_blocking(move || {
                        forget_images(&dir, &images);
                        save_catalog(&dir, &stored)
                    })
                    .await;
                    if let Ok(Err(e)) = saved {
                        tracing::warn!("loja: o catálogo não foi guardado: {e}");
                    }
                }
            }
            Err(e) => {
                tracing::info!("loja: {e:#}");
                known.error = Some(format!("{e:#}"));
            }
        }
        known
    }

    pub(crate) async fn view(&self, refresh: bool) -> Result<StoreView> {
        drop(self.catalog(refresh).await);
        let installed = self.installed().await?;
        self.turn_off_revoked(&installed).await;
        self.block_revoked(&installed).await;
        let known = self.known.lock().await;
        let packages = known.catalog.as_ref().map(|catalog| packages::store_packages(&catalog.packages, &catalog.revoked, &installed, &self.app)).unwrap_or_default();
        Ok(StoreView {
            state: self.source.state(),
            collections: known.catalog.as_ref().map(|catalog| shown_collections(&catalog.collections, &packages)).unwrap_or_default(),
            featured: known.catalog.as_ref().map(|catalog| shown_featured(&catalog.featured, &packages)).unwrap_or_default(),
            packages,
            generated_at: known.catalog.as_ref().map(|catalog| catalog.generated_at),
            checked_at: known.checked.map(|(_, at)| at),
            error: known.error.clone(),
        })
    }

    /// O pacote que a pessoa viu, se ele ainda é o do catálogo e serve neste app.
    async fn wanted(&self, wanted: &PackageRef) -> Result<CatalogPackage> {
        let known = self.catalog(false).await;
        let package = known.catalog.as_ref().and_then(|catalog| catalog.package(&wanted.id)).ok_or_else(|| StoreError::NotFound(wanted.id.clone()))?;
        if package.latest().sha256 != wanted.sha256 {
            return Err(StoreError::Conflict("a loja tem uma versão mais nova deste pacote: confira de novo antes de instalar".into()));
        }
        let shown = packages::store_packages(std::slice::from_ref(package), &known.catalog.as_ref().expect("lido acima").revoked, &[], &self.app);
        match shown.first() {
            None => Err(StoreError::Conflict("este pacote foi retirado da loja".into())),
            Some(shown) => match &shown.needs_app {
                Some(version) => Err(StoreError::Conflict(format!("este pacote pede o agent-vision {version} ou mais novo"))),
                None => Ok(package.clone()),
            },
        }
    }

    /// Baixa o pacote e confere tudo, sem gravar nada.
    async fn receive(&self, package: &CatalogPackage) -> Result<Received> {
        let latest = package.latest();
        let size = usize::try_from(latest.size).map_err(|_| StoreError::Refused("pacote grande demais".into()))?;
        let bytes = (self.fetch)(latest.url.clone(), size).await.map_err(|e| StoreError::Network(format!("não deu para baixar o pacote: {e:#}")))?;
        let (id, wanted, items) = (package.id.clone(), latest.sha256.clone(), package.items.clone());
        let read = move || {
            if digest(&bytes) != wanted {
                return Err(StoreError::Refused("o pacote recebido não é o do catálogo (SHA-256 diferente): nada foi instalado".into()));
            }
            let mut files = archive::read(&bytes, &id).map_err(StoreError::Refused)?;
            if let Some(plugin) = packages::plugin_of(&items) {
                return Ok(Received { files: plugins::files(plugin, files).map_err(StoreError::Refused)?, texts: BTreeMap::new() });
            }
            if library::owns(&items) {
                return Ok(Received { texts: library::texts(&items, &files).map_err(StoreError::Refused)?, files: Files::new() });
            }
            let used = packages::images(&items, &files).map_err(|e| StoreError::Refused(e.to_string()))?;
            files.retain(|path, _| used.contains_key(path));
            Ok(Received { files, texts: BTreeMap::new() })
        };
        tokio::task::spawn_blocking(read).await.map_err(|e| StoreError::Disk(e.to_string()))?
    }

    /// Uma imagem da vitrine: a do disco, se ela confere, ou a da loja.
    pub(crate) async fn media(&self, sha256: &str) -> Result<Vec<u8>> {
        let size = {
            let mut known = self.known.lock().await;
            self.stored(&mut known).await;
            known.catalog.as_ref().and_then(|catalog| catalog.images().find(|(known, _)| *known == sha256).map(|(_, size)| size))
        };
        // Só passa daqui um resumo que está no catálogo, então ele serve de nome de arquivo.
        let size = size.ok_or_else(|| StoreError::NotFound(sha256.to_owned()))?;
        let path = self.dir.as_ref().map(|dir| dir.join(MEDIA).join(sha256));
        if let Some(path) = path.clone() {
            let (wanted, read) = (sha256.to_owned(), move || std::fs::read(path));
            if let Ok(Ok(bytes)) = tokio::task::spawn_blocking(read).await
                && digest(&bytes) == wanted
            {
                return Ok(bytes);
            }
        }
        let base = self.source.url.as_deref().and_then(|url| url.rsplit_once('/')).ok_or_else(|| StoreError::Network("a loja está desligada".into()))?.0;
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        let bytes = (self.fetch)(format!("{base}/media/{sha256}.webp"), size).await.map_err(|e| StoreError::Network(format!("não deu para baixar a imagem: {e:#}")))?;
        if digest(&bytes) != sha256 || av_core::images::mime(&bytes, av_core::images::Svg::Refuse) != Some("image/webp") {
            return Err(StoreError::Refused("a imagem recebida não é a do catálogo".into()));
        }
        if let Some(path) = path {
            let copy = bytes.clone();
            let saved = tokio::task::spawn_blocking(move || save_image(&path, &copy)).await;
            if let Ok(Err(e)) = saved {
                tracing::warn!("loja: a imagem não foi guardada: {e}");
            }
        }
        Ok(bytes)
    }

    /// O conteúdo de um pacote da loja, para o app mostrar antes de instalar.
    pub(crate) async fn try_out(&self, wanted: &PackageRef) -> Result<PackageContent> {
        let package = self.wanted(wanted).await?;
        if packages::class_of(&package.items) != Some(packages::Class::Look) {
            return Err(StoreError::Conflict("só o que muda a aparência tem prévia".into()));
        }
        let files = self.receive(&package).await?.files;
        content(InstalledPackage::new(&package, Utc::now()), &files)
    }

    pub(crate) async fn install(&self, wanted: &PackageInstall) -> Result<InstalledPackage> {
        let _one = self.changing.lock().await;
        let dir = self.dir()?;
        let package = self.wanted(&wanted.package()).await?;
        let Received { files, texts } = self.receive(&package).await?;
        if library::owns(&package.items) {
            return self.install_library(&dir, &package, wanted, texts).await;
        }
        if let Some(plugin) = packages::plugin_of(&package.items) {
            return self.install_plugin(&dir, &package, plugin, files).await;
        }
        let record = InstalledPackage::new(&package, Utc::now());
        let saved = record.clone();
        blocking(move || save_package(&dir, &saved, &files)).await?;
        Ok(record)
    }

    pub(crate) async fn remove(&self, id: &str) -> Result<()> {
        let _one = self.changing.lock().await;
        let dir = self.dir()?;
        if let Some(found) = self.installed().await?.into_iter().find(|package| package.id == id) {
            if let Some(plugin) = packages::plugin_of(&found.items) {
                return self.remove_plugin(&dir, id, &plugin.id).await;
            }
            if library::owns(&found.items) {
                return self.remove_library(&dir, found).await;
            }
        }
        let id = id.to_owned();
        blocking(move || {
            if !packages::valid_id(&id) || !dir.join(&id).is_dir() {
                return Err(StoreError::NotFound(id));
            }
            discard(&dir, &id)
        })
        .await
    }

    /// Os pacotes instalados, com o que o catálogo guardado diz de cada versão. Não vai à rede.
    pub(crate) async fn installed(&self) -> Result<Vec<InstalledPackage>> {
        let Some(dir) = self.dir.clone() else { return Ok(Vec::new()) };
        let mut known = self.known.lock().await;
        self.stored(&mut known).await;
        let (plugins, library, catalog) = (self.plugins.clone(), self.library.clone(), known.catalog.clone());
        let mut found = blocking(move || {
            let mut found = list(&dir)?;
            if let Some(library) = library {
                found = library.on_disk(found)?;
            }
            Ok(match plugins {
                Some(plugins) => plugins.on_disk(found, catalog.as_ref().map(|catalog| catalog.packages.as_slice()).unwrap_or_default()),
                None => found,
            })
        })
        .await?;
        if let Some(catalog) = &known.catalog {
            for package in &mut found {
                package.revoked = semver::Version::parse(&package.version).ok().and_then(|version| packages::revocation(&catalog.revoked, &package.id, &version));
            }
        }
        Ok(found)
    }

    pub(crate) async fn content(&self, id: &str) -> Result<PackageContent> {
        let dir = self.dir()?;
        let id = id.to_owned();
        blocking(move || {
            let record = packages::valid_id(&id).then(|| read_record(&dir.join(&id))).flatten().ok_or_else(|| StoreError::NotFound(id.clone()))?;
            let base = dir.join(&id).join(FILES);
            let mut files = Files::new();
            for path in record.items.iter().flat_map(|item| item.files()) {
                let bytes = std::fs::read(base.join(&path)).map_err(disk(&path))?;
                files.insert(path, bytes);
            }
            content(record, &files)
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| StoreError::Disk(format!("interrompido: {e}")))?
}

fn content(package: InstalledPackage, files: &Files) -> Result<PackageContent> {
    let kinds = packages::images(&package.items, files).map_err(|e| StoreError::Refused(e.to_string()))?;
    let files = kinds
        .into_iter()
        .map(|(path, mime)| {
            let data = base64::engine::general_purpose::STANDARD.encode(&files[&path]);
            (path, PackageFile { mime: mime.into(), data })
        })
        .collect();
    Ok(PackageContent { id: package.id, version: package.version, items: package.items, files })
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn save_image(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(path);
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut temp, bytes)?;
    temp.persist(path).map(|_| ()).map_err(|e| e.error)
}

/// Apaga as imagens que o catálogo novo não cita mais.
fn forget_images(dir: &Path, used: &HashSet<String>) {
    for entry in std::fs::read_dir(dir.join(MEDIA)).into_iter().flatten().flatten() {
        if !entry.file_name().to_str().is_some_and(|name| used.contains(name)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Troca o arquivo de uma vez.
fn save_catalog(dir: &Path, stored: &StoredCatalog) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, stored)?;
    temp.persist(dir.join(CATALOG_FILE)).map(|_| ()).map_err(|e| e.error)
}

fn save_package(dir: &Path, record: &InstalledPackage, files: &Files) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(disk("não deu para criar a pasta dos pacotes"))?;
    // Começa por ponto: a lista não a vê, e o que sobrar de uma queda não atrapalha.
    let staging = tempfile::Builder::new().prefix(".novo-").tempdir_in(dir).map_err(disk("não deu para preparar o pacote"))?;
    let base = staging.path().join(FILES);
    for (path, bytes) in files {
        let target = base.join(path);
        std::fs::create_dir_all(target.parent().unwrap_or(&base)).and_then(|()| std::fs::write(&target, bytes)).map_err(disk(path))?;
    }
    // O que muda sem a loja (o catálogo de agora, o que a pessoa editou) é visto a cada leitura, e não guardado.
    let record = InstalledPackage { revoked: None, modified: false, edited: Vec::new(), ..record.clone() };
    let text = serde_json::to_vec_pretty(&record).map_err(|e| StoreError::Disk(e.to_string()))?;
    std::fs::write(staging.path().join(RECORD_FILE), text).map_err(disk(RECORD_FILE))?;
    let target = dir.join(&record.id);
    let old = target.exists().then(|| dir.join(format!(".fora-{}", uuid::Uuid::new_v4())));
    if let Some(old) = &old {
        std::fs::rename(&target, old).map_err(disk("não deu para trocar a versão anterior"))?;
    }
    let staged = staging.keep();
    if let Err(e) = std::fs::rename(&staged, &target) {
        // A versão anterior volta para o lugar.
        if let Some(old) = &old {
            let _ = std::fs::rename(old, &target);
        }
        let _ = std::fs::remove_dir_all(&staged);
        return Err(disk("não deu para pôr o pacote no lugar")(e));
    }
    if let Some(old) = old {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(())
}

/// Sai do lugar de uma vez e só então é apagada.
fn discard(dir: &Path, id: &str) -> Result<()> {
    let gone = dir.join(format!(".fora-{}", uuid::Uuid::new_v4()));
    std::fs::rename(dir.join(id), &gone).map_err(disk("não deu para remover o pacote"))?;
    let _ = std::fs::remove_dir_all(gone);
    Ok(())
}

fn read_record(folder: &Path) -> Option<InstalledPackage> {
    let record: InstalledPackage = serde_json::from_slice(&std::fs::read(folder.join(RECORD_FILE)).ok()?).ok()?;
    let same = folder.file_name().is_some_and(|name| name == record.id.as_str());
    match record.check() {
        Ok(()) if same => Some(InstalledPackage { revoked: None, modified: false, edited: Vec::new(), ..record }),
        checked => {
            tracing::warn!("loja: o pacote em {} foi ignorado: {}", folder.display(), checked.err().unwrap_or_else(|| "o nome da pasta é outro".into()));
            None
        }
    }
}

fn list(dir: &Path) -> Result<Vec<InstalledPackage>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(disk("não deu para ler a pasta dos pacotes")(e)),
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()) && !entry.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|entry| read_record(&entry.path()))
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(found)
}

#[cfg(test)]
mod tests;
