//! `/api/machine-grants`: o que a máquina libera, só com o token mestre.

use super::*;

#[tokio::test]
async fn a_maquina_libera_muda_e_tira_um_projeto() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), Some("app".into())).unwrap().id;
    let app = router(manager.clone(), &Config::for_tests());
    let (all, one) = ("/api/machine-grants", format!("/api/machine-grants/{project}"));
    let body = || Some(json!({ "permissions": ["talk", "review", "talk"], "full": false }));

    let (status, answer) = call(&app, Method::GET, all, None).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({ "central": null, "grants": [] })));
    let (status, answer) = call(&app, Method::PUT, &one, body()).await;
    assert_eq!((status, &answer["code"]), (StatusCode::CONFLICT, &json!("not_joined")));

    let central = json!({ "addr": "a:1", "fingerprint": "ab", "id": Uuid::new_v4(), "name": "casa", "joined_at": "2027-01-01T10:00:00Z", "token": "file", "stopped": null });
    manager.set_machine_central(Some(&serde_json::from_value(central.clone()).unwrap())).unwrap();
    let (status, answer) = call(&app, Method::PUT, &one, body()).await;
    let granted = json!({ "project_id": project, "permissions": ["talk", "review"], "full": false });
    assert_eq!((status, &answer), (StatusCode::OK, &granted));
    let (_, answer) = call(&app, Method::GET, all, None).await;
    assert_eq!(answer["central"], json!({ "id": central["id"], "name": "casa" }), "sem endereço nem impressão");
    assert_eq!((&answer["grants"][0]["name"], &answer["grants"][0]["permissions"]), (&json!("app"), &granted["permissions"]));

    // O que falta ou não se conhece não vira liberação.
    for bad in [json!({ "permissions": [] }), json!({ "permissions": ["tudo"], "full": true }), json!({ "permissions": [], "full": true, "read": true })] {
        assert!(call(&app, Method::PUT, &one, Some(bad)).await.0.is_client_error());
    }
    assert_eq!(call(&app, Method::GET, all, None).await.1["grants"][0]["full"], false);
    let other = format!("/api/machine-grants/{}", Uuid::new_v4());
    assert_eq!(call(&app, Method::PUT, &other, body()).await.0, StatusCode::NOT_FOUND);

    let scoped = av_core::secret::random_token();
    manager.create_api_token("leitor", vec!["tasks:read".into()], &crate::routes::tokens::hash(&scoped)).unwrap();
    for token in [None, Some(scoped.as_str())] {
        let (status, _) = call_with(&app, Method::GET, all, None, token).await;
        assert!(status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN, "{status}");
        assert!(!call_with(&app, Method::PUT, &one, body(), token).await.0.is_success());
    }

    assert_eq!(call(&app, Method::DELETE, &one, None).await.0, StatusCode::NO_CONTENT);
    let (status, answer) = call(&app, Method::DELETE, &one, None).await;
    assert_eq!((status, &answer["code"]), (StatusCode::NOT_FOUND, &json!("not_shared")));
}
