use super::*;

/// Tras cambiar roles, vuelve a leerlos y actualiza el mapa guardado (si hay uno).
pub async fn refrescar_roles_del_mapa(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<(), String> {
    if state.get_map(guild_id).is_none() {
        return Ok(());
    }
    let roles = leer_roles(state, guild_id, base_url).await?;
    if let Some(mapa) = state.server_maps.lock().unwrap().get_mut(guild_id) {
        mapa.roles = roles;
        mapa.last_updated = Utc::now().to_rfc3339();
    }
    Ok(())
}

#[tauri::command]
pub async fn create_role(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    datos: DatosRol,
) -> Result<Role, String> {
    let st = state.clone();
    let resultado = create_role_en(app, state, guild_id, datos).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn create_role_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    datos: DatosRol,
) -> Result<Role, String> {
    let rol = crear_rol(&state, &guild_id, &datos, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(rol)
}

pub async fn crear_rol(
    state: &AppState,
    guild_id: &str,
    datos: &DatosRol,
    base_url: Option<&str>,
) -> Result<Role, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    let token = token_del_bot_activo(state)?;
    let rol = crate::discord::create_guild_role(&token, base_url, guild_id, datos).await?;
    refrescar_roles_del_mapa(state, guild_id, base_url).await?;
    Ok(rol)
}

#[tauri::command]
pub async fn update_role(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    role_id: String,
    datos: DatosRol,
) -> Result<Role, String> {
    let st = state.clone();
    let resultado = update_role_en(app, state, guild_id, role_id, datos).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn update_role_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    role_id: String,
    datos: DatosRol,
) -> Result<Role, String> {
    let rol = editar_rol(&state, &guild_id, &role_id, &datos, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(rol)
}

pub async fn editar_rol(
    state: &AppState,
    guild_id: &str,
    role_id: &str,
    datos: &DatosRol,
    base_url: Option<&str>,
) -> Result<Role, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    exigir_jerarquia(state, guild_id, &[(role_id, None)], base_url).await?;
    let token = token_del_bot_activo(state)?;
    let rol = crate::discord::update_guild_role(&token, base_url, guild_id, role_id, datos).await?;
    refrescar_roles_del_mapa(state, guild_id, base_url).await?;
    Ok(rol)
}

#[tauri::command]
pub async fn delete_role(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    role_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_role_en(app, state, guild_id, role_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_role_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    role_id: String,
) -> Result<String, String> {
    let mensaje = borrar_rol(&state, &guild_id, &role_id, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

pub async fn borrar_rol(
    state: &AppState,
    guild_id: &str,
    role_id: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    exigir_jerarquia(state, guild_id, &[(role_id, None)], base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::delete_guild_role(&token, base_url, guild_id, role_id).await?;
    refrescar_roles_del_mapa(state, guild_id, base_url).await?;
    Ok(format!("Role {role_id} deleted"))
}

/// Cada par es (id del rol, nueva posición).
#[tauri::command]
pub async fn reorder_roles(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    positions: Vec<(String, u64)>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = reorder_roles_en(app, state, guild_id, positions).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn reorder_roles_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    positions: Vec<(String, u64)>,
) -> Result<String, String> {
    let mensaje = reordenar_roles(&state, &guild_id, &positions, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

pub async fn reordenar_roles(
    state: &AppState,
    guild_id: &str,
    posiciones: &[(String, u64)],
    base_url: Option<&str>,
) -> Result<String, String> {
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    let objetivos: Vec<(&str, Option<u64>)> = posiciones
        .iter()
        .map(|(id, pos)| (id.as_str(), Some(*pos)))
        .collect();
    exigir_jerarquia(state, guild_id, &objetivos, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::reorder_guild_roles(&token, base_url, guild_id, posiciones).await?;
    refrescar_roles_del_mapa(state, guild_id, base_url).await?;
    Ok(format!("{} roles reordered", posiciones.len()))
}

/// `kind`: 0 = rol, 1 = miembro (igual que `Overwrite::type_`).
#[tauri::command]
pub async fn set_channel_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    target_id: String,
    kind: u8,
    allow: String,
    deny: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = set_channel_permission_en(
        app, state, guild_id, channel_id, target_id, kind, allow, deny,
    )
    .await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn set_channel_permission_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    target_id: String,
    kind: u8,
    allow: String,
    deny: String,
) -> Result<String, String> {
    let mensaje = fijar_permiso_canal(
        &state,
        &guild_id,
        &channel_id,
        &target_id,
        kind,
        &allow,
        &deny,
        None,
    )
    .await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

#[allow(clippy::too_many_arguments)]
pub async fn fijar_permiso_canal(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    target_id: &str,
    kind: u8,
    allow: &str,
    deny: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    if kind > 1 {
        return Err("The overwrite type must be 0 (role) or 1 (member)".to_string());
    }
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    if kind == 0 {
        exigir_jerarquia(state, guild_id, &[(target_id, None)], base_url).await?;
    }
    let token = token_del_bot_activo(state)?;
    crate::discord::set_channel_overwrite(
        &token,
        base_url,
        channel_id,
        target_id,
        kind == 1,
        allow,
        deny,
    )
    .await?;
    refrescar_canales_del_mapa(state, guild_id, base_url).await?;
    Ok(format!(
        "Permissions of {target_id} updated in channel {channel_id}"
    ))
}

#[tauri::command]
pub async fn delete_channel_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    target_id: String,
    kind: u8,
) -> Result<String, String> {
    let st = state.clone();
    let resultado =
        delete_channel_permission_en(app, state, guild_id, channel_id, target_id, kind).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_channel_permission_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    channel_id: String,
    target_id: String,
    kind: u8,
) -> Result<String, String> {
    let mensaje =
        quitar_permiso_canal(&state, &guild_id, &channel_id, &target_id, kind, None).await?;
    avisar_mapa_actualizado(&app);
    Ok(mensaje)
}

pub async fn quitar_permiso_canal(
    state: &AppState,
    guild_id: &str,
    channel_id: &str,
    target_id: &str,
    kind: u8,
    base_url: Option<&str>,
) -> Result<String, String> {
    if kind > 1 {
        return Err("The overwrite type must be 0 (role) or 1 (member)".to_string());
    }
    exigir_permiso(state, guild_id, PERMISO_GESTIONAR_ROLES, base_url).await?;
    if kind == 0 {
        exigir_jerarquia(state, guild_id, &[(target_id, None)], base_url).await?;
    }
    let token = token_del_bot_activo(state)?;
    crate::discord::delete_channel_overwrite(&token, base_url, channel_id, target_id, kind == 1)
        .await?;
    refrescar_canales_del_mapa(state, guild_id, base_url).await?;
    Ok(format!(
        "Permissions of {target_id} removed from channel {channel_id}"
    ))
}

/// Descifra el token del bot activo.
pub fn token_del_bot_activo(state: &AppState) -> Result<String, String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    crypto::decrypt(&bot.token_ciphertext).map_err(|e| format!("Error decrypting the token: {}", e))
}

/// `GET /guilds/{id}/channels` convertido a `Channel` (con overwrites).
pub async fn leer_canales(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<Channel>, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_channels(&token, base_url, guild_id).await
}

/// `GET /guilds/{id}/roles` convertido a `Role`.
pub async fn leer_roles(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<Role>, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_roles(&token, base_url, guild_id).await
}

// Members
#[tauri::command]
pub async fn list_members(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<Member>, String> {
    let st = state.clone();
    let resultado = list_members_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_members_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<Member>, String> {
    leer_miembros(&state, &guild_id, None).await
}

/// `GET /guilds/{id}/members` paginado, convertido a `Member`.
pub async fn leer_miembros(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<Member>, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_members(&token, base_url, guild_id).await
}

/// `GET /guilds/{id}/members/{user_id}` convertido a `Member`.
pub async fn leer_miembro(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    base_url: Option<&str>,
) -> Result<Member, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_member(&token, base_url, guild_id, user_id).await
}

/// Permisos efectivos del bot activo en un servidor, con nombres en español.
#[tauri::command]
pub async fn bot_permissions(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<String>, String> {
    let st = state.clone();
    let resultado = bot_permissions_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn bot_permissions_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<String>, String> {
    permisos_del_bot(&state, &guild_id, None).await
}

/// Nombre, icono y miembros aproximados del servidor.
#[tauri::command]
pub async fn guild_info(state: State<'_, AppState>, guild_id: String) -> Result<Guild, String> {
    let st = state.clone();
    let resultado = guild_info_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn guild_info_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Guild, String> {
    informacion_del_servidor(&state, &guild_id, None).await
}

pub async fn informacion_del_servidor(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Guild, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_guild_info(&token, base_url, guild_id).await
}

pub async fn permisos_del_bot(
    state: &AppState,
    guild_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<String>, String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let token = token_del_bot_activo(state)?;
    crate::discord::fetch_bot_permissions(&token, base_url, guild_id, &bot.id).await
}

// Roles
#[tauri::command]
pub async fn list_roles(state: State<'_, AppState>, guild_id: String) -> Result<Vec<Role>, String> {
    let st = state.clone();
    let resultado = list_roles_en(state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_roles_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<Role>, String> {
    leer_roles(&state, &guild_id, None).await
}

// Discord operations
#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    channel_id: String,
    content: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = send_message_en(state, channel_id, content).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn send_message_en(
    state: State<'_, AppState>,
    channel_id: String,
    content: String,
) -> Result<String, String> {
    enviar_a_canal(&state, &channel_id, &content, None).await
}

/// Valida la longitud y envía a `POST /channels/{id}/messages`.
pub async fn enviar_a_canal(
    state: &AppState,
    channel_id: &str,
    content: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    enviar_a_canal_resp(state, channel_id, content, None, base_url).await
}

/// Como [`enviar_a_canal`]; con `reply_to` el mensaje responde a ese mensaje.
pub async fn enviar_a_canal_resp(
    state: &AppState,
    channel_id: &str,
    content: &str,
    reply_to: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    enviar_a_canal_embed(state, channel_id, Some(content), None, reply_to, base_url).await
}

/// Envía contenido y/o un embed (al menos uno).
pub async fn enviar_a_canal_embed(
    state: &AppState,
    channel_id: &str,
    content: Option<&str>,
    embed: Option<&crate::discord::EmbedMensaje>,
    reply_to: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    let id =
        crate::discord::send_channel_embed(&token, base_url, channel_id, content, embed, reply_to)
            .await?;
    Ok(format!("Message sent to channel {channel_id} (id {id})"))
}

#[tauri::command]
pub async fn edit_message(
    state: State<'_, AppState>,
    channel_id: String,
    message_id: String,
    content: String,
) -> Result<String, String> {
    let resultado = editar_mensaje_de_canal(&state, &channel_id, &message_id, &content, None).await;
    crate::i18n::localizar_texto(&state, resultado)
}

/// Edita un mensaje del bot activo.
pub async fn editar_mensaje_de_canal(
    state: &AppState,
    channel_id: &str,
    message_id: &str,
    content: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    editar_mensaje_con_embed(state, channel_id, message_id, Some(content), None, base_url).await
}

/// Edita contenido y/o embed de un mensaje del bot (al menos uno).
pub async fn editar_mensaje_con_embed(
    state: &AppState,
    channel_id: &str,
    message_id: &str,
    content: Option<&str>,
    embed: Option<&crate::discord::EmbedMensaje>,
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    let id = crate::discord::edit_channel_embed(
        &token, base_url, channel_id, message_id, content, embed,
    )
    .await?;
    Ok(format!("Message {id} edited in channel {channel_id}"))
}

pub(super) const PERMISO_REACCIONES: &str = "Añadir reacciones";

/// Añade o quita la reacción del propio bot. Valida el emoji y, si se conoce
/// el servidor, el permiso «Añadir reacciones» antes de llamar a la reacción.
pub async fn reaccionar_a_mensaje(
    state: &AppState,
    guild_id: Option<&str>,
    channel_id: &str,
    message_id: &str,
    emoji: &str,
    anadir: bool,
    base_url: Option<&str>,
) -> Result<String, String> {
    crate::discord::validar_emoji(emoji)?;
    let token = token_del_bot_activo(state)?;
    if anadir {
        if let Some(g) = guild_id {
            exigir_permiso(state, g, PERMISO_REACCIONES, base_url).await?;
        }
    }
    crate::discord::set_own_reaction(&token, base_url, channel_id, message_id, emoji, anadir)
        .await?;
    let emoji = emoji.trim();
    Ok(if anadir {
        format!("Reaction {emoji} added to message {message_id}")
    } else {
        format!("Reaction {emoji} removed from message {message_id}")
    })
}

/// Crea un post en un canal de foro con el bot activo (etiquetas opcionales).
pub async fn crear_post_en_foro(
    state: &AppState,
    channel_id: &str,
    title: &str,
    content: &str,
    etiquetas: &[String],
    base_url: Option<&str>,
) -> Result<String, String> {
    crate::discord::validar_contenido(content)?;
    let token = token_del_bot_activo(state)?;
    let id =
        crate::discord::create_forum_post(&token, base_url, channel_id, title, content, etiquetas)
            .await?;
    Ok(format!("Post created in forum {channel_id} (id {id})"))
}

/// Lista las etiquetas de un canal de foro.
pub async fn etiquetas_del_foro(
    state: &AppState,
    channel_id: &str,
    base_url: Option<&str>,
) -> Result<Vec<crate::discord::EtiquetaForo>, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::get_forum_tags(&token, base_url, channel_id).await
}

/// Crea o renombra etiquetas de un foro.
pub async fn editar_etiquetas_del_foro(
    state: &AppState,
    channel_id: &str,
    cambios: &[crate::discord::CambioEtiqueta],
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    let tags = crate::discord::edit_forum_tags(&token, base_url, channel_id, cambios).await?;
    Ok(format!(
        "Forum {channel_id} now has {n} tags",
        n = tags.len()
    ))
}

/// Asigna etiquetas a un post de foro.
pub async fn etiquetar_post_de_foro(
    state: &AppState,
    post_id: &str,
    etiquetas: &[String],
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    let ids = crate::discord::tag_forum_post(&token, base_url, post_id, etiquetas).await?;
    Ok(format!(
        "Post {post_id} tagged with {n} tags",
        n = ids.len()
    ))
}

#[tauri::command]
pub async fn send_dm(
    state: State<'_, AppState>,
    user_id: String,
    content: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = send_dm_en(state, user_id, content).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn send_dm_en(
    state: State<'_, AppState>,
    user_id: String,
    content: String,
) -> Result<String, String> {
    enviar_dm(&state, &user_id, &content, None).await
}

/// Valida la longitud, abre el DM (`POST /users/@me/channels`) y envía.
pub async fn enviar_dm(
    state: &AppState,
    user_id: &str,
    content: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    crate::discord::validar_contenido(content)?;
    let token = token_del_bot_activo(state)?;
    let id = crate::discord::send_direct_message(&token, base_url, user_id, content).await?;
    Ok(format!("DM sent to user {user_id} (id {id})"))
}

#[tauri::command]
pub async fn get_member_info(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
) -> Result<Member, String> {
    let st = state.clone();
    let resultado = get_member_info_en(state, guild_id, user_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_member_info_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
) -> Result<Member, String> {
    leer_miembro(&state, &guild_id, &user_id, None).await
}

#[tauri::command]
pub async fn add_role(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    role_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = add_role_en(state, guild_id, user_id, role_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn add_role_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    role_id: String,
) -> Result<String, String> {
    cambiar_rol(&state, &guild_id, &user_id, &role_id, true, None).await
}

#[tauri::command]
pub async fn remove_role(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    role_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = remove_role_en(state, guild_id, user_id, role_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn remove_role_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    role_id: String,
) -> Result<String, String> {
    cambiar_rol(&state, &guild_id, &user_id, &role_id, false, None).await
}

/// `PUT`/`DELETE /guilds/{id}/members/{user_id}/roles/{role_id}`.
pub async fn cambiar_rol(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    role_id: &str,
    anadir: bool,
    base_url: Option<&str>,
) -> Result<String, String> {
    let token = token_del_bot_activo(state)?;
    crate::discord::set_member_role(&token, base_url, guild_id, user_id, role_id, anadir).await?;
    Ok(if anadir {
        format!("Role {role_id} added to user {user_id}")
    } else {
        format!("Role {role_id} removed from user {user_id}")
    })
}

#[tauri::command]
pub async fn timeout_member(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    duration_minutes: u32,
    reason: Option<String>,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = timeout_member_en(state, guild_id, user_id, duration_minutes, reason).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn timeout_member_en(
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
    duration_minutes: u32,
    reason: Option<String>,
) -> Result<String, String> {
    silenciar_miembro(
        &state,
        &guild_id,
        &user_id,
        duration_minutes,
        reason.as_deref(),
        None,
    )
    .await
}

/// `PATCH /guilds/{id}/members/{user_id}`; 0 minutos quita el timeout. Exige
/// «Moderar miembros» y que el objetivo no sea el dueño ni tenga un rol igual o
/// superior al del bot; el motivo va al registro de auditoría.
pub async fn silenciar_miembro(
    state: &AppState,
    guild_id: &str,
    user_id: &str,
    minutos: u32,
    motivo: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, String> {
    if minutos > crate::discord::TIMEOUT_MAX_MINUTOS {
        return Err(crate::discord::ERROR_TIMEOUT_MAX.to_string());
    }
    exigir_permiso(state, guild_id, "Moderar miembros", base_url).await?;
    exigir_jerarquia_miembro(state, guild_id, user_id, false, base_url).await?;
    let token = token_del_bot_activo(state)?;
    crate::discord::set_member_timeout(&token, base_url, guild_id, user_id, minutos, motivo)
        .await?;
    Ok(if minutos == 0 {
        format!("Timeout removed from user {user_id}")
    } else {
        format!("User {user_id} timed out for {minutos} minutes")
    })
}

// Config
