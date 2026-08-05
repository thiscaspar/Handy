use crate::managers::model::ModelInfo;
use crate::remote_discovery::{self, RemoteServer};
use crate::settings::{get_settings, write_settings};
use std::time::Duration;
use tauri::AppHandle;

fn normalize_addr(address: &str) -> String {
    if address.contains(':') {
        address.to_string()
    } else {
        format!("{}:51888", address)
    }
}

fn with_auth(req: reqwest::RequestBuilder, password: &str) -> reqwest::RequestBuilder {
    if password.is_empty() {
        req
    } else {
        req.basic_auth("handy", Some(password))
    }
}

async fn post_id(
    address: &str,
    password: &str,
    path: &str,
    id: &str,
    timeout_secs: u64,
) -> Result<(), String> {
    let url = format!("http://{}{}", normalize_addr(address), path);
    let client = reqwest::Client::new();
    let resp = with_auth(
        client.post(&url).timeout(Duration::from_secs(timeout_secs)),
        password,
    )
    .json(&serde_json::json!({ "id": id }))
    .send()
    .await
    .map_err(|e| format!("request to {} failed: {}", url, e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("server returned {}: {}", status, body));
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_remote_servers() -> Vec<RemoteServer> {
    remote_discovery::list()
}

#[tauri::command]
#[specta::specta]
pub fn get_remote_server(app: AppHandle) -> String {
    get_settings(&app).stt_remote_server
}

/// Select the remote Handy server (by its advertised name) to offload
/// transcription to. An empty string means transcribe locally.
#[tauri::command]
#[specta::specta]
pub fn set_remote_server(app: AppHandle, name: String) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.stt_remote_server = name;
    write_settings(&app, settings);
    Ok(())
}

/// Enable/disable the server role. The listener binds at startup, so a change
/// takes effect on the next launch.
#[tauri::command]
#[specta::specta]
pub fn set_stt_server_enabled(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.stt_server_enabled = enabled;
    write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn set_stt_server_port(app: AppHandle, port: u16) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.stt_server_port = port;
    write_settings(&app, settings);
    Ok(())
}

/// List the models on a remote Handy server (installed + downloadable), for the
/// Models tab when a remote server is the selected backend.
#[tauri::command]
#[specta::specta]
pub async fn list_remote_models(
    app: AppHandle,
    address: String,
) -> Result<Vec<ModelInfo>, String> {
    let password = get_settings(&app).stt_remote_password;
    let url = format!("http://{}/models", normalize_addr(&address));
    let client = reqwest::Client::new();
    let resp = with_auth(client.get(&url).timeout(Duration::from_secs(15)), &password)
        .send()
        .await
        .map_err(|e| format!("request to {} failed: {}", url, e))?;
    if !resp.status().is_success() {
        return Err(format!("server returned {}", resp.status()));
    }
    resp.json::<Vec<ModelInfo>>()
        .await
        .map_err(|e| format!("invalid response: {}", e))
}

/// Switch the active model on a remote Handy server (blocks until it is loaded
/// and warmed).
#[tauri::command]
#[specta::specta]
pub async fn select_remote_model(
    app: AppHandle,
    address: String,
    id: String,
) -> Result<(), String> {
    let password = get_settings(&app).stt_remote_password;
    post_id(&address, &password, "/models/select", &id, 180).await
}

/// Start a background download of a model on a remote Handy server. Poll
/// `list_remote_models` for progress.
#[tauri::command]
#[specta::specta]
pub async fn download_remote_model(
    app: AppHandle,
    address: String,
    id: String,
) -> Result<(), String> {
    let password = get_settings(&app).stt_remote_password;
    post_id(&address, &password, "/models/download", &id, 30).await
}

/// Delete a downloaded model on a remote Handy server.
#[tauri::command]
#[specta::specta]
pub async fn delete_remote_model(
    app: AppHandle,
    address: String,
    id: String,
) -> Result<(), String> {
    let password = get_settings(&app).stt_remote_password;
    post_id(&address, &password, "/models/delete", &id, 30).await
}

/// The id of the model the remote Handy server is currently using.
#[tauri::command]
#[specta::specta]
pub async fn get_remote_current_model(
    app: AppHandle,
    address: String,
) -> Result<String, String> {
    let password = get_settings(&app).stt_remote_password;
    let url = format!("http://{}/health", normalize_addr(&address));
    let client = reqwest::Client::new();
    let resp = with_auth(client.get(&url).timeout(Duration::from_secs(10)), &password)
        .send()
        .await
        .map_err(|e| format!("request to {} failed: {}", url, e))?;
    if !resp.status().is_success() {
        return Err(format!("server returned {}", resp.status()));
    }
    let value: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("invalid response: {}", e))?;
    Ok(value
        .get("model")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string())
}

/// Set the client's password for the remote server (empty = none).
#[tauri::command]
#[specta::specta]
pub fn set_remote_password(app: AppHandle, password: String) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.stt_remote_password = password;
    write_settings(&app, settings);
    Ok(())
}

/// Set the server's required password (empty = open). Takes effect immediately
/// for new requests.
#[tauri::command]
#[specta::specta]
pub fn set_stt_server_password(app: AppHandle, password: String) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.stt_server_password = password;
    write_settings(&app, settings);
    Ok(())
}
