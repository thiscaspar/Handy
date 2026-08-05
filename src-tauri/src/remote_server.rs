use crate::managers::transcription::TranscriptionManager;
use crate::settings::get_settings;
use anyhow::Result;
use log::{error, info, warn};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Arc;
use std::thread;
use crate::managers::model::ModelManager;
use base64::Engine;
use tauri::{AppHandle, Manager};
use tiny_http::{Header, Method, Request, Response, Server};

pub const SERVICE_TYPE: &str = "_handy-stt._tcp.local.";

const MAX_BODY_BYTES: usize = 128 * 1024 * 1024;

/// Spawn the LAN transcription server if the server role is enabled in settings.
/// Non-blocking: the HTTP listener and mDNS advertisement run on their own thread.
pub fn start_if_enabled(app_handle: &AppHandle, transcription: Arc<TranscriptionManager>) {
    let settings = get_settings(app_handle);
    if !settings.stt_server_enabled {
        return;
    }

    let port = settings.stt_server_port;
    let instance = if settings.stt_server_name.trim().is_empty() {
        hostname()
    } else {
        settings.stt_server_name.trim().to_string()
    };
    let app = app_handle.clone();

    thread::spawn(move || {
        if let Err(e) = serve(app, transcription, port, instance) {
            error!("STT server stopped: {}", e);
        }
    });
}

fn serve(
    app: AppHandle,
    transcription: Arc<TranscriptionManager>,
    port: u16,
    instance: String,
) -> Result<()> {
    warm_model(&app, &transcription);

    let backend = transcription
        .current_backend()
        .unwrap_or_else(|| "unknown".to_string());
    let model = get_settings(&app).selected_model;

    let _mdns = advertise(&instance, port, &model, &backend)
        .map_err(|e| {
            warn!("mDNS advertisement failed (server still reachable by IP): {}", e);
            e
        })
        .ok();

    let server = Server::http(("0.0.0.0", port))
        .map_err(|e| anyhow::anyhow!("failed to bind 0.0.0.0:{}: {}", port, e))?;
    info!(
        "STT server '{}' listening on 0.0.0.0:{} (model '{}', backend '{}')",
        instance, port, model, backend
    );

    for mut request in server.incoming_requests() {
        if !authorized(&request, &get_settings(&app).stt_server_password) {
            let unauth = Response::from_string("{\"error\":\"unauthorized\"}")
                .with_status_code(401)
                .with_header(
                    Header::from_bytes(&b"WWW-Authenticate"[..], &b"Basic realm=\"handy\""[..])
                        .expect("static header is valid"),
                );
            let _ = request.respond(unauth);
            continue;
        }

        let is_transcribe =
            request.method() == &Method::Post && request.url().starts_with("/transcribe");
        let is_health =
            request.method() == &Method::Get && request.url().starts_with("/health");

        if is_health {
            let body = serde_json::json!({
                "status": "ok",
                "instance": instance,
                "model": get_settings(&app).selected_model,
                "backend": transcription.current_backend(),
            })
            .to_string();
            let _ = request.respond(json_response(200, body));
            continue;
        }

        // List this server's models (installed + downloadable) so a remote client
        // can see and manage them.
        if request.method() == &Method::Get && request.url().starts_with("/models") {
            let models = app
                .state::<Arc<ModelManager>>()
                .get_available_models();
            let body = serde_json::to_string(&models).unwrap_or_else(|_| "[]".to_string());
            let _ = request.respond(json_response(200, body));
            continue;
        }

        // Switch the server's active model (must already be downloaded). Loads and
        // warms it before replying, so the next transcription is hot.
        if request.method() == &Method::Post && request.url().starts_with("/models/select") {
            match read_json_id(&mut request) {
                Ok(id) => match crate::commands::models::switch_active_model(&app, &id) {
                    Ok(()) => {
                        let _ = transcription.transcribe(vec![0f32; 16_000]);
                        info!("STT server: switched model to '{}'", id);
                        let _ = request.respond(json_response(200, "{\"ok\":true}".to_string()));
                    }
                    Err(e) => {
                        let _ = request.respond(error_response(400, &e));
                    }
                },
                Err(e) => {
                    let _ = request.respond(error_response(400, &e));
                }
            }
            continue;
        }

        // Start a background download of a model on the server. The client polls
        // GET /models for is_downloading / is_downloaded / partial_size.
        if request.method() == &Method::Post && request.url().starts_with("/models/download") {
            match read_json_id(&mut request) {
                Ok(id) => {
                    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = model_manager.download_model(&id).await {
                            warn!("STT server: download '{}' failed: {}", id, e);
                        }
                    });
                    let _ = request.respond(json_response(200, "{\"ok\":true}".to_string()));
                }
                Err(e) => {
                    let _ = request.respond(error_response(400, &e));
                }
            }
            continue;
        }

        // Delete a downloaded model on the server. Refuses the active model so a
        // remote client can't strand the server with no usable model.
        if request.method() == &Method::Post && request.url().starts_with("/models/delete") {
            match read_json_id(&mut request) {
                Ok(id) => {
                    if id == get_settings(&app).selected_model {
                        let _ = request.respond(error_response(
                            400,
                            "cannot delete the active model; select another first",
                        ));
                    } else {
                        match app.state::<Arc<ModelManager>>().delete_model(&id) {
                            Ok(()) => {
                                info!("STT server: deleted model '{}'", id);
                                let _ = request.respond(json_response(200, "{\"ok\":true}".to_string()));
                            }
                            Err(e) => {
                                let _ = request.respond(error_response(400, &e.to_string()));
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = request.respond(error_response(400, &e));
                }
            }
            continue;
        }

        if !is_transcribe {
            let _ = request.respond(Response::from_string("not found").with_status_code(404));
            continue;
        }

        let mut body = Vec::new();
        let limit = request
            .body_length()
            .map(|len| len.min(MAX_BODY_BYTES))
            .unwrap_or(MAX_BODY_BYTES);
        if let Err(e) = request.as_reader().take(limit as u64).read_to_end(&mut body) {
            let _ = request.respond(error_response(400, &format!("failed to read body: {}", e)));
            continue;
        }

        let samples = match decode_wav(&body) {
            Ok(s) => s,
            Err(e) => {
                warn!("STT server: rejecting request: {}", e);
                let _ = request.respond(error_response(400, &e.to_string()));
                continue;
            }
        };

        match transcription.transcribe(samples) {
            Ok(text) => {
                let body = serde_json::json!({ "text": text }).to_string();
                let _ = request.respond(json_response(200, body));
            }
            Err(e) => {
                error!("STT server: transcription failed: {}", e);
                let _ = request.respond(error_response(500, &e.to_string()));
            }
        }
    }

    Ok(())
}

/// Load the selected model and run one throwaway inference so the compute
/// backend (notably Vulkan) compiles its pipelines before the first real
/// request, avoiding a multi-second cold start on that request.
fn warm_model(app: &AppHandle, transcription: &Arc<TranscriptionManager>) {
    let model_id = get_settings(app).selected_model;
    if model_id.is_empty() {
        warn!("STT server: no model selected; requests will fail until one is set");
        return;
    }
    if let Err(e) = transcription.load_model(&model_id) {
        warn!("STT server: failed to preload model '{}': {}", model_id, e);
        return;
    }
    let silence = vec![0f32; 16_000];
    match transcription.transcribe(silence) {
        Ok(_) => info!("STT server: model '{}' warmed", model_id),
        Err(e) => warn!("STT server: warm-up inference failed: {}", e),
    }
}

fn advertise(instance: &str, port: u16, model: &str, backend: &str) -> Result<ServiceDaemon> {
    let daemon = ServiceDaemon::new()?;
    let host_label = sanitize_host_label(instance);
    let host_name = format!("{}.local.", host_label);

    let mut props: HashMap<String, String> = HashMap::new();
    props.insert("model".to_string(), model.to_string());
    props.insert("backend".to_string(), backend.to_string());
    props.insert("v".to_string(), "1".to_string());

    let service = ServiceInfo::new(SERVICE_TYPE, instance, &host_name, "", port, props)?
        .enable_addr_auto();
    daemon.register(service)?;
    info!("STT server: advertising '{}' as {}", instance, SERVICE_TYPE);
    Ok(daemon)
}

/// Decode an incoming WAV (16 kHz, any bit depth, mono/stereo) into the
/// 16 kHz mono f32 buffer the transcription pipeline expects.
fn decode_wav(bytes: &[u8]) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::new(Cursor::new(bytes))
        .map_err(|e| anyhow::anyhow!("invalid WAV: {}", e))?;
    let spec = reader.spec();
    if spec.sample_rate != 16_000 {
        anyhow::bail!("expected 16 kHz WAV, got {} Hz", spec.sample_rate);
    }
    let channels = spec.channels.max(1) as usize;

    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .filter_map(|s| s.ok())
                .map(|s| s as f32 / scale)
                .collect()
        }
        hound::SampleFormat::Float => {
            reader.samples::<f32>().filter_map(|s| s.ok()).collect()
        }
    };

    if channels <= 1 {
        return Ok(interleaved);
    }
    Ok(interleaved
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect())
}

/// HTTP Basic auth check. Open when no password is configured; otherwise the
/// request must carry `Authorization: Basic base64(user:password)` whose password
/// portion matches (username ignored).
fn authorized(request: &Request, password: &str) -> bool {
    if password.is_empty() {
        return true;
    }
    let Some(header) = request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("authorization"))
    else {
        return false;
    };
    let value = header.value.to_string();
    let Some(b64) = value.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
        return false;
    };
    let Ok(creds) = String::from_utf8(decoded) else {
        return false;
    };
    let supplied = creds.splitn(2, ':').nth(1).unwrap_or("");
    constant_time_eq(supplied.as_bytes(), password.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn read_json_id(request: &mut Request) -> std::result::Result<String, String> {
    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY_BYTES as u64)
        .read_to_end(&mut body)
        .map_err(|e| format!("failed to read body: {}", e))?;
    let value: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("invalid json: {}", e))?;
    value
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "missing 'id' field".to_string())
}

fn json_response(status: u16, body: String) -> Response<Cursor<Vec<u8>>> {
    let header = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
        .expect("static header is valid");
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header)
}

fn error_response(status: u16, message: &str) -> Response<Cursor<Vec<u8>>> {
    json_response(status, serde_json::json!({ "error": message }).to_string())
}

fn sanitize_host_label(name: &str) -> String {
    let label: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = label.trim_matches('-');
    if trimmed.is_empty() {
        "handy".to_string()
    } else {
        trimmed.to_string()
    }
}

fn hostname() -> String {
    if let Ok(name) = std::env::var("HOSTNAME") {
        if !name.trim().is_empty() {
            return name.trim().to_string();
        }
    }
    if let Ok(name) = std::fs::read_to_string("/etc/hostname") {
        if !name.trim().is_empty() {
            return name.trim().to_string();
        }
    }
    "handy".to_string()
}
