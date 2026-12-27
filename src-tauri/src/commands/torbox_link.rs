//! Conectar TorBox desde el celular (flujo de "código de dispositivo", pensado para TV).
//!
//! La app pide un código a TorBox, la pantalla muestra un QR y 6 dígitos, el usuario los aprueba
//! en torbox.app desde su celular y la app recibe la clave sola. Así nadie tiene que teclear la
//! clave con el control remoto y la clave no viaja por la red local.
//!
//! La clave recibida NUNCA pasa por JavaScript ni se imprime en logs: se valida y se guarda aquí
//! mismo con `keys::set`. Solo se usa desde la interfaz de Android; en PC no se llama.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::Manager;

const BASE: &str = "https://api.torbox.app/v1/api";
/// Nombre que ve el usuario al aprobar (TorBox solo deja letras y números).
const APP_NAME: &str = "NextAnimeTV";
/// TorBox documenta que el código vale 10 minutos.
const VIGENCIA_SEG: u64 = 600;

struct Pendiente {
    device_code: String,
    vence: Instant,
    /// Token ya recibido pero aún sin guardar (si falló la red al validarlo, se reintenta sin
    /// volver a canjear el código, que TorBox entrega una sola vez).
    token: Option<String>,
}

static PENDIENTE: Mutex<Option<Pendiente>> = Mutex::new(None);

// ───────────────────────── Parte pura (con pruebas) ─────────────────────────

#[derive(Debug, PartialEq)]
enum Sondeo {
    /// El usuario todavía no aprobó (o hay que bajar el ritmo): seguir preguntando.
    Pendiente,
    /// El código ya se canjeó o no sirve: hay que pedir uno nuevo.
    Caducado,
    Token(String),
    Otro(String),
}

fn texto<'a>(v: &'a Value, clave: &str) -> Option<&'a str> {
    v.get(clave).and_then(|x| x.as_str()).filter(|s| !s.is_empty())
}

/// Lee la respuesta de "iniciar": (device_code, datos para la pantalla).
fn leer_inicio(body: &Value) -> Result<(String, Value), String> {
    let data = body.get("data").ok_or("TorBox no devolvió datos del código.")?;
    let device = texto(data, "device_code").ok_or("TorBox no devolvió device_code.")?;
    let code = texto(data, "code").ok_or("TorBox no devolvió el código de 6 dígitos.")?;
    let url = texto(data, "verification_url").ok_or("TorBox no devolvió la dirección de verificación.")?;
    let amable = texto(data, "friendly_verification_url").unwrap_or("");
    Ok((
        device.to_string(),
        json!({
            "code": code,
            "verification_url": url,
            "friendly_url": amable,
            "expira_seg": VIGENCIA_SEG,
        }),
    ))
}

fn codigo_error(body: &Value) -> String {
    texto(body, "error")
        .or_else(|| texto(body, "detail"))
        .unwrap_or("")
        .chars()
        .take(80)
        .collect()
}

fn clasificar_sondeo(status: u16, body: &Value) -> Sondeo {
    if let Some(t) = body
        .get("data")
        .and_then(|d| texto(d, "access_token"))
        .filter(|_| status < 300)
    {
        return Sondeo::Token(t.to_string());
    }
    let err = codigo_error(body);
    if err.contains("DEVICE_CODE_NOT_USED") || status == 429 {
        return Sondeo::Pendiente;
    }
    if err.contains("DEVICE_CODE_USED") || err.contains("EXPIRED") {
        return Sondeo::Caducado;
    }
    Sondeo::Otro(format!("HTTP {} {}", status, err))
}

/// ¿TorBox dice que esa clave no sirve? Solo si lo rechaza de forma clara; otros fallos
/// (404, 5xx) no deben tirar una clave que acaba de aprobar el usuario.
fn clave_rechazada(status: u16, body: &Value) -> bool {
    if status == 401 || status == 403 {
        return true;
    }
    let e = codigo_error(body);
    e.contains("BAD_TOKEN") || e.contains("NO_AUTH")
}

// ───────────────────────── Red ─────────────────────────

fn cliente() -> Result<reqwest::Client, String> {
    crate::build_http_client(15)
}

fn limpiar() {
    if let Ok(mut g) = PENDIENTE.lock() {
        *g = None;
    }
}

/// Pide un código nuevo. Devuelve lo que la pantalla muestra (código, URL, segundos de vigencia).
#[tauri::command]
pub async fn torbox_link_start() -> Result<Value, String> {
    let res = cliente()?
        .get(format!("{}/user/auth/device/start?app={}", BASE, APP_NAME))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() || e.is_connect() {
                "No se pudo conectar con TorBox (sin internet o servicio caído).".to_string()
            } else {
                format!("Error de red con TorBox: {}", e)
            }
        })?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status >= 300 {
        dlog!("[TorBoxLink] inicio falló: HTTP {} {}", status, codigo_error(&body));
        return Err(format!("TorBox respondió HTTP {} al pedir el código.", status));
    }
    let (device_code, pantalla) = leer_inicio(&body)?;
    if let Ok(mut g) = PENDIENTE.lock() {
        *g = Some(Pendiente {
            device_code,
            vence: Instant::now() + Duration::from_secs(VIGENCIA_SEG),
            token: None,
        });
    }
    dlog!("[TorBoxLink] código pedido (vigencia {} s)", VIGENCIA_SEG);
    Ok(pantalla)
}

/// Canjea el código por la clave (una sola vez por código). Red caída → `None` (reintentar).
async fn canjear(device_code: &str) -> Option<Sondeo> {
    let c = cliente().ok()?;
    let url = format!("{}/user/auth/device/token", BASE);
    let mut res = c.post(&url).json(&json!({ "device_code": device_code })).send().await.ok()?;
    // Si TorBox no entendiera el cuerpo JSON, se prueba una vez como formulario.
    if matches!(res.status().as_u16(), 415 | 422) {
        res = c.post(&url).form(&[("device_code", device_code)]).send().await.ok()?;
    }
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    let r = clasificar_sondeo(status, &body);
    match &r {
        Sondeo::Token(_) => dlog!("[TorBoxLink] token recibido"),
        other => dlog!("[TorBoxLink] sondeo: HTTP {} -> {:?}", status, other),
    }
    Some(r)
}

/// Comprueba la clave contra TorBox. `Some(true)` = rechazada; `None` = sin red (reintentar).
async fn rechazada_por_torbox(token: &str) -> Option<bool> {
    let res = cliente()
        .ok()?
        .get(format!("{}/user/me", BASE))
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    dlog!("[TorBoxLink] validación: HTTP {}", status);
    Some(clave_rechazada(status, &body))
}

/// Una consulta. Estados: pending | expired | invalid | ok (con `last4`) | error (con `detail`).
#[tauri::command]
pub async fn torbox_link_poll(app: tauri::AppHandle) -> Result<Value, String> {
    // Copia lo necesario y suelta el candado antes de cualquier espera de red.
    let (device_code, token_guardado) = {
        let mut g = PENDIENTE.lock().map_err(|_| "Estado interno bloqueado.".to_string())?;
        match g.as_ref() {
            None => return Ok(json!({ "state": "expired" })),
            Some(p) if Instant::now() > p.vence => {
                *g = None;
                return Ok(json!({ "state": "expired" }));
            }
            Some(p) => (p.device_code.clone(), p.token.clone()),
        }
    };

    let token = match token_guardado {
        Some(t) => t,
        None => match canjear(&device_code).await {
            None => return Ok(json!({ "state": "pending" })),
            Some(Sondeo::Pendiente) => return Ok(json!({ "state": "pending" })),
            Some(Sondeo::Caducado) => {
                limpiar();
                return Ok(json!({ "state": "expired" }));
            }
            Some(Sondeo::Otro(d)) => {
                limpiar();
                return Ok(json!({ "state": "error", "detail": d }));
            }
            Some(Sondeo::Token(t)) => {
                if let Ok(mut g) = PENDIENTE.lock() {
                    if let Some(p) = g.as_mut() {
                        p.token = Some(t.clone());
                    }
                }
                t
            }
        },
    };

    match rechazada_por_torbox(&token).await {
        None => return Ok(json!({ "state": "pending" })),
        Some(true) => {
            limpiar();
            return Ok(json!({ "state": "invalid" }));
        }
        Some(false) => {}
    }

    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("No se encontró la carpeta de datos: {}", e))?;
    crate::keys::set(&dir, Some(&token), None)?;
    limpiar();
    let st = crate::keys::status();
    Ok(json!({ "state": "ok", "last4": st["torbox"]["last4"] }))
}

/// El usuario cerró el panel: se descarta el código.
#[tauri::command]
pub fn torbox_link_cancel() {
    limpiar();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_respuesta_de_inicio() {
        let b = json!({"success":true,"data":{
            "device_code":"dev123","code":"482917",
            "verification_url":"https://torbox.app/oauth/device?app=NextAnimeTV",
            "friendly_verification_url":"https://tor.box/link"}});
        let (dev, pantalla) = leer_inicio(&b).unwrap();
        assert_eq!(dev, "dev123");
        assert_eq!(pantalla["code"], "482917");
        assert_eq!(pantalla["friendly_url"], "https://tor.box/link");
        assert_eq!(pantalla["expira_seg"], 600);
        assert!(leer_inicio(&json!({"data":{"code":"1"}})).is_err());
        assert!(leer_inicio(&Value::Null).is_err());
    }

    #[test]
    fn clasifica_el_sondeo() {
        let ok = json!({"success":true,"data":{"access_token":"abc","token_type":"Bearer"}});
        assert_eq!(clasificar_sondeo(200, &ok), Sondeo::Token("abc".into()));
        let nada = json!({"success":false,"error":"DEVICE_CODE_NOT_USED"});
        assert_eq!(clasificar_sondeo(400, &nada), Sondeo::Pendiente);
        assert_eq!(clasificar_sondeo(429, &Value::Null), Sondeo::Pendiente);
        let usado = json!({"error":"DEVICE_CODE_USED"});
        assert_eq!(clasificar_sondeo(400, &usado), Sondeo::Caducado);
        assert!(matches!(clasificar_sondeo(500, &Value::Null), Sondeo::Otro(_)));
        // Un token en una respuesta de error no cuenta.
        assert!(matches!(clasificar_sondeo(400, &ok), Sondeo::Otro(_)));
    }

    #[test]
    fn solo_rechaza_si_es_claro() {
        assert!(clave_rechazada(401, &Value::Null));
        assert!(clave_rechazada(200, &json!({"error":"BAD_TOKEN"})));
        assert!(!clave_rechazada(404, &Value::Null));
        assert!(!clave_rechazada(200, &json!({"success":true})));
    }
}
