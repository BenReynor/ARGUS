use super::*;

// Mensajes, invitaciones y webhooks: cada uno exige su permiso antes de llamar.
pub(super) const PERMISO_HISTORIAL: &str = "Leer el historial de mensajes";
pub(super) const PERMISO_MENSAJES: &str = "Gestionar mensajes";
pub(super) const PERMISO_CREAR_INVITACION: &str = "Crear invitaciones";
pub(super) const PERMISO_SERVIDOR: &str = "Gestionar servidor";
pub(super) const PERMISO_WEBHOOKS: &str = "Gestionar webhooks";

#[tauri::command]
pub async fn channel_messages(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
) -> Result<Vec<crate::mensajes::MensajeCanal>, String> {
    let st = state.clone();
    let resultado = channel_messages_en(state, guild_id, channel_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn channel_messages_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
) -> Result<Vec<crate::mensajes::MensajeCanal>, String> {
    leer_mensajes(&state, &guild_id, &channel_id, None).await
}

pub async fn leer_mensajes(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::mensajes::MensajeCanal>, String> {
    exigir_permiso(state, guild_id, PERMISO_HISTORIAL, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::fetch_channel_messages(&token, base_url, channel_id).await
}

/// Historial reciente de un canal (hasta `maximo` mensajes, paginando).
pub async fn leer_historial(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    maximo: usize,
    base_url: Option<&str>,
) -> Result<Vec<crate::mensajes::MensajeCanal>, String> {
    exigir_permiso(state, guild_id, PERMISO_HISTORIAL, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::fetch_channel_history(&token, base_url, channel_id, maximo).await
}

#[tauri::command]
pub async fn delete_message(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_message_en(state, guild_id, channel_id, message_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_message_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    borrar_mensaje(&state, &guild_id, &channel_id, &message_id, None).await
}

pub async fn borrar_mensaje(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    message_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    let sin_permiso = exigir_permiso(state, guild_id, PERMISO_MENSAJES, base_url)
        .await
        .err();
    let token = token_del_bot_activo(state)?;
    match crate::mensajes::delete_message(&token, base_url, channel_id, message_id).await {
        Ok(()) => Ok(format!("Message {message_id} deleted")),
        // Sin «Gestionar mensajes» el bot aún puede borrar sus propios mensajes:
        // se intenta igual y, si Discord lo rechaza, se explica el permiso.
        Err(_) if sin_permiso.is_some() => Err(sin_permiso.unwrap_or_default()),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn bulk_delete_messages(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_ids: Vec<String>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = bulk_delete_messages_en(state, guild_id, channel_id, message_ids).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn bulk_delete_messages_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_ids: Vec<String>,
) -> Result<String, String> {
    borrar_mensajes_en_masa(&state, &guild_id, &channel_id, &message_ids, None).await
}

pub async fn borrar_mensajes_en_masa(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    message_ids: &[String],
    base_url: Option<&str>,
) -> Result<String, String> {
    // Valida antes de gastar llamadas de permisos.
    crate::mensajes::validar_borrado_masivo(message_ids, Utc::now().timestamp_millis())?;
    exigir_permiso(state, guild_id, PERMISO_MENSAJES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    let n =
        crate::mensajes::bulk_delete_messages(&token, base_url, channel_id, message_ids).await?;
    Ok(format!("{n} messages deleted"))
}

#[tauri::command]
pub async fn pin_message(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = pin_message_en(state, guild_id, channel_id, message_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn pin_message_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    fijar_mensaje(&state, &guild_id, &channel_id, &message_id, true, None).await
}

#[tauri::command]
pub async fn unpin_message(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = unpin_message_en(state, guild_id, channel_id, message_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn unpin_message_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    message_id: String,
) -> Result<String, String> {
    fijar_mensaje(&state, &guild_id, &channel_id, &message_id, false, None).await
}

pub async fn fijar_mensaje(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    message_id: &str,
    fijar: bool,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_MENSAJES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::set_pin(&token, base_url, channel_id, message_id, fijar).await?;
    Ok(if fijar {
        format!("Message {message_id} pinned")
    } else {
        format!("Message {message_id} unpinned")
    })
}

#[tauri::command]
pub async fn create_invite(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    max_age: u32,
    max_uses: u32,
) -> Result<crate::mensajes::Invitacion, String> {
    let st = state.clone();
    let resultado = create_invite_en(state, guild_id, channel_id, max_age, max_uses).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn create_invite_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    max_age: u32,
    max_uses: u32,
) -> Result<crate::mensajes::Invitacion, String> {
    crear_invitacion(&state, &guild_id, &channel_id, max_age, max_uses, None).await
}

pub async fn crear_invitacion(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    max_age: u32,
    max_uses: u32,
    base_url: Option<&str>,
) -> Result<crate::mensajes::Invitacion, String> {
    exigir_permiso(state, guild_id, PERMISO_CREAR_INVITACION, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::create_invite(&token, base_url, channel_id, max_age, max_uses).await
}

#[tauri::command]
pub async fn list_invites(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::mensajes::Invitacion>, String> {
    let st = state.clone();
    let resultado = list_invites_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_invites_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::mensajes::Invitacion>, String> {
    leer_invitaciones(&state, &guild_id, None).await
}

pub async fn leer_invitaciones(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::mensajes::Invitacion>, String> {
    exigir_permiso(state, guild_id, PERMISO_SERVIDOR, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::fetch_invites(&token, base_url, guild_id).await
}

#[tauri::command]
pub async fn delete_invite(
    state: State<'_, AppState>,
    guild_id: String,
    code: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_invite_en(state, guild_id, code).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_invite_en(
    state: State<'_, AppState>,
    guild_id: String,
    code: String,
) -> Result<String, String> {
    borrar_invitacion(&state, &guild_id, &code, None).await
}

pub async fn borrar_invitacion(
    state: &AppState,
    guild_id: &str,
    code: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_SERVIDOR, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::delete_invite(&token, base_url, code).await?;
    Ok(format!("Invite {code} deleted"))
}

#[tauri::command]
pub async fn list_webhooks(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::mensajes::Webhook>, String> {
    let st = state.clone();
    let resultado = list_webhooks_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_webhooks_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::mensajes::Webhook>, String> {
    leer_webhooks(&state, &guild_id, None).await
}

pub async fn leer_webhooks(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::mensajes::Webhook>, String> {
    exigir_permiso(state, guild_id, PERMISO_WEBHOOKS, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::fetch_webhooks(&token, base_url, guild_id).await
}

#[tauri::command]
pub async fn create_webhook(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    name: String,
) -> Result<crate::mensajes::Webhook, String> {
    let st = state.clone();
    let resultado = create_webhook_en(state, guild_id, channel_id, name).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn create_webhook_en(
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    name: String,
) -> Result<crate::mensajes::Webhook, String> {
    crear_webhook(&state, &guild_id, &channel_id, &name, None).await
}

pub async fn crear_webhook(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    name: &str,
    base_url: Option<&str>,
) -> Result<crate::mensajes::Webhook, String> {
    exigir_permiso(state, guild_id, PERMISO_WEBHOOKS, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::create_webhook(&token, base_url, channel_id, name).await
}

#[tauri::command]
pub async fn delete_webhook(
    state: State<'_, AppState>,
    guild_id: String,
    webhook_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_webhook_en(state, guild_id, webhook_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_webhook_en(
    state: State<'_, AppState>,
    guild_id: String,
    webhook_id: String,
) -> Result<String, String> {
    borrar_webhook(&state, &guild_id, &webhook_id, None).await
}

pub async fn borrar_webhook(
    state: &AppState,
    guild_id: &str,
    webhook_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_WEBHOOKS, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::mensajes::delete_webhook(&token, base_url, webhook_id).await?;
    Ok(format!("Webhook {webhook_id} deleted"))
}

pub(super) const PERMISO_ENCUESTAS: &str = "Crear encuestas";

/// Crea una encuesta nativa. Con servidor conocido exige «Crear encuestas».
#[allow(clippy::too_many_arguments)]
pub async fn crear_encuesta_en_canal(
    state: &AppState,
    guild_id: Option<&str>,
    channel_id: &str,
    pregunta: &str,
    respuestas: &[crate::encuestas::RespuestaEncuesta],
    horas: u32,
    multiple: bool,
    base_url: Option<&str>,
) -> Result<String, String> {
    // Valida los límites antes de consultar permisos o llamar a Discord.
    crate::encuestas::construir_poll(pregunta, respuestas, horas, multiple)?;
    let token = token_del_bot_activo(state)?;
    if let Some(g) = guild_id {
        exigir_permiso(state, g, PERMISO_ENCUESTAS, base_url).await?;
    }
    let id = crate::encuestas::crear(
        &token, base_url, channel_id, pregunta, respuestas, horas, multiple,
    )
    .await?;
    Ok(format!(
        "Poll created in channel {channel_id} (message {id})"
    ))
}

/// Recuentos por respuesta (lectura).
pub async fn resultados_de_encuesta(
    state: &AppState,
    channel_id: &str,
    message_id: &str,
    base_url: Option<&str>,
) -> Result<serde_json::Value, String> {
    let token = token_del_bot_activo(state)?;
    crate::encuestas::resultados(&token, base_url, channel_id, message_id).await
}

/// Termina una encuesta publicada por el bot.
pub async fn cerrar_encuesta_de_canal(
    state: &AppState,
    channel_id: &str,
    message_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    crate::encuestas::cerrar(&token, base_url, channel_id, message_id).await?;
    Ok(format!("Poll {message_id} closed"))
}

pub(super) const PERMISO_EVENTOS: &str = "Crear/Gestionar eventos";

/// Exige «Crear eventos» o «Gestionar eventos» (basta una de las dos).
pub(super) async fn exigir_permiso_eventos(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<(), String> {
    let permisos = permisos_del_bot(state, guild_id, base_url).await?;
    if permisos
        .iter()
        .any(|p| p == "Crear eventos" || p == "Gestionar eventos")
    {
        Ok(())
    } else {
        Err(format!(
            "The bot is missing the permission «{PERMISO_EVENTOS}»"
        ))
    }
}

/// Lista los eventos programados (lectura).
pub async fn listar_eventos_del_servidor(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<serde_json::Value>, String> {
    let token = token_del_bot_activo(state)?;
    crate::eventos::listar(&token, base_url, guild_id).await
}

pub async fn crear_evento_del_servidor(
    state: &AppState,
    guild_id: &str,
    datos: &crate::eventos::DatosEvento,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso_eventos(state, guild_id, base_url).await?;
    let token = token_del_bot_activo(state)?;
    let id = crate::eventos::crear(&token, base_url, guild_id, datos).await?;
    Ok(format!("Event created (id {id})"))
}

pub async fn editar_evento_del_servidor(
    state: &AppState,
    guild_id: &str,
    event_id: &str,
    datos: &crate::eventos::DatosEvento,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso_eventos(state, guild_id, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::eventos::editar(&token, base_url, guild_id, event_id, datos).await?;
    Ok(format!("Event {event_id} updated"))
}

pub async fn cancelar_evento_del_servidor(
    state: &AppState,
    guild_id: &str,
    event_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso_eventos(state, guild_id, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::eventos::cancelar(&token, base_url, guild_id, event_id).await?;
    Ok(format!("Event {event_id} canceled"))
}
