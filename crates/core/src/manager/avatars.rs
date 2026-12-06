//! Imagens enviadas para avatar de preset ou bot ([`crate::model::Avatar::Image`]).
//!
//! Regras:
//! - Ficam em `<dados>/avatars/<uuid>.<ext>`, ao lado do banco. O nome é sempre o que o daemon gerou: quem
//!   pede uma imagem passa só o `Uuid`, nunca um caminho.
//! - Só PNG, JPEG e WebP, até [`MAX_AVATAR_BYTES`]. **O tipo sai dos bytes** (a assinatura), e o que o cliente
//!   diz precisa bater com ele: um PNG que se diz JPEG, ou um SVG, não entra.
//! - A imagem é imutável: trocar o avatar é enviar outra (o app guarda o id novo). As antigas ficam na pasta;
//!   são pequenas e podem estar num pacote exportado ou num bot.

use std::path::PathBuf;

use uuid::Uuid;

use super::{Manager, ManagerError, Result};

/// Maior imagem de avatar aceita.
pub const MAX_AVATAR_BYTES: usize = 1 << 20;

/// Tipos aceitos e a extensão de cada um.
const TYPES: &[(&str, &str)] = &[("image/png", "png"), ("image/jpeg", "jpg"), ("image/webp", "webp")];

impl Manager {
    /// Troca a pasta das imagens de avatar (a subida usa a pasta ao lado do banco; os testes, outra).
    pub fn set_avatars_dir(&self, dir: PathBuf) {
        *self.inner.avatars_dir.write().unwrap() = dir;
    }

    fn avatars_dir(&self) -> PathBuf {
        self.inner.avatars_dir.read().unwrap().clone()
    }

    /// Guarda uma imagem de avatar e devolve o id. `mime` é o tipo que o cliente diz; precisa ser um dos
    /// aceitos e bater com a assinatura dos bytes.
    pub fn save_avatar(&self, mime: &str, bytes: &[u8]) -> Result<Uuid> {
        if bytes.is_empty() {
            return Err(ManagerError::Invalid("imagem vazia".into()));
        }
        if bytes.len() > MAX_AVATAR_BYTES {
            return Err(ManagerError::Invalid(format!("a imagem passa de {} MiB", MAX_AVATAR_BYTES >> 20)));
        }
        let declared = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let Some(&(kind, ext)) = TYPES.iter().find(|(m, _)| *m == declared) else {
            return Err(ManagerError::Invalid("tipo de imagem não aceito: use PNG, JPEG ou WebP".into()));
        };
        if crate::integrations::image_mime(bytes) != Some(kind) {
            return Err(ManagerError::Invalid("o conteúdo não é a imagem que o tipo diz".into()));
        }
        let dir = self.avatars_dir();
        std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
        let id = Uuid::new_v4();
        std::fs::write(dir.join(format!("{id}.{ext}")), bytes).map_err(anyhow::Error::from)?;
        Ok(id)
    }

    /// Caminho e tipo da imagem de avatar `id`, se ela existir.
    pub fn avatar_file(&self, id: Uuid) -> Option<(PathBuf, &'static str)> {
        let dir = self.avatars_dir();
        TYPES.iter().map(|(mime, ext)| (dir.join(format!("{id}.{ext}")), *mime)).find(|(path, _)| path.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn manager() -> (Manager, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_avatars_dir(dir.path().join("avatars"));
        (mgr, dir)
    }

    #[test]
    fn avatar_guarda_e_acha_pelo_id() {
        let (mgr, _dir) = manager();
        let id = mgr.save_avatar("image/png", PNG).unwrap();
        let (path, mime) = mgr.avatar_file(id).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(std::fs::read(path).unwrap(), PNG);
        assert!(mgr.avatar_file(Uuid::new_v4()).is_none());
    }

    fn input(name: &str, avatar: serde_json::Value) -> crate::model::PresetInput {
        serde_json::from_value(serde_json::json!({ "name": name, "agent": "claude_code", "avatar": avatar })).unwrap()
    }

    #[test]
    fn avatar_do_preset_valida_os_nomes_e_volta_na_leitura() {
        let (mgr, _dir) = manager();
        let preset = mgr.create_preset(input("Coruja", serde_json::json!({ "kind": "art", "id": "owl" }))).unwrap();
        assert_eq!(preset.avatar, Some(crate::model::Avatar::Art { id: "owl".into() }));
        let icon = mgr
            .create_preset(input("Ícone", serde_json::json!({ "kind": "icon", "icon": "git-pull-request", "color": "blue" })))
            .unwrap();
        assert!(matches!(icon.avatar, Some(crate::model::Avatar::Icon { .. })));
        for bad in [
            serde_json::json!({ "kind": "art", "id": "" }),
            serde_json::json!({ "kind": "art", "id": "../x" }),
            serde_json::json!({ "kind": "icon", "icon": "Bot", "color": "blue" }),
            serde_json::json!({ "kind": "icon", "icon": "bot", "color": "a".repeat(33) }),
        ] {
            assert!(matches!(mgr.create_preset(input("Ruim", bad)), Err(ManagerError::Invalid(_))));
        }
        // Sem avatar continua valendo (bancos e pacotes de antes).
        assert_eq!(mgr.create_preset(input("Sem", serde_json::Value::Null)).unwrap().avatar, None);
    }

    #[test]
    fn pacote_leva_o_avatar_e_a_imagem_que_falta_vira_padrao() {
        let (mgr, _dir) = manager();
        let kept = mgr.save_avatar("image/png", PNG).unwrap();
        mgr.create_preset(input("Com imagem", serde_json::json!({ "kind": "image", "id": kept }))).unwrap();
        mgr.create_preset(input("Com arte", serde_json::json!({ "kind": "art", "id": "fox" }))).unwrap();
        let bundle = crate::bundle::export(&mgr).unwrap();
        let mine = |b: &crate::bundle::Bundle, name: &str| {
            b.presets.iter().find(|p| p.input.name == name).and_then(|p| p.input.avatar.clone())
        };
        assert_eq!(mine(&bundle, "Com imagem"), Some(crate::model::Avatar::Image { id: kept }));

        // Em outro banco, sem o arquivo da imagem: o preset fica sem avatar; a arte vai junto.
        let (other, _dir2) = manager();
        crate::bundle::import(&other, bundle).unwrap();
        let presets = other.presets().unwrap();
        let by = |name: &str| presets.iter().find(|p| p.name == name).unwrap().avatar.clone();
        assert_eq!(by("Com imagem"), None);
        assert_eq!(by("Com arte"), Some(crate::model::Avatar::Art { id: "fox".into() }));
    }

    #[test]
    fn avatar_recusa_tipo_errado_vazio_e_grande() {
        let (mgr, _dir) = manager();
        // O tipo declarado precisa bater com os bytes.
        assert!(mgr.save_avatar("image/jpeg", PNG).is_err());
        assert!(mgr.save_avatar("image/svg+xml", b"<svg/>").is_err());
        assert!(mgr.save_avatar("image/gif", b"GIF89a....").is_err());
        assert!(mgr.save_avatar("image/png", b"").is_err());
        let mut big = PNG.to_vec();
        big.resize(MAX_AVATAR_BYTES + 1, 0);
        assert!(mgr.save_avatar("image/png", &big).is_err());
    }
}
