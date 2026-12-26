#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use tauri::{
    DragDropEvent, Emitter, Manager, RunEvent, WindowEvent,
    http::{HeaderValue, Request, Response},
};
use tauri_plugin_dialog::DialogExt;

use state::App;

fn main() {
    let app = tauri::Builder::default()
        // 두 번째 실행은 이미 열린 창을 앞으로 가져오고 끝난다. 다른 플러그인보다 먼저 등록해야 한다.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("thumb", |cx, request, reply| {
            let app = cx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<App>();
                let found = state
                    .library()
                    .and_then(|lib| studio_workflow::serve::image(&lib, request.uri().path()));
                reply.respond(match found {
                    Ok(image) if image.bytes.is_empty() => {
                        respond(204, "text/plain", "no-store", vec![])
                    }
                    // 리비전의 내용은 바뀌지 않으므로 오래 보관해도 된다.
                    Ok(image) => {
                        respond(200, image.mime, "max-age=31536000, immutable", image.bytes)
                    }
                    Err(_) => respond(404, "text/plain", "no-store", vec![]),
                });
            });
        })
        .register_asynchronous_uri_scheme_protocol("sound", |cx, request, reply| {
            let app = cx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let found = app
                    .state::<App>()
                    .library()
                    .and_then(|lib| studio_workflow::serve::sound(&lib, request.uri().path()));
                reply.respond(match found {
                    Ok(sound) => respond_part(&request, sound.mime, sound.bytes),
                    Err(_) => respond(404, "text/plain", "no-store", vec![]),
                });
            });
        })
        .register_asynchronous_uri_scheme_protocol("model", |cx, request, reply| {
            let app = cx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let found = app
                    .state::<App>()
                    .library()
                    .and_then(|lib| studio_workflow::serve::model(&lib, request.uri().path()));
                let mut sent = match found {
                    Ok(file) => respond(200, file.mime, "no-store", file.bytes),
                    Err(_) => respond(404, "text/plain", "no-store", vec![]),
                };
                // 화면 코드가 내용을 읽으려면 허락이 있어야 한다. 이 주소는 앱 안에서만 열린다.
                let anyone = HeaderValue::from_static("*");
                sent.headers_mut()
                    .insert("access-control-allow-origin", anyone);
                reply.respond(sent);
            });
        })
        .register_uri_scheme_protocol("preview", |cx, request| {
            let id = request.uri().path().trim_start_matches('/').to_owned();
            match cx.app_handle().state::<App>().preview(&id) {
                Some(png) => respond(200, "image/png", "no-store", png),
                None => respond(404, "text/plain", "no-store", vec![]),
            }
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                // 큰 폴더를 훑는 동안 창이 멈추지 않게 한다.
                let (window, paths) = (window.clone(), paths.clone());
                std::thread::spawn(move || {
                    let picked = window.state::<App>().remember_units(paths);
                    let _ = window.emit("files-dropped", picked);
                });
            }
        })
        .setup(|app| {
            state::start_log(app.handle());
            app.manage(App::new(app.handle()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library_status,
            commands::library_pick,
            commands::library_open,
            commands::library_create,
            commands::settings_get,
            commands::settings_limits,
            commands::service_list,
            commands::service_key_save,
            commands::service_key_remove,
            commands::generate_price,
            commands::generate_start,
            commands::model_download,
            commands::background_remove,
            commands::depth_estimate,
            commands::tool_pick,
            commands::tool_reset,
            commands::project_list,
            commands::project_create,
            commands::project_update,
            commands::pick_files,
            commands::pick_import,
            commands::import_start,
            commands::asset_list,
            commands::asset_get,
            commands::asset_rename,
            commands::asset_delete,
            commands::revision_delete,
            commands::reference_list,
            commands::reference_save,
            commands::reference_delete,
            commands::reference_align,
            commands::reference_check,
            commands::tag_list,
            commands::tag_change,
            commands::source_set,
            commands::license_list,
            commands::license_add,
            commands::license_attach,
            commands::license_detach,
            commands::rights_get,
            commands::preset_list,
            commands::preset_save,
            commands::pipeline_recipe,
            commands::pipeline_preview,
            commands::pipeline_run,
            commands::sheet_info,
            commands::sheet_pack,
            commands::sheet_split,
            commands::sheet_unfold,
            commands::sheet_aseprite,
            commands::sound_ogg,
            commands::turntable_read,
            commands::turntable_split,
            commands::model_normalize,
            commands::model_drawn,
            commands::model_render,
            commands::svg_raster,
            commands::revision_findings,
            commands::model_check,
            commands::revision_compare,
            commands::revision_decide,
            commands::job_list,
            commands::job_items,
            commands::job_cancel,
            commands::job_retry,
            commands::job_subscribe,
            commands::export_pick,
            commands::export_plan,
            commands::export_run,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            // 실행 중인 작업을 멈추고 기록을 남긴 뒤 끝낸다.
            if matches!(event, RunEvent::Exit)
                && let Some(state) = app.try_state::<App>()
            {
                state.close();
            }
        }),
        Err(e) => {
            tracing::error!(error = %e, "앱을 시작하지 못했습니다");
            std::process::exit(1);
        }
    }
}

/// 재생기가 부분을 요청하면 그 부분만 준다.
fn respond_part(request: &Request<Vec<u8>>, mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    let len = body.len();
    let asked = request.headers().get("range").and_then(|r| r.to_str().ok());
    let mut reply = match asked.and_then(|r| studio_workflow::serve::part(r, len)) {
        Some(part) => {
            let range = format!("bytes {}-{}/{len}", part.start, part.end - 1);
            let mut reply = respond(206, mime, "no-store", body[part].to_vec());
            if let Ok(range) = range.parse() {
                reply.headers_mut().insert("content-range", range);
            }
            reply
        }
        None => respond(200, mime, "no-store", body),
    };
    let accepts = HeaderValue::from_static("bytes");
    reply.headers_mut().insert("accept-ranges", accepts);
    reply
}

fn respond(status: u16, mime: &str, cache: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("content-type", mime)
        .header("cache-control", cache)
        .header("x-content-type-options", "nosniff")
        .body(body)
        .unwrap_or_default()
}

/// 대화상자를 열 때 쓰는 공통 시작점.
fn dialog(app: &tauri::AppHandle) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    let dialog = app.dialog().file();
    match app.get_webview_window("main") {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    }
}
