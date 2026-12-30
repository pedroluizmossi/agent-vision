//! A rede é um mapa de endereços. O catálogo e os pacotes são os do `agent-vision-store`, assinados com a chave de teste do core. O
//! `index-2.json` é o catálogo seguinte: a Neve sobe para 1.1.0, e o Deserto é revogado.

use std::collections::HashMap;
use std::sync::Mutex;

use super::*;

const URL: &str = "https://loja.teste/index.json";
const KEY: &str = include_str!("../../../core/src/packages/fixtures/teste.pub");
const RELEASES: &str = "https://github.com/pedroluizmossi/agent-vision-store/releases/download";

type Net = Arc<Mutex<HashMap<String, Vec<u8>>>>;

struct Shop {
    dir: tempfile::TempDir,
    net: Net,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Shop {
    fn new() -> Self {
        let shop = Self { dir: tempfile::tempdir().unwrap(), net: Net::default(), asked: Default::default() };
        shop.first();
        for (name, bytes) in [("snow", &include_bytes!("fixtures/snow-theme-1.0.0.tar.gz")[..]), ("desert", include_bytes!("fixtures/desert-theme-1.0.0.tar.gz"))] {
            shop.put(&format!("{RELEASES}/{name}-theme-1.0.0/{name}-theme-1.0.0.tar.gz"), bytes);
        }
        shop
    }

    fn put(&self, url: &str, bytes: &[u8]) {
        self.net.lock().unwrap().insert(url.into(), bytes.to_vec());
    }

    fn first(&self) {
        self.put(URL, include_bytes!("../../../core/src/packages/fixtures/index.json"));
        self.put(&format!("{URL}.minisig"), include_bytes!("../../../core/src/packages/fixtures/index.json.minisig"));
    }

    fn second(&self) {
        self.put(URL, include_bytes!("fixtures/index-2.json"));
        self.put(&format!("{URL}.minisig"), include_bytes!("fixtures/index-2.json.minisig"));
    }

    /// Um daemon novo sobre a mesma pasta.
    fn open(&self) -> Packages {
        self.open_with(Source { url: Some(URL.into()), keys: vec![KEY.into()] }, "0.41.0")
    }

    fn open_with(&self, source: Source, app: &str) -> Packages {
        let (net, asked) = (self.net.clone(), self.asked.clone());
        let fetch: Fetch = Arc::new(move |url, max| {
            asked.lock().unwrap().push(url.clone());
            let found = net.lock().unwrap().get(&url).cloned();
            Box::pin(async move { found.filter(|bytes| bytes.len() <= max).ok_or_else(|| anyhow::anyhow!("sem rede")) })
        });
        Packages::new(Some(self.dir.path().join("packages")), source, semver::Version::parse(app).unwrap(), fetch)
    }

    fn folder(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(self.dir.path().join("packages")).map(|entries| entries.flatten().map(|e| e.file_name().into_string().unwrap()).collect()).unwrap_or_default();
        names.sort();
        names
    }
}

async fn seen(packages: &Packages, id: &str) -> PackageRef {
    let view = packages.view(false).await.unwrap();
    let found = view.packages.into_iter().find(|p| p.id == id).unwrap();
    PackageRef { id: found.id, sha256: found.sha256 }
}

#[tokio::test]
async fn instala_usa_sem_rede_e_remove() {
    let shop = Shop::new();
    let packages = shop.open();
    let snow = seen(&packages, "snow-theme").await;
    let record = packages.install(&snow).await.unwrap();
    assert_eq!((record.version.as_str(), record.name.pt.as_str()), ("1.0.0", "Neve"));
    assert_eq!(shop.folder(), ["catalog.json", "snow-theme"]);

    shop.net.lock().unwrap().clear();
    let again = shop.open();
    assert_eq!(again.installed().await.unwrap().len(), 1);
    assert_eq!(again.content("snow-theme").await.unwrap().items, record.items);
    let view = again.view(false).await.unwrap();
    assert!(view.error.unwrap().contains("sem rede"));
    assert_eq!(view.packages.iter().find(|p| p.id == "snow-theme").unwrap().installed.as_deref(), Some("1.0.0"), "o catálogo guardado continua valendo");

    again.remove("snow-theme").await.unwrap();
    assert_eq!(shop.folder(), ["catalog.json"]);
    assert!(matches!(again.remove("snow-theme").await, Err(StoreError::NotFound(_))));
    assert!(matches!(again.remove("../packages").await, Err(StoreError::NotFound(_))));
}

#[tokio::test]
async fn um_byte_trocado_nao_instala_nada() {
    let shop = Shop::new();
    let packages = shop.open();
    let snow = seen(&packages, "snow-theme").await;
    let url = format!("{RELEASES}/snow-theme-1.0.0/snow-theme-1.0.0.tar.gz");
    shop.net.lock().unwrap().get_mut(&url).unwrap()[600] ^= 1;
    assert!(matches!(packages.install(&snow).await, Err(StoreError::Refused(why)) if why.contains("SHA-256")));
    assert!(matches!(packages.try_out(&snow).await, Err(StoreError::Refused(_))));
    assert_eq!(shop.folder(), ["catalog.json"]);
}

#[tokio::test]
async fn experimentar_nao_grava() {
    let shop = Shop::new();
    let packages = shop.open();
    let snow = seen(&packages, "snow-theme").await;
    assert_eq!(packages.try_out(&snow).await.unwrap().version, "1.0.0");
    assert_eq!(shop.folder(), ["catalog.json"]);
}

#[tokio::test]
async fn catalogo_com_outra_chave_ou_mais_antigo_e_recusado() {
    let shop = Shop::new();
    let other = Source { url: Some(URL.into()), keys: vec![include_str!("../../../core/src/packages/fixtures/outra.pub").into()] };
    let view = shop.open_with(other, "0.41.0").view(false).await.unwrap();
    assert!(view.packages.is_empty() && view.error.unwrap().contains("assinatura"));

    shop.second();
    let packages = shop.open();
    assert_eq!(packages.view(true).await.unwrap().error, None);
    shop.first();
    let view = packages.view(true).await.unwrap();
    assert!(view.error.unwrap().contains("mais antigo"));
    assert!(view.packages.iter().any(|p| p.version == "1.1.0"), "fica o que já tinha");
    // Também depois de reiniciar: o número vem do arquivo guardado.
    assert!(shop.open().view(true).await.unwrap().error.unwrap().contains("mais antigo"));
}

#[tokio::test]
async fn o_catalogo_novo_oferece_a_versao_revoga_e_recusa_o_que_ja_mudou() {
    let shop = Shop::new();
    let packages = shop.open();
    let (snow, desert) = (seen(&packages, "snow-theme").await, seen(&packages, "desert-theme").await);
    packages.install(&snow).await.unwrap();
    packages.install(&desert).await.unwrap();
    shop.second();
    let view = packages.view(true).await.unwrap();
    assert!(view.packages.iter().find(|p| p.id == "snow-theme").unwrap().update);
    assert!(matches!(packages.install(&snow).await, Err(StoreError::Conflict(why)) if why.contains("mais nova")));
    assert!(matches!(packages.install(&desert).await, Err(StoreError::Conflict(why)) if why.contains("retirado")));
    let installed = packages.installed().await.unwrap();
    let revoked: Vec<_> = installed.iter().map(|p| (p.id.as_str(), p.revoked.is_some())).collect();
    assert_eq!(revoked, [("desert-theme", true), ("snow-theme", false)]);
    let record = std::fs::read_to_string(shop.dir.path().join("packages/desert-theme/package.json")).unwrap();
    assert!(!record.contains("revoked"), "a revogação vem do catálogo, e não do registro");
}

#[tokio::test]
async fn app_antigo_nao_instala_o_que_nao_entende() {
    let shop = Shop::new();
    let packages = shop.open_with(Source { url: Some(URL.into()), keys: vec![KEY.into()] }, "0.40.0");
    let snow = seen(&packages, "snow-theme").await;
    assert!(matches!(packages.install(&snow).await, Err(StoreError::Conflict(why)) if why.contains("0.41.0")));
}

#[tokio::test]
async fn desligada_ou_sem_chave_ninguem_vai_a_rede() {
    let shop = Shop::new();
    for (source, state) in [
        (Source { url: None, keys: vec![KEY.into()] }, StoreState::Off),
        (Source { url: Some(URL.into()), keys: vec![] }, StoreState::Unpublished),
    ] {
        let view = shop.open_with(source, "0.41.0").view(true).await.unwrap();
        assert_eq!((view.state, view.packages.len(), view.error), (state, 0, None));
    }
    assert!(shop.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_resposta_guardada_evita_outra_consulta() {
    let shop = Shop::new();
    let packages = shop.open();
    for _ in 0..3 {
        packages.view(false).await.unwrap();
    }
    assert_eq!(shop.asked.lock().unwrap().len(), 2, "o índice e a assinatura, uma vez só");
}

#[tokio::test]
async fn registro_estragado_e_sobra_de_queda_ficam_fora_da_lista() {
    let shop = Shop::new();
    let packages = shop.open();
    packages.install(&seen(&packages, "snow-theme").await).await.unwrap();
    let dir = shop.dir.path().join("packages");
    std::fs::create_dir_all(dir.join(".novo-abc/files")).unwrap();
    std::fs::create_dir_all(dir.join("quebrado")).unwrap();
    std::fs::write(dir.join("quebrado/package.json"), "{").unwrap();
    std::fs::rename(dir.join("snow-theme"), dir.join("outro-nome")).unwrap();
    assert!(packages.installed().await.unwrap().is_empty());
    std::fs::rename(dir.join("outro-nome"), dir.join("snow-theme")).unwrap();
    let path = dir.join("snow-theme/package.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(packages.installed().await.unwrap().len(), 1);
    // Editado à mão com algo que sairia do lugar no estilo da página.
    std::fs::write(&path, text.replacen("oklch(", "url(", 1)).unwrap();
    assert!(packages.installed().await.unwrap().is_empty());
}
