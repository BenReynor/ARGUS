use super::*;

pub fn require_active_guild(state: &AppState) -> Result<String, String> {
    state
        .get_active_guild()
        .ok_or_else(|| "No server selected".to_string())
}

#[tauri::command]
pub async fn start_bot(app: AppHandle, state: State<'_, AppState>) -> Result<BotStatus, String> {
    let st = state.clone();
    let resultado = start_bot_en(app, state).await;
    crate::i18n::localizar_estado(&st, resultado)
}

pub(super) async fn start_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BotStatus, String> {
    let status = conectar_bot(Some(&app), &state, None).await?;
    lanzar_sincronizacion(app, &state);
    Ok(status)
}

/// Sincroniza el servidor activo en segundo plano (si hay uno elegido).
pub(super) fn lanzar_sincronizacion(app: AppHandle, state: &AppState) {
    let (Some(guild_id), Some(bot)) = (state.get_active_guild(), state.get_active_bot()) else {
        return;
    };
    let maps = state.server_maps.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sincronizar_y_guardar(&app, &maps, &bot, &guild_id).await {
            tracing::error!("Falló la sincronización del servidor: {e}");
        }
    });
}

/// Repite la sincronización completa: carga el mapa por REST, lo guarda en
/// `server_maps`, emite `sync-progress` y al terminar `map-updated`.
pub(super) async fn sincronizar_y_guardar(
    app: &AppHandle,
    maps: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, ServerMap>>>,
    bot: &DbBotConfig,
    guild_id: &str,
) -> Result<ServerMap, String> {
    let token = crypto::decrypt(&bot.token_ciphertext)
        .map_err(|e| format!("Error decrypting the token: {e}"))?;
    let mapa = crate::sync::sincronizar_servidor(&token, None, guild_id, |p| {
        crate::sync::emitir_progreso(app, &p)
    })
    .await?;
    maps.lock()
        .unwrap()
        .insert(guild_id.to_string(), mapa.clone());
    if let Err(e) = app.emit(crate::gateway::EVENTO_MAPA, ()) {
        tracing::warn!("No se pudo emitir map-updated: {e}");
    }
    Ok(mapa)
}

/// Botón «Resincronizar mapa»: repite la sincronización completa del servidor
/// activo y devuelve el mapa nuevo.
#[tauri::command]
pub async fn resync_map(app: AppHandle, state: State<'_, AppState>) -> Result<ServerMap, String> {
    let st = state.clone();
    let resultado = resync_map_en(app, state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn resync_map_en(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ServerMap, String> {
    let guild_id = require_active_guild(&state)?;
    let bot = state
        .get_active_bot()
        .ok_or_else(|| "No active bot. Choose one in Settings.".to_string())?;
    let maps = state.server_maps.clone();
    sincronizar_y_guardar(&app, &maps, &bot, &guild_id).await
}

/// Descifra el token del bot activo, lo valida con `GET /users/@me` y deja
/// `bot_status` como conectado con el nombre oficial. Sin procesos externos.
pub(super) async fn conectar_bot(
    app: Option<&AppHandle>,
    state: &AppState,
    base_url: Option<&str>,
) -> Result<BotStatus, String> {
    let active_bot = state.get_active_bot().ok_or("No bot selected")?;

    let token = crypto::decrypt(&active_bot.token_ciphertext)
        .map_err(|e| format!("Error decrypting the token: {}", e))?;

    let resultado = crate::discord::fetch_current_user(&token, base_url).await;
    // El intent de miembros es un aviso, nunca un error: si la aplicación no se
    // puede leer, simplemente no se avisa.
    let warning = match &resultado {
        Ok(_) => crate::discord::fetch_current_application(&token, base_url)
            .await
            .ok()
            .and_then(|a| crate::discord::aviso_intent_miembros(&a)),
        Err(_) => None,
    };
    // Los tests pasan una URL base falsa: sin red real no hay Gateway.
    if let (true, true, Some(app)) = (resultado.is_ok(), base_url.is_none(), app) {
        let pool = db::get_pool(app).await.ok();
        // Suelta (de forma ordenada) la conexión anterior y su lock antes de
        // tomar el lock del bot: solo un propietario por bot.
        detener_conexion(state).await;
        let carpeta = crate::servicio::carpeta_locks(app)?;
        let (mapas, estado, health, app_g, id) = (
            state.server_maps.clone(),
            state.bot_status.clone(),
            state.gateway_health.clone(),
            app.clone(),
            active_bot.id.clone(),
        );
        let conexion = crate::conexion::Conexion::iniciar(&carpeta, &active_bot.id, |parar| {
            *health.lock().unwrap() = Some((id.clone(), false));
            let tarea =
                crate::gateway::lanzar(app_g, token, mapas, estado, pool, id, health.clone());
            crate::conexion::con_parada(tarea, parar)
        });
        match conexion {
            Ok(c) => *state.gateway_task.lock().unwrap() = Some(c),
            Err(e) => {
                let nuevo = {
                    let mut status = state.bot_status.lock().unwrap();
                    status.running = false;
                    status.connected = false;
                    status.last_error = Some(e.clone());
                    status.clone()
                };
                crate::gateway::emitir_estado(app, &nuevo);
                return Err(e);
            }
        }
    }
    let (nuevo, salida) = {
        let mut status = state.bot_status.lock().unwrap();
        match resultado {
            Ok(user) => {
                status.running = true;
                status.connected = true;
                status.bot_name = Some(user.name);
                status.last_error = None;
                status.warning = warning;
                (status.clone(), Ok(status.clone()))
            }
            Err(e) => {
                status.running = false;
                status.connected = false;
                status.bot_name = None;
                status.last_error = Some(e.clone());
                status.warning = None;
                (status.clone(), Err(e))
            }
        }
    };
    if let Some(app) = app {
        crate::gateway::emitir_estado(app, &nuevo);
    }
    salida
}

/// Parada ordenada de la conexión al Gateway (si la hay) y liberación de su lock.
pub async fn detener_conexion(state: &AppState) {
    let conexion = state.gateway_task.lock().unwrap().take();
    *state.gateway_health.lock().unwrap() = None;
    if let Some(c) = conexion {
        c.detener(crate::servicio::ESPERA_PARADA).await;
    }
}

/// Conecta el bot activo desde el proceso sin ventana (mismas comprobaciones y
/// mismo lock que la interfaz).
pub async fn conectar_bot_servicio(app: &AppHandle, state: &AppState) -> Result<BotStatus, String> {
    conectar_bot(Some(app), state, None).await
}

#[tauri::command]
pub async fn stop_bot(app: AppHandle, state: State<'_, AppState>) -> Result<BotStatus, String> {
    let st = state.clone();
    let resultado = stop_bot_en(app, state).await;
    crate::i18n::localizar_estado(&st, resultado)
}

pub(super) async fn stop_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BotStatus, String> {
    detener_conexion(&state).await;
    let nuevo = {
        let mut status = state.bot_status.lock().unwrap();
        status.running = false;
        status.connected = false;
        status.bot_name = None;
        status.clone()
    };
    crate::gateway::emitir_estado(&app, &nuevo);
    Ok(nuevo)
}

#[tauri::command]
pub async fn get_bot_status(state: State<'_, AppState>) -> Result<BotStatus, String> {
    let st = state.clone();
    let resultado = get_bot_status_en(state).await;
    crate::i18n::localizar_estado(&st, resultado)
}

pub(super) async fn get_bot_status_en(state: State<'_, AppState>) -> Result<BotStatus, String> {
    Ok(state.bot_status.lock().unwrap().clone())
}

// Connectors screen: the credential goes in, never comes back out.
#[tauri::command]
pub async fn connector_states(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::conectores::ConnectorState>, String> {
    let st = state.clone();
    let r = async {
        let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
        crate::conectores::states(
            &pool,
            crate::conectores::CATALOGUE,
            &guild_id,
            crate::conectores::now(),
        )
        .await
        .map_err(|e| e.to_string())
    }
    .await;
    crate::i18n::localizar_error(&st, r)
}

#[tauri::command]
pub async fn connect_connector(
    app: AppHandle,
    state: State<'_, AppState>,
    service: String,
    account: String,
    guild_id: String,
    secret: String,
) -> Result<(), String> {
    let st = state.clone();
    let r = async {
        let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
        crate::conectores::connect(
            &pool,
            crate::conectores::CATALOGUE,
            &crate::conectores::FormatOnlyAuthorizer,
            &service,
            &account,
            &guild_id,
            "api_key",
            &secret,
            None,
            crate::conectores::now(),
        )
        .await
        .map_err(|e| e.to_string())
    }
    .await;
    crate::i18n::localizar_error(&st, r)
}

#[tauri::command]
pub async fn disconnect_connector(
    app: AppHandle,
    state: State<'_, AppState>,
    service: String,
    account: String,
    guild_id: String,
) -> Result<bool, String> {
    let st = state.clone();
    let r = async {
        let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
        crate::conectores::disconnect(&pool, &service, &account, &guild_id)
            .await
            .map_err(|e| e.to_string())
    }
    .await;
    crate::i18n::localizar_error(&st, r)
}

// Guild management
#[tauri::command]
pub async fn list_guilds(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<Guild>, String> {
    let st = state.clone();
    let resultado = list_guilds_en(app, state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_guilds_en(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<Guild>, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    let guilds = sincronizar_guilds(&pool, &state, None).await?;
    state.config.lock().unwrap().guilds_cache = guilds.clone();
    Ok(guilds)
}

/// Pide los servidores del bot activo (`GET /users/@me/guilds`), actualiza la
/// tabla `guilds` y devuelve id, nombre e icono.
pub async fn sincronizar_guilds(
    pool: &sqlx::SqlitePool,
    state: &AppState,
    base_url: Option<&str>,
) -> Result<Vec<Guild>, String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let token = crypto::decrypt(&bot.token_ciphertext)
        .map_err(|e| format!("Error decrypting the token: {}", e))?;
    let remotos = crate::discord::fetch_current_user_guilds(&token, base_url).await?;
    let guilds: Vec<Guild> = remotos
        .into_iter()
        .map(|g| Guild {
            id: g.id.to_string(),
            name: g.name,
            icon: g.icon.map(|i| i.to_string()),
            member_count: 0,
            joined_at: None,
        })
        .collect();
    db::replace_guilds(pool, &guilds)
        .await
        .map_err(|e| e.to_string())?;
    Ok(guilds)
}

#[tauri::command]
pub async fn get_active_guild(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let st = state.clone();
    let resultado = get_active_guild_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_active_guild_en(
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    Ok(state.get_active_guild())
}

#[tauri::command]
pub async fn set_active_guild(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = set_active_guild_en(state, guild_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn set_active_guild_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<String, String> {
    state.set_active_guild(&guild_id);
    Ok("Active server changed".to_string())
}

// Channels
#[tauri::command]
pub async fn list_channels(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<Channel>, String> {
    let st = state.clone();
    let resultado = list_channels_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_channels_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<Channel>, String> {
    leer_canales(&state, &guild_id, None).await
}

pub(super) const PERMISO_GESTIONAR_CANALES: &str = "Gestionar canales";

/// Comprueba (sin tocar nada) que el bot activo tiene `permiso` en el servidor;
/// si no, devuelve el error en español sin haber llamado a la acción.
pub async fn exigir_permiso(
    state: &AppState,
    guild_id: &str,
    permiso: &str,
    base_url: Option<&str>,
) -> Result<(), String> {
    let permisos = permisos_del_bot(state, guild_id, base_url).await?;
    if permisos.iter().any(|p| p == permiso) {
        Ok(())
    } else {
        Err(format!("The bot is missing the permission «{permiso}»"))
    }
}

/// Tras cambiar canales, vuelve a leerlos y actualiza el mapa guardado (si hay
/// uno) para que la UI lo vea sin esperar al Gateway. Devuelve `true` si cambió.
pub async fn refrescar_canales_del_mapa(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<bool, String> {
    if state.get_map(guild_id).is_none() {
        return Ok(false);
    }
    let canales = leer_canales(state, guild_id, base_url).await?;
    let mut maps = state.server_maps.lock().unwrap();
    let Some(mapa) = maps.get_mut(guild_id) else {
        return Ok(false);
    };
    mapa.channels = canales;
    crate::mapa::reconstruir_categorias(mapa);
    mapa.last_updated = Utc::now().to_rfc3339();
    Ok(true)
}

pub(super) fn avisar_mapa_actualizado(app: &AppHandle) {
    if let Err(e) = app.emit(crate::gateway::EVENTO_MAPA, ()) {
        tracing::warn!("No se pudo emitir map-updated: {e}");
    }
}

#[tauri::command]
pub async fn create_channel(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    datos: DatosCanal,
) -> Result<Channel, String> {
    let st = state.clone();
    let resultado = create_channel_en(app, state, guild_id, datos).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn create_channel_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    datos: DatosCanal,
) -> Result<Channel, String> {
    let canal = crear_canal(&state, &guild_id, &datos, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(canal)
}

pub async fn crear_canal(
    state: &AppState,
    guild_id: &str,
    datos: &DatosCanal,
    base_url: Option<&str>,
) -> Result<Channel, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_CANALES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    let canal = crate::discord::create_guild_channel(&token, base_url, guild_id, datos).await?;
    if let Err(e) = refrescar_canales_del_mapa(state, guild_id, base_url).await {
        tracing::warn!("Could not refresh channels after accepted change: {}", e);
    }
    Ok(canal)
}

#[tauri::command]
pub async fn update_channel(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    datos: DatosCanal,
) -> Result<Channel, String> {
    let st = state.clone();
    let resultado = update_channel_en(app, state, guild_id, channel_id, datos).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn update_channel_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    datos: DatosCanal,
) -> Result<Channel, String> {
    let canal = editar_canal(&state, &guild_id, &channel_id, &datos, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(canal)
}

pub async fn editar_canal(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    datos: &DatosCanal,
    base_url: Option<&str>,
) -> Result<Channel, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_CANALES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    let canal = crate::discord::update_channel(&token, base_url, channel_id, datos).await?;
    if let Err(e) = refrescar_canales_del_mapa(state, guild_id, base_url).await {
        tracing::warn!("Could not refresh channels after accepted change: {}", e);
    }
    Ok(canal)
}

#[tauri::command]
pub async fn delete_channel(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_channel_en(app, state, guild_id, channel_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_channel_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
) -> Result<String, String> {
    let mensaje = borrar_canal(&state, &guild_id, &channel_id, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

pub async fn borrar_canal(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_CANALES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::delete_channel(&token, base_url, channel_id).await?;
    refrescar_canales_del_mapa(state, guild_id, base_url).await?;
    Ok(format!("Channel {channel_id} deleted"))
}

/// Cada par es (id del canal, nueva posición).
#[tauri::command]
pub async fn reorder_channels(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    positions: Vec<(String, u64)>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = reorder_channels_en(app, state, guild_id, positions).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn reorder_channels_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    positions: Vec<(String, u64)>,
) -> Result<String, String> {
    let mensaje = reordenar_canales(&state, &guild_id, &positions, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

pub async fn reordenar_canales(
    state: &AppState,
    guild_id: &str,
    posiciones: &[(String, u64)],
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_CANALES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::reorder_guild_channels(&token, base_url, guild_id, posiciones).await?;
    refrescar_canales_del_mapa(state, guild_id, base_url).await?;
    Ok(format!("{} channels reordered", posiciones.len()))
}
