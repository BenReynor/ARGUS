use super::*;

pub(super) const PERMISO_GESTIONAR_ROLES: &str = "Gestionar roles";
pub(super) const ERROR_JERARQUIA: &str =
    "That role is above the bot's role: move it up in Server settings → Roles";

/// Orden de un rol en la jerarquía, como lo calcula Discord: gana la posición
/// mayor y, con la misma posición (pasa al crear roles), el ID menor (el más
/// antiguo). Comparar solo `position` rechazaba roles que el bot sí puede tocar.
pub fn rango_rol(r: &Role) -> (i32, std::cmp::Reverse<u64>) {
    (
        r.position,
        std::cmp::Reverse(r.id.parse().unwrap_or(u64::MAX)),
    )
}

/// Rango del rol más alto de un miembro (`None` si solo tiene @everyone).
pub(crate) fn rango_mas_alto(roles: &[Role], m: &Member) -> Option<(i32, std::cmp::Reverse<u64>)> {
    roles
        .iter()
        .filter(|r| m.roles.contains(&r.id))
        .map(rango_rol)
        .max()
}

/// Comprueba la jerarquía: el bot solo puede tocar roles por debajo de su rol
/// más alto. Cada objetivo es (id del rol, posición de destino si se
/// reordena); el destino también debe quedar por debajo. El dueño del servidor
/// no cuenta: quien actúa es el bot.
pub async fn exigir_jerarquia(
    state: &AppState,
    guild_id: &str,
    objetivos: &[(&str, Option<u64>)],
    base_url: Option<&str>,
) -> Result<(), String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let roles = leer_roles(state, guild_id, base_url).await?;
    let miembro = leer_miembro(state, guild_id, &bot.id, base_url).await?;
    let Some(tope) = rango_mas_alto(&roles, &miembro) else {
        return Err(ERROR_JERARQUIA.to_string());
    };
    for (id, nueva) in objetivos {
        let rol = roles
            .iter()
            .find(|r| r.id == *id)
            .ok_or_else(|| format!("Role {id} does not exist on the server"))?;
        if rango_rol(rol) >= tope || nueva.is_some_and(|n| n >= tope.0.max(0) as u64) {
            return Err(ERROR_JERARQUIA.to_string());
        }
    }
    Ok(())
}

pub(super) const ERROR_DUENO: &str = "That cannot be done to the server owner";
pub(super) const ERROR_JERARQUIA_MIEMBRO: &str =
    "That member has a role equal to or above the bot's: move the bot's role up in Server settings → Roles";

/// Comprueba que el bot puede moderar a `user_id`: no es el dueño y su rol más
/// alto queda por debajo del del bot. Con `permitir_ausente`, un usuario que no
/// está en el servidor (p. ej. banear por id) solo pasa la comprobación del dueño.
pub async fn exigir_jerarquia_miembro(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    permitir_ausente: bool,
    base_url: Option<&str>,
) -> Result<(), String> {
    let token = token_del_bot_activo(state)?;
    let dueno = crate::discord::fetch_guild_owner_id(&token, base_url, guild_id).await?;
    if dueno.as_deref() == Some(user_id) {
        return Err(ERROR_DUENO.to_string());
    }
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let objetivo = match leer_miembro(state, guild_id, user_id, base_url).await {
        Ok(m) => m,
        Err(_) if permitir_ausente => return Ok(()),
        Err(e) => return Err(e),
    };
    let roles = leer_roles(state, guild_id, base_url).await?;
    let del_bot = leer_miembro(state, guild_id, &bot.id, base_url).await?;
    // `None` (solo @everyone) queda por debajo de cualquier rol.
    if rango_mas_alto(&roles, &objetivo) >= rango_mas_alto(&roles, &del_bot) {
        return Err(ERROR_JERARQUIA_MIEMBRO.to_string());
    }
    Ok(())
}

/// Datos para que la UI deshabilite la moderación imposible: dueño del servidor
/// y posición del rol más alto del bot.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ContextoModeracion {
    pub owner_id: Option<String>,
    pub bot_id: String,
    pub bot_top_position: i64,
}

#[tauri::command]
pub async fn moderation_context(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<ContextoModeracion, String> {
    let st = state.clone();
    let resultado = moderation_context_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn moderation_context_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<ContextoModeracion, String> {
    let token = token_del_bot_activo(&state)?;
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let owner_id = crate::discord::fetch_guild_owner_id(&token, None, &guild_id).await?;
    let roles = leer_roles(&state, &guild_id, None).await?;
    let del_bot = leer_miembro(&state, &guild_id, &bot.id, None).await?;
    let bot_top_position = roles
        .iter()
        .filter(|r| del_bot.roles.contains(&r.id))
        .map(|r| r.position as i64)
        .max()
        .unwrap_or(0);
    Ok(ContextoModeracion {
        owner_id,
        bot_id: bot.id.clone(),
        bot_top_position,
    })
}

#[tauri::command]
pub async fn kick_member(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = kick_member_en(state, guild_id, user_id, reason).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn kick_member_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
) -> Result<String, String> {
    expulsar_miembro(&state, &guild_id, &user_id, reason.as_deref(), None).await
}

pub async fn expulsar_miembro(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, "Expulsar miembros", base_url).await?;
    exigir_jerarquia_miembro(state, guild_id, user_id, false, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::kick_guild_member(&token, base_url, guild_id, user_id, motivo).await?;
    Ok(format!("User {user_id} kicked"))
}

#[tauri::command]
pub async fn ban_member(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
    delete_message_days: Option<u8>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = ban_member_en(state, guild_id, user_id, reason, delete_message_days).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn ban_member_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
    delete_message_days: Option<u8>,
) -> Result<String, String> {
    banear_miembro(
        &state,
        &guild_id,
        &user_id,
        reason.as_deref(),
        delete_message_days.unwrap_or(0),
        None,
    )
    .await
}

pub async fn banear_miembro(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
    dias: u8,
    base_url: Option<&str>,
) -> Result<String, String> {
    if dias > crate::discord::BAN_DIAS_MAX {
        return Err("The days of messages to delete must be between 0 and 7".to_string());
    }
    exigir_permiso(state, guild_id, "Banear miembros", base_url).await?;
    exigir_jerarquia_miembro(state, guild_id, user_id, true, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::ban_guild_member(&token, base_url, guild_id, user_id, motivo, dias).await?;
    Ok(format!("User {user_id} banned"))
}

#[tauri::command]
pub async fn unban_member(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = unban_member_en(state, guild_id, user_id, reason).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn unban_member_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    reason: Option<String>,
) -> Result<String, String> {
    quitar_ban(&state, &guild_id, &user_id, reason.as_deref(), None).await
}

pub async fn quitar_ban(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, "Banear miembros", base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::unban_guild_member(&token, base_url, guild_id, user_id, motivo).await?;
    Ok(format!("Ban of {user_id} removed"))
}

#[tauri::command]
pub async fn list_bans(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::discord::Ban>, String> {
    let st = state.clone();
    let resultado = list_bans_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_bans_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::discord::Ban>, String> {
    listar_bans(&state, &guild_id, None).await
}

pub async fn listar_bans(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::discord::Ban>, String> {
    exigir_permiso(state, guild_id, "Banear miembros", base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_bans(&token, base_url, guild_id).await
}

#[tauri::command]
pub async fn set_nickname(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    nickname: Option<String>,
    reason: Option<String>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = set_nickname_en(state, guild_id, user_id, nickname, reason).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn set_nickname_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    nickname: Option<String>,
    reason: Option<String>,
) -> Result<String, String> {
    cambiar_apodo(
        &state,
        &guild_id,
        &user_id,
        nickname.as_deref(),
        reason.as_deref(),
        None,
    )
    .await
}

pub async fn cambiar_apodo(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    apodo: Option<&str>,
    motivo: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, "Gestionar apodos", base_url).await?;
    let es_el_bot = state.get_active_bot().is_some_and(|b| b.id == user_id);
    if !es_el_bot {
        exigir_jerarquia_miembro(state, guild_id, user_id, false, base_url).await?;
    }
    let token = token_del_bot_activo(state)?;
    crate::discord::set_member_nickname(&token, base_url, guild_id, user_id, apodo, motivo).await?;
    Ok(format!("Nickname of {user_id} updated"))
}

#[tauri::command]
pub async fn get_guild_settings_discord(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<crate::discord::AjustesServidor, String> {
    let st = state.clone();
    let resultado = get_guild_settings_discord_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_guild_settings_discord_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<crate::discord::AjustesServidor, String> {
    leer_ajustes_servidor(&state, &guild_id, None).await
}

pub async fn leer_ajustes_servidor(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<crate::discord::AjustesServidor, String> {
    exigir_permiso(state, guild_id, "Gestionar servidor", base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_settings(&token, base_url, guild_id).await
}

#[tauri::command]
pub async fn update_guild_discord(
    state: State<'_, AppState>,
    guild_id: String,
    settings: crate::discord::AjustesServidor,
) -> Result<crate::discord::AjustesServidor, String> {
    let st = state.clone();
    let resultado = update_guild_discord_en(state, guild_id, settings).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn update_guild_discord_en(
    state: State<'_, AppState>,
    guild_id: String,
    settings: crate::discord::AjustesServidor,
) -> Result<crate::discord::AjustesServidor, String> {
    guardar_ajustes_servidor(&state, &guild_id, &settings, None).await
}

pub async fn guardar_ajustes_servidor(
    state: &AppState,
    guild_id: &str,
    ajustes: &crate::discord::AjustesServidor,
    base_url: Option<&str>,
) -> Result<crate::discord::AjustesServidor, String> {
    exigir_permiso(state, guild_id, "Gestionar servidor", base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::update_guild_settings(&token, base_url, guild_id, ajustes).await
}

#[tauri::command]
pub async fn permission_audit(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<serde_json::Value, String> {
    let config = { state.config.lock().map_err(|e| e.to_string())?.clone() };
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    let report = crate::mcp::ArgusMcp::con_contexto(pool, None, config)
        .informe_permisos_json(Some(&guild_id))
        .await?;
    serde_json::from_str(&report).map_err(|e| e.to_string())
}

/// Corrección de un hallazgo de la auditoría como propuesta para aprobar.
#[tauri::command]
pub async fn prepare_audit_correction(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    finding: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let config = { state.config.lock().map_err(|e| e.to_string())?.clone() };
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    let st = state.clone();
    let idioma = crate::i18n::idioma(&state);
    let r = crate::mcp::ArgusMcp::con_contexto(pool, None, config)
        .preparar_correccion_json(&guild_id, &finding)
        .await
        .map(|mut c| {
            if let Some(t) = c["propuesta"]["resumen"].as_str() {
                c["propuesta"]["resumen"] = crate::i18n::tr(&idioma, t).into();
            }
            for a in c["propuesta"]["acciones"]
                .as_array_mut()
                .into_iter()
                .flatten()
            {
                if let Some(t) = a["descripcion"].as_str() {
                    a["descripcion"] = crate::i18n::tr(&idioma, t).into();
                }
            }
            c
        });
    crate::i18n::localizar_error(&st, r)
}

#[tauri::command]
pub async fn audit_log(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::discord::EntradaAuditoria>, String> {
    let st = state.clone();
    let resultado = audit_log_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn audit_log_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<crate::discord::EntradaAuditoria>, String> {
    leer_auditoria(&state, &guild_id, None).await
}

pub async fn leer_auditoria(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::discord::EntradaAuditoria>, String> {
    exigir_permiso(state, guild_id, "Ver registro de auditoría", base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_audit_log(&token, base_url, guild_id).await
}
