//! Controles del reproductor de PC (mpv) y manejo de la ventana transparente que flota encima.

use crate::player::mpv::{get_player_status, send_mpv_ipc, stop_mpv_player, PlayerStatus};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Window;

/// true mientras hay un reproductor MPV de escritorio abierto
pub(crate) static PC_PLAYER_ACTIVE: AtomicBool = AtomicBool::new(false);
/// true si el usuario pasó del modo pantalla completa al modo ventana
pub(crate) static PC_WINDOWED: AtomicBool = AtomicBool::new(false);
/// true cuando la ventana transparente ya es "hija" (owned) de la ventana de MPV
pub(crate) static PC_LINKED: AtomicBool = AtomicBool::new(false);

#[cfg(all(windows, target_pointer_width = "64"))]
#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
}

/// Convierte la ventana transparente en ventana "propiedad" de MPV (Windows):
/// siempre queda encima de MPV, se minimiza, se restaura y se oculta junto con él.
pub(crate) async fn link_overlay_to_mpv(window: &Window) -> bool {
    #[cfg(all(windows, target_pointer_width = "64"))]
    {
        for _ in 0..40 {
            if let Ok(v) = send_mpv_ipc(json!({ "command": ["get_property", "window-id"] })).await {
                if let Some(id) = v["data"].as_i64() {
                    if id > 0 {
                        if let Ok(h) = window.hwnd() {
                            let overlay = h.0 as isize;
                            unsafe {
                                SetWindowLongPtrW(overlay, -8, id as isize); // GWLP_HWNDPARENT
                            }
                            let _ = window.set_always_on_top(false);
                            PC_LINKED.store(true, Ordering::SeqCst);
                            return true;
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        false
    }
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    {
        let _ = window;
        false
    }
}

/// Hace que la ventana de MPV ocupe exactamente el mismo rectángulo que la ventana transparente de Tauri
pub(crate) async fn sync_mpv_to_window(window: &Window) {
    #[cfg(not(target_os = "android"))]
    {
        if window.is_minimized().unwrap_or(false) {
            return;
        }
        if let (Ok(pos), Ok(size)) = (window.inner_position(), window.inner_size()) {
            if size.width > 0 && size.height > 0 {
                let geo = format!("{}x{}+{}+{}", size.width, size.height, pos.x, pos.y);
                let _ = send_mpv_ipc(json!({ "command": ["set_property", "geometry", geo] })).await;
            }
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = window;
    }
}

/// Configura la ventana de Tauri para flotar transparente encima de MPV en escritorio
pub(crate) fn set_osd_window_mode(window: &Window, active: bool) {
    #[cfg(not(target_os = "android"))]
    {
        PC_PLAYER_ACTIVE.store(active, Ordering::SeqCst);
        PC_WINDOWED.store(false, Ordering::SeqCst);
        PC_LINKED.store(false, Ordering::SeqCst);
        if active {
            let _ = window.set_decorations(false);
            let _ = window.set_fullscreen(true);
            let _ = window.set_always_on_top(true);
            // Un solo botón en la barra de tareas mientras se reproduce (queda el de MPV)
            let _ = window.set_skip_taskbar(true);
            let _ = window.set_focus();
        } else {
            let _ = window.set_skip_taskbar(false);
            let _ = window.set_always_on_top(false);
            let _ = window.set_fullscreen(false);
            let _ = window.set_decorations(true);
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = (window, active);
    }
}

#[tauri::command]
pub async fn mpv_status() -> Result<PlayerStatus, String> {
    get_player_status().await
}

#[tauri::command]
pub async fn mpv_toggle_pause() -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["cycle", "pause"] })).await?;
    Ok(())
}

#[tauri::command]
pub async fn mpv_seek(seconds: f64) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["seek", seconds, "absolute"] })).await?;
    Ok(())
}

#[tauri::command]
pub async fn mpv_seek_relative(offset: f64) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["seek", offset, "relative"] })).await?;
    Ok(())
}

/// Vincula la ventana transparente con la de MPV (se llama al abrir el reproductor)
#[tauri::command]
pub async fn pc_player_link(window: Window) -> Result<bool, String> {
    let ok = link_overlay_to_mpv(&window).await;
    #[cfg(not(target_os = "android"))]
    {
        // Primera carga: Windows a veces deja la barra de tareas encima. Se reafirma pantalla completa y foco.
        if ok && !PC_WINDOWED.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let _ = send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", true] })).await;
            let _ = window.set_fullscreen(false);
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let _ = window.set_fullscreen(true);
            let _ = window.set_focus();
        }
    }
    Ok(ok)
}

#[tauri::command]
pub async fn mpv_set_volume(volume: f64) -> Result<(), String> {
    let v = volume.clamp(0.0, 130.0);
    send_mpv_ipc(json!({ "command": ["set_property", "volume", v] })).await?;
    Ok(())
}

#[tauri::command]
pub async fn mpv_set_mute(mute: bool) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["set_property", "mute", mute] })).await?;
    Ok(())
}

#[tauri::command]
pub async fn mpv_set_speed(speed: f64) -> Result<(), String> {
    let sp = speed.clamp(0.25, 4.0);
    send_mpv_ipc(json!({ "command": ["set_property", "speed", sp] })).await?;
    Ok(())
}

/// Controla la ventana del reproductor en PC: "fullscreen", "windowed", "minimize" o "drag"
#[tauri::command]
pub async fn pc_player_window(window: Window, mode: String) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        match mode.as_str() {
            "fullscreen" => {
                PC_WINDOWED.store(false, Ordering::SeqCst);
                let _ = window.set_fullscreen(true);
                let _ = window.set_always_on_top(true);
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", true] })).await;
            }
            "windowed" => {
                PC_WINDOWED.store(true, Ordering::SeqCst);
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", false] })).await;
                let _ = window.set_fullscreen(false);
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = window.unmaximize();
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = window.set_resizable(true);
                let _ = window.set_size(tauri::LogicalSize::new(1280.0, 720.0));
                let _ = window.center();
                if !PC_LINKED.load(Ordering::SeqCst) {
                    let _ = window.set_always_on_top(true);
                }
                let _ = window.set_focus();
                // Reintenta unos instantes: Windows tarda en aplicar el nuevo tamaño
                for _ in 0..3 {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    sync_mpv_to_window(&window).await;
                }
            }
            "minimize" => {
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "window-minimized", true] }))
                        .await;
                if !PC_LINKED.load(Ordering::SeqCst) {
                    // Sin vínculo con MPV hay que minimizar las dos ventanas por separado
                    let _ = window.set_always_on_top(false);
                    let _ = window.minimize();
                }
            }
            "drag" => {
                if PC_WINDOWED.load(Ordering::SeqCst) {
                    let _ = window.start_dragging();
                }
            }
            _ => {}
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = (window, mode);
    }
    Ok(())
}

#[tauri::command]
pub async fn mpv_set_track(track_type: String, id: i64) -> Result<(), String> {
    let prop = if track_type == "audio" { "aid" } else { "sid" };
    send_mpv_ipc(json!({ "command": ["set_property", prop, id] })).await?;
    Ok(())
}

#[tauri::command]
pub async fn mpv_close_player(window: Window) -> Result<(), String> {
    stop_mpv_player();
    set_osd_window_mode(&window, false);
    Ok(())
}

#[tauri::command]
pub async fn cancel_episode_load(window: Window) -> Result<(), String> {
    crate::player::proxy::cancel_active_proxy();
    crate::subtitles::ai_translator::cancel_active_translations();
    stop_mpv_player();
    set_osd_window_mode(&window, false);
    Ok(())
}
