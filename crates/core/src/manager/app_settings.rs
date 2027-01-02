//! Guarda as preferências da interface na tabela `settings` e a foto em `<dados>/app-wallpaper` ([`crate::app_settings`]).
//!
//! Cada pedido leva só os campos mudados, e a junção é feita com a trava na mão: duas janelas mudando campos diferentes ficam
//! com as duas mudanças. O nome do arquivo da foto é a versão dela, nunca algo que o cliente diz.

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::app_settings::{AppSettings, AppWallpaper, AppWallpaperSaved, MAX_SETTINGS_BYTES, MAX_WALLPAPER_BYTES};
use crate::model::BusMessage;

const SETTINGS_KEY: &str = "app_settings";
const WALLPAPER_KEY: &str = "app_wallpaper";

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: Option<Uuid>,
    settings: Map<String, Value>,
}

/// A escolha gravada da foto. `mime: None` é "removida", que também vale para as outras janelas.
#[derive(Clone, Serialize, Deserialize)]
struct Photo {
    version: Uuid,
    mime: Option<String>,
}

fn is_field(name: &str) -> bool {
    name.len() <= 64 && name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Manager {
    /// Troca a pasta da foto de fundo (a subida usa a pasta ao lado do banco; os testes, outra).
    pub fn set_app_wallpaper_dir(&self, dir: PathBuf) {
        *self.inner.app_wallpaper_dir.write().unwrap() = dir;
    }

    fn wallpaper_path(&self, version: Uuid) -> PathBuf {
        self.inner.app_wallpaper_dir.read().unwrap().join(version.to_string())
    }

    fn photo(&self) -> Result<Option<Photo>> {
        self.load_setting(WALLPAPER_KEY)
    }

    fn app_settings_state(&self, saved: bool, stored: Stored) -> Result<AppSettings> {
        Ok(AppSettings { saved, settings: stored.settings, version: stored.version, wallpaper: self.photo()?.map(|p| p.version) })
    }

    pub fn app_settings(&self) -> Result<AppSettings> {
        let stored: Stored = self.load_setting(SETTINGS_KEY)?;
        self.app_settings_state(stored.version.is_some(), stored)
    }

    /// Junta os campos de `set` aos gravados. `only_if_unset`: só os que ainda não existem (a migração do que cada janela
    /// guardava, que nunca passa por cima de uma escolha).
    pub fn change_app_settings(&self, set: Map<String, Value>, only_if_unset: bool) -> Result<AppSettings> {
        if let Some(name) = set.keys().find(|name| !is_field(name)) {
            return Err(ManagerError::Invalid(format!("nome de preferência inválido: {name}")));
        }
        let _one = self.inner.saving_app_settings.lock().unwrap_or_else(|p| p.into_inner());
        let mut stored: Stored = self.load_setting(SETTINGS_KEY)?;
        let saved = stored.version.is_some();
        let mut changed = false;
        for (name, value) in set {
            let current = stored.settings.get(&name);
            if current == Some(&value) || (only_if_unset && current.is_some()) {
                continue;
            }
            stored.settings.insert(name, value);
            changed = true;
        }
        if changed {
            let size = serde_json::to_vec(&stored.settings).map_err(anyhow::Error::from)?.len();
            if size > MAX_SETTINGS_BYTES {
                return Err(ManagerError::Invalid(format!("as preferências passam de {} KiB", MAX_SETTINGS_BYTES >> 10)));
            }
            stored.version = Some(Uuid::new_v4());
            self.save_setting(SETTINGS_KEY, &stored)?;
            self.publish(BusMessage::AppSettingsChanged);
        }
        self.app_settings_state(saved, stored)
    }

    pub fn app_wallpaper(&self) -> Result<AppWallpaper> {
        // Com a trava: uma troca no meio apagaria o arquivo que esta leitura vai abrir.
        let _one = self.inner.saving_app_settings.lock().unwrap_or_else(|p| p.into_inner());
        let Some(photo) = self.photo()? else { return Ok(AppWallpaper { version: None, mime: None, data: None }) };
        let data = match &photo.mime {
            None => None,
            Some(_) => match std::fs::read(self.wallpaper_path(photo.version)) {
                Ok(bytes) => Some(STANDARD.encode(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(anyhow::Error::from(e).into()),
            },
        };
        Ok(AppWallpaper { version: Some(photo.version), mime: photo.mime.filter(|_| data.is_some()), data })
    }

    /// Troca a foto pela de `data` (base64 de PNG, JPEG ou WebP). `only_if_unset`: só se ninguém escolheu nem removeu uma.
    pub fn save_app_wallpaper(&self, data: &str, only_if_unset: bool) -> Result<AppWallpaperSaved> {
        let bytes = STANDARD.decode(data).map_err(|_| ManagerError::Invalid("a imagem não está em base64".into()))?;
        if bytes.len() > MAX_WALLPAPER_BYTES {
            return Err(ManagerError::Invalid(format!("a imagem passa de {} MiB", MAX_WALLPAPER_BYTES >> 20)));
        }
        let mime = crate::images::mime(&bytes, crate::images::Svg::Refuse)
            .filter(|mime| ["image/png", "image/jpeg", "image/webp"].contains(mime))
            .ok_or_else(|| ManagerError::Invalid("tipo de imagem não aceito: use PNG, JPEG ou WebP".into()))?;
        self.change_photo(Some((mime, &bytes)), only_if_unset)
    }

    pub fn remove_app_wallpaper(&self) -> Result<AppWallpaperSaved> {
        self.change_photo(None, false)
    }

    fn change_photo(&self, image: Option<(&str, &[u8])>, only_if_unset: bool) -> Result<AppWallpaperSaved> {
        let _one = self.inner.saving_app_settings.lock().unwrap_or_else(|p| p.into_inner());
        let before = self.photo()?;
        if let Some(before) = before.as_ref().filter(|_| only_if_unset) {
            return Ok(AppWallpaperSaved { version: before.version, written: false });
        }
        let photo = Photo { version: Uuid::new_v4(), mime: image.map(|(mime, _)| mime.to_owned()) };
        let path = self.wallpaper_path(photo.version);
        if let Some((_, bytes)) = image {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
            }
            std::fs::write(&path, bytes).map_err(anyhow::Error::from)?;
        }
        if let Err(e) = self.save_setting(WALLPAPER_KEY, &Some(&photo)) {
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        // A antiga só sai depois de a nova valer; se ficar para trás, ninguém mais a cita.
        if let Some(before) = before {
            let _ = std::fs::remove_file(self.wallpaper_path(before.version));
        }
        self.publish(BusMessage::AppSettingsChanged);
        Ok(AppWallpaperSaved { version: photo.version, written: true })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::store::Store;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn manager() -> (Manager, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_app_wallpaper_dir(dir.path().join("app-wallpaper"));
        (mgr, dir)
    }

    fn set(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn app_settings_junta_so_os_campos_mandados_e_guarda_os_que_nao_conhece() {
        let (mgr, _dir) = manager();
        let empty = mgr.app_settings().unwrap();
        assert!(!empty.saved && empty.version.is_none() && empty.settings.is_empty());

        let first = mgr.change_app_settings(set(json!({ "theme": "dark", "campoDoFuturo": { "a": [1] } })), false).unwrap();
        assert!(!first.saved, "antes deste pedido não havia nada");
        let second = mgr.change_app_settings(set(json!({ "accent": "pink" })), false).unwrap();
        assert!(second.saved);
        assert_ne!(first.version, second.version);
        assert_eq!(mgr.app_settings().unwrap().settings, set(json!({ "theme": "dark", "accent": "pink", "campoDoFuturo": { "a": [1] } })));
    }

    #[test]
    fn app_settings_da_migracao_nao_passa_por_cima_do_que_existe() {
        let (mgr, _dir) = manager();
        mgr.change_app_settings(set(json!({ "theme": "dark", "costAlertUsd": null })), false).unwrap();
        let after = mgr.change_app_settings(set(json!({ "theme": "light", "costAlertUsd": 3, "accent": "pink" })), true).unwrap();
        assert_eq!(after.settings, set(json!({ "theme": "dark", "costAlertUsd": null, "accent": "pink" })));
    }

    #[test]
    fn app_settings_sem_mudanca_nao_avisa_nem_troca_a_versao() {
        let (mgr, _dir) = manager();
        assert!(mgr.change_app_settings(Map::new(), true).unwrap().version.is_none(), "pedido vazio não cria nada");
        let version = mgr.change_app_settings(set(json!({ "theme": "dark" })), false).unwrap().version;
        let mut bus = mgr.subscribe();
        assert_eq!(mgr.change_app_settings(set(json!({ "theme": "dark" })), false).unwrap().version, version);
        assert!(bus.try_recv().is_err());
        mgr.change_app_settings(set(json!({ "theme": "light" })), false).unwrap();
        assert!(matches!(bus.try_recv(), Ok(BusMessage::AppSettingsChanged)));
    }

    #[test]
    fn app_settings_recusa_nome_estranho_e_tamanho_demais_sem_gravar() {
        let (mgr, _dir) = manager();
        for bad in [json!({ "": 1 }), json!({ "a b": 1 }), json!({ "1a": 1 }), json!({ "theme": "dark", "x".repeat(65): 1 })] {
            assert!(matches!(mgr.change_app_settings(set(bad), false), Err(ManagerError::Invalid(_))));
        }
        let big = json!({ "fileAssociations": "a".repeat(MAX_SETTINGS_BYTES) });
        assert!(matches!(mgr.change_app_settings(set(big), false), Err(ManagerError::Invalid(_))));
        assert!(!mgr.app_settings().unwrap().saved);
    }

    #[test]
    fn app_settings_de_varias_janelas_ao_mesmo_tempo_ficam_todas() {
        let (mgr, _dir) = manager();
        std::thread::scope(|scope| {
            for window in 0..8 {
                let mgr = &mgr;
                scope.spawn(move || {
                    for round in 0..10 {
                        mgr.change_app_settings(set(json!({ format!("w{window}_{round}"): round })), false).unwrap();
                    }
                });
            }
        });
        assert_eq!(mgr.app_settings().unwrap().settings.len(), 80);
    }

    #[test]
    fn app_wallpaper_troca_remove_e_respeita_a_escolha_na_migracao() {
        let (mgr, dir) = manager();
        assert_eq!(mgr.app_wallpaper().unwrap(), AppWallpaper { version: None, mime: None, data: None });
        let data = STANDARD.encode(PNG);
        let first = mgr.save_app_wallpaper(&data, true).unwrap();
        assert!(first.written);
        let read = mgr.app_wallpaper().unwrap();
        assert_eq!((read.version, read.mime.as_deref(), read.data.as_deref()), (Some(first.version), Some("image/png"), Some(&*data)));
        assert_eq!(mgr.app_settings().unwrap().wallpaper, Some(first.version));

        // Outra janela com uma foto antiga não troca a escolhida.
        assert_eq!(mgr.save_app_wallpaper(&data, true).unwrap(), AppWallpaperSaved { version: first.version, written: false });
        let second = mgr.save_app_wallpaper(&data, false).unwrap();
        assert_ne!(first.version, second.version);
        let files = || std::fs::read_dir(dir.path().join("app-wallpaper")).unwrap().count();
        assert_eq!(files(), 1, "a antiga sai do disco");

        // Removida também é uma escolha.
        let removed = mgr.remove_app_wallpaper().unwrap();
        assert_eq!(files(), 0);
        assert_eq!(mgr.app_wallpaper().unwrap(), AppWallpaper { version: Some(removed.version), mime: None, data: None });
        assert!(!mgr.save_app_wallpaper(&data, true).unwrap().written);
    }

    #[test]
    fn app_wallpaper_recusa_o_que_nao_e_foto_e_aguenta_o_arquivo_apagado() {
        let (mgr, dir) = manager();
        for bad in [String::new(), "não é base64".into(), STANDARD.encode(b"<svg/>"), STANDARD.encode(vec![0u8; MAX_WALLPAPER_BYTES + 1])] {
            assert!(matches!(mgr.save_app_wallpaper(&bad, false), Err(ManagerError::Invalid(_))));
        }
        let saved = mgr.save_app_wallpaper(&STANDARD.encode(PNG), false).unwrap();
        std::fs::remove_dir_all(dir.path().join("app-wallpaper")).unwrap();
        assert_eq!(mgr.app_wallpaper().unwrap(), AppWallpaper { version: Some(saved.version), mime: None, data: None });
    }
}
