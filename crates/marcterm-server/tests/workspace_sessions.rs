use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use marcterm_protocol::TabId;
use marcterm_server::api::{ServerState, router};
use marcterm_server::auth::{Auth, random_id};
use marcterm_server::keys::ApiKeys;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(
    application: &Router,
    token: &str,
    session: Option<&str>,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    if let Some(session) = session {
        request = request.header("x-marcterm-session", session);
    }
    let response = application
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        },
    )
}

async fn login(application: &Router, secret: &str) -> String {
    let (status, body) = call(
        application,
        "",
        None,
        "POST",
        "/api/login",
        json!({"api_key": secret}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["token"].as_str().unwrap().into()
}

#[tokio::test]
async fn sessions_isolate_layouts_files_and_terminal_ownership_and_survive_restart() {
    let directory = tempfile::tempdir().unwrap();
    let (_, secret) = ApiKeys::new(directory.path().into())
        .create("Sessions test")
        .unwrap();
    let state = ServerState::new(Auth::new(directory.path().into()), random_id());
    let application = router(state.clone());
    let token = login(&application, &secret).await;
    assert_eq!(
        call(
            &application,
            &token,
            None,
            "GET",
            "/api/workspace/layout",
            Value::Null
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let mut ids = Vec::new();
    for name in ["Work", "Personal"] {
        let (status, body) = call(
            &application,
            &token,
            None,
            "POST",
            "/api/workspaces",
            json!({"name": name}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["name"], name);
        ids.push(body["id"].as_str().unwrap().to_owned());
    }
    let working_directory = tempfile::tempdir().unwrap();
    let (status, terminal) = call(
        &application,
        &token,
        Some(&ids[0]),
        "POST",
        "/api/sessions",
        json!({"cwd": working_directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let terminal_id = terminal["id"].as_str().unwrap();
    let snapshot = json!({
        "started_at": 0, "saved_at": 0, "projects": [], "active_tab": 0,
        "loose_tabs": [{"id": TabId::new(), "custom_title": "Work terminal", "layout": {"Leaf": {"session_id": terminal_id, "cwd": terminal["cwd"]}}, "active_leaf": 0}]
    });
    let (status, layout) = call(
        &application,
        &token,
        Some(&ids[0]),
        "PUT",
        "/api/workspace/layout",
        json!({"revision": 1, "snapshot": snapshot}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        layout["snapshot"]["loose_tabs"][0]["custom_title"],
        "Work terminal"
    );
    assert_eq!(
        call(
            &application,
            &token,
            Some(&ids[0]),
            "PUT",
            "/api/workspace/projects.json",
            json!(["work-project"])
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    let other_token = login(&application, &secret).await;
    let (_, same_layout) = call(
        &application,
        &other_token,
        Some(&ids[0]),
        "GET",
        "/api/workspace/layout",
        Value::Null,
    )
    .await;
    assert_eq!(same_layout, layout);
    let (_, other_layout) = call(
        &application,
        &token,
        Some(&ids[1]),
        "GET",
        "/api/workspace/layout",
        Value::Null,
    )
    .await;
    assert!(other_layout["snapshot"].is_null());
    let (status, _) = call(
        &application,
        &token,
        Some(&ids[1]),
        "PUT",
        "/api/workspace/layout",
        json!({"revision": 0, "snapshot": layout["snapshot"]}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, other_files) = call(
        &application,
        &token,
        Some(&ids[1]),
        "GET",
        "/api/workspace",
        Value::Null,
    )
    .await;
    assert_eq!(other_files, json!({}));
    let (_, terminals) = call(
        &application,
        &token,
        Some(&ids[1]),
        "GET",
        "/api/sessions",
        Value::Null,
    )
    .await;
    assert_eq!(terminals, json!([]));
    assert_eq!(
        call(
            &application,
            &token,
            Some(&ids[1]),
            "GET",
            &format!("/api/sessions/{terminal_id}"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &application,
            &token,
            Some("missing"),
            "GET",
            "/api/workspace/layout",
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = call(
        &application,
        &token,
        Some(&ids[0]),
        "PATCH",
        "/api/workspaces/name",
        json!({"name": "   "}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, renamed) = call(
        &application,
        &other_token,
        Some(&ids[0]),
        "PATCH",
        "/api/workspaces/name",
        json!({"name": "  Release work  "}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["id"], ids[0]);
    assert_eq!(renamed["name"], "Release work");
    state.shutdown().await;
    working_directory.close().unwrap();

    let restarted = ServerState::new(Auth::new(directory.path().into()), random_id());
    restarted.restore_workspaces().await.unwrap();
    let application = router(restarted.clone());
    let token = login(&application, &secret).await;
    let (_, sessions) = call(
        &application,
        &token,
        None,
        "GET",
        "/api/workspaces",
        Value::Null,
    )
    .await;
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    for (id, name) in ids.iter().zip(["Release work", "Personal"]) {
        assert!(
            sessions
                .iter()
                .any(|session| session["id"] == *id && session["name"] == name)
        );
    }
    let (_, recovered) = call(
        &application,
        &token,
        Some(&ids[0]),
        "GET",
        "/api/workspace/layout",
        Value::Null,
    )
    .await;
    assert_eq!(
        recovered["snapshot"]["loose_tabs"][0]["custom_title"],
        "Work terminal"
    );
    let (_, terminals) = call(
        &application,
        &token,
        Some(&ids[0]),
        "GET",
        "/api/sessions",
        Value::Null,
    )
    .await;
    assert_eq!(terminals.as_array().unwrap().len(), 1);
    let default_directory = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    assert_eq!(
        terminals[0]["cwd"],
        json!(default_directory.canonicalize().unwrap())
    );
    assert_eq!(
        recovered["snapshot"]["loose_tabs"][0]["layout"]["Leaf"]["session_id"],
        terminals[0]["id"]
    );
    let (_, files) = call(
        &application,
        &token,
        Some(&ids[0]),
        "GET",
        "/api/workspace",
        Value::Null,
    )
    .await;
    assert_eq!(files["projects.json"], json!(["work-project"]));

    let restored_id = terminals[0]["id"].as_str().unwrap();
    assert_ne!(restored_id, terminal_id);
    let restore = || {
        call(
            &application,
            &token,
            Some(&ids[0]),
            "POST",
            "/api/sessions",
            json!({"restore_session_id": terminal_id}),
        )
    };
    let (first, second) = tokio::join!(restore(), restore());
    for (status, body) in [first, second] {
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["id"], restored_id);
    }
    assert_eq!(restarted.sessions.lock().await.len(), 1);

    let terminal = restarted
        .sessions
        .lock()
        .await
        .get(restored_id)
        .cloned()
        .unwrap();
    let (status, _) = call(
        &application,
        &token,
        Some(&ids[0]),
        "DELETE",
        "/api/workspaces",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!restarted.sessions.lock().await.contains_key(restored_id));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !terminal.info().unwrap().exited {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        !directory
            .path()
            .join("session-workspaces")
            .join(&ids[0])
            .exists()
    );
    let (status, _) = call(
        &application,
        &token,
        Some(&ids[0]),
        "PUT",
        "/api/workspace/projects.json",
        json!([]),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    restarted.shutdown().await;

    let restarted = ServerState::new(Auth::new(directory.path().into()), random_id());
    restarted.restore_workspaces().await.unwrap();
    let application = router(restarted.clone());
    let token = login(&application, &secret).await;
    let (_, sessions) = call(
        &application,
        &token,
        None,
        "GET",
        "/api/workspaces",
        Value::Null,
    )
    .await;
    assert_eq!(sessions.as_array().unwrap().len(), 1);
    assert_eq!(sessions[0]["id"], ids[1]);
    restarted.shutdown().await;
}

#[tokio::test]
async fn corrupt_workspace_layout_prevents_startup_without_overwriting_it() {
    let directory = tempfile::tempdir().unwrap();
    let state = ServerState::new(Auth::new(directory.path().into()), random_id());
    let session = state
        .create_workspace_session("Corrupt test")
        .await
        .unwrap();
    let layout = directory
        .path()
        .join("session-workspaces")
        .join(session.id)
        .join("layout.json");
    std::fs::write(&layout, "broken").unwrap();

    let restarted = ServerState::new(Auth::new(directory.path().into()), random_id());
    assert!(restarted.restore_workspaces().await.is_err());
    assert_eq!(std::fs::read_to_string(layout).unwrap(), "broken");
}

#[cfg(unix)]
#[tokio::test]
async fn failed_layout_commit_cleans_up_the_uncommitted_terminal() {
    let directory = tempfile::tempdir().unwrap();
    let (_, secret) = ApiKeys::new(directory.path().into())
        .create("Layout commit test")
        .unwrap();
    let state = ServerState::new(Auth::new(directory.path().into()), random_id());
    let session = state
        .create_workspace_session("Layout commit test")
        .await
        .unwrap();
    std::fs::create_dir(
        directory
            .path()
            .join("session-workspaces")
            .join(&session.id)
            .join("layout.json"),
    )
    .unwrap();
    let application = router(state.clone());
    let token = login(&application, &secret).await;
    let (status, _) = call(
        &application,
        &token,
        Some(&session.id),
        "POST",
        "/api/sessions",
        json!({"command": ["/bin/sh"]}),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(state.sessions.lock().await.is_empty());
    let (status, terminals) = call(
        &application,
        &token,
        Some(&session.id),
        "GET",
        "/api/sessions",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(terminals, json!([]));
    state.shutdown().await;
}

#[tokio::test]
async fn can_save_more_than_thirty_two_workspaces() {
    let directory = tempfile::tempdir().unwrap();
    let state = ServerState::new(Auth::new(directory.path().into()), random_id());
    for index in 0..33 {
        state
            .create_workspace_session(&format!("Workspace {index}"))
            .await
            .unwrap();
    }
    assert_eq!(
        std::fs::read_dir(directory.path().join("session-workspaces"))
            .unwrap()
            .count(),
        33
    );
}
