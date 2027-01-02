//! Preferências da interface e foto de fundo.

use super::*;

fn app() -> (Router, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
    manager.set_app_wallpaper_dir(dir.path().join("app-wallpaper"));
    (router(manager, &Config::for_tests()), dir)
}

#[tokio::test]
async fn app_settings_grava_os_campos_e_a_migracao_so_completa() {
    let (app, _dir) = app();
    let (status, body) = call(&app, Method::GET, "/api/app-settings", None).await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "saved": false, "settings": {}, "version": null, "wallpaper": null })));
    let (status, _) = call(&app, Method::PUT, "/api/app-settings", Some(json!({ "set": { "theme": "dark" } }))).await;
    assert_eq!(status, StatusCode::OK);
    let filled = json!({ "set": { "theme": "light", "accent": "pink" }, "only_if_unset": true });
    let (_, body) = call(&app, Method::PUT, "/api/app-settings", Some(filled)).await;
    assert_eq!(body["saved"], true);
    assert_eq!(body["settings"], json!({ "theme": "dark", "accent": "pink" }));
    let (status, body) = call(&app, Method::PUT, "/api/app-settings", Some(json!({ "set": { "a b": 1 } }))).await;
    assert_eq!((status, &body["code"]), (StatusCode::BAD_REQUEST, &json!("invalid")));
}

#[tokio::test]
async fn app_wallpaper_aceita_foto_maior_que_o_corpo_padrao_e_so_o_token_mestre_alcanca() {
    use base64::Engine as _;
    let (app, _dir) = app();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.resize(av_core::app_settings::MAX_WALLPAPER_BYTES, 0);
    let data = base64::engine::general_purpose::STANDARD.encode(&png);
    let (status, saved) = call(&app, Method::PUT, "/api/app-wallpaper", Some(json!({ "data": data }))).await;
    assert_eq!((status, &saved["written"]), (StatusCode::OK, &json!(true)));
    let (_, read) = call(&app, Method::GET, "/api/app-wallpaper", None).await;
    assert_eq!((&read["version"], &read["type"]), (&saved["version"], &json!("image/png")));
    assert!(read["data"] == data.as_str());
    let (_, removed) = call(&app, Method::DELETE, "/api/app-wallpaper", None).await;
    let (_, read) = call(&app, Method::GET, "/api/app-wallpaper", None).await;
    assert_eq!(read, json!({ "version": removed["version"], "type": null, "data": null }));
    for uri in ["/api/app-settings", "/api/app-wallpaper"] {
        assert_eq!(call_with(&app, Method::GET, uri, None, None).await.0, StatusCode::UNAUTHORIZED);
    }
}
