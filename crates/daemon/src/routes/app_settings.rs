//! As preferências da interface e a foto de fundo (`av_core::app_settings`, ADR 0127).
//!
//! Só o token mestre: as rotas não têm linha em `scopes.rs`. O daemon guarda os campos sem interpretá-los; quem os valida é o
//! app. A foto vai em base64 no JSON, com a versão junto, para a janela nunca ligar a versão de uma à imagem de outra.

use axum::extract::{DefaultBodyLimit, State};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Map, Value};

use super::{blocking, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    let photo_limit = av_core::app_settings::MAX_WALLPAPER_BYTES.div_ceil(3) * 4 + 1024;
    Router::new().route("/api/app-settings", get(read).put(change)).route(
        "/api/app-wallpaper",
        get(wallpaper).put(save_wallpaper).delete(remove_wallpaper).layer(DefaultBodyLimit::max(photo_limit)),
    )
}

async fn read(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.app_settings()).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeBody {
    /// Só os campos mudados.
    set: Map<String, Value>,
    /// Só grava os que ainda não existem: a migração do que cada janela guardava.
    #[serde(default)]
    only_if_unset: bool,
}

async fn change(State(s): State<AppState>, Json(body): Json<ChangeBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.change_app_settings(body.set, body.only_if_unset)).await)
}

async fn wallpaper(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.app_wallpaper()).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WallpaperBody {
    data: String,
    #[serde(default)]
    only_if_unset: bool,
}

async fn save_wallpaper(State(s): State<AppState>, Json(body): Json<WallpaperBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.save_app_wallpaper(&body.data, body.only_if_unset)).await)
}

async fn remove_wallpaper(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.remove_app_wallpaper()).await)
}
