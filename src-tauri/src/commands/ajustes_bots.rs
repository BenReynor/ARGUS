use super::*;

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<Config, String> {
    let st = state.clone();
    let resultado = get_config_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_config_en(state: State<'_, AppState>) -> Result<Config, String> {
    Ok(state.config.lock().unwrap().clone())
}

#[tauri::command]
pub async fn get_config_full(state: State<'_, AppState>) -> Result<Config, String> {
    let st = state.clone();
    let resultado = get_config_full_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_config_full_en(state: State<'_, AppState>) -> Result<Config, String> {
    Ok(state.config.lock().unwrap().clone())
}

#[tauri::command]
pub async fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_config_en(app, state, config).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_config_en(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<String, String> {
    config.validate_ai_time_limits()?;
    *state.config.lock().unwrap() = config;
    state
        .save_config_to_db(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Settings saved".to_string())
}

#[tauri::command]
pub async fn save_config_full(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_config_full_en(app, state, config).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_config_full_en(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<String, String> {
    config.validate_ai_time_limits()?;
    *state.config.lock().unwrap() = config;
    state
        .save_config_to_db(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Full settings saved".to_string())
}

#[tauri::command]
pub async fn get_active_guild_cmd(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let st = state.clone();
    let resultado = get_active_guild_cmd_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_active_guild_cmd_en(
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    Ok(state.get_active_guild())
}

#[tauri::command]
pub async fn set_active_guild_cmd(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = set_active_guild_cmd_en(state, guild_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn set_active_guild_cmd_en(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<String, String> {
    state.set_active_guild(&guild_id);
    Ok("Active server changed".to_string())
}

// Server map
#[tauri::command]
pub async fn get_server_map(state: State<'_, AppState>) -> Result<Option<ServerMap>, String> {
    let st = state.clone();
    let resultado = get_server_map_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_server_map_en(
    state: State<'_, AppState>,
) -> Result<Option<ServerMap>, String> {
    let guild_id = require_active_guild(&state)?;
    Ok(state.get_map(&guild_id))
}

#[tauri::command]
pub async fn refresh_server_map(state: State<'_, AppState>) -> Result<ServerMap, String> {
    let st = state.clone();
    let resultado = refresh_server_map_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn refresh_server_map_en(state: State<'_, AppState>) -> Result<ServerMap, String> {
    let guild_id = require_active_guild(&state)?;
    let channels = list_channels(state.clone(), guild_id.clone()).await?;
    let roles = list_roles(state.clone(), guild_id.clone()).await?;
    // Sin el intent de miembros Discord rechaza la lista: el resto del mapa
    // sigue siendo útil, así que no se aborta (el aviso del intent ya lo explica).
    let members = match list_members(state.clone(), guild_id.clone()).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("No se pudieron leer los miembros: {e}");
            Vec::new()
        }
    };
    // Nombre e icono reales (de la lista de servidores del bot), no inventados.
    let conocido = state
        .config
        .lock()
        .unwrap()
        .guilds_cache
        .iter()
        .find(|g| g.id == guild_id)
        .cloned();
    let guild = Guild {
        id: guild_id.clone(),
        name: conocido
            .as_ref()
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "Servidor".to_string()),
        member_count: members.len() as i64,
        icon: conocido.and_then(|g| g.icon),
        joined_at: None,
    };

    let mut categories = std::collections::HashMap::new();
    for channel in &channels {
        if let Some(parent) = &channel.parent_id {
            categories
                .entry(parent.clone())
                .or_insert_with(Vec::new)
                .push(channel.clone());
        }
    }

    let map = ServerMap {
        guild,
        channels,
        members,
        roles,
        categories,
        last_updated: Utc::now().to_rfc3339(),
    };

    state.set_map(guild_id, map.clone());
    Ok(map)
}

// Bot management (multi-bot)
#[tauri::command]
pub async fn list_bots(state: State<'_, AppState>) -> Result<Vec<BotConfig>, String> {
    let st = state.clone();
    let resultado = list_bots_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_bots_en(state: State<'_, AppState>) -> Result<Vec<BotConfig>, String> {
    let config = state.config.lock().unwrap();
    Ok(config.bots.clone())
}

#[tauri::command]
pub async fn add_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<BotRegistrado, String> {
    let st = state.clone();
    let resultado = add_bot_en(app, state, token).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn add_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<BotRegistrado, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    let (bot, warning) = registrar_bot(&pool, &token, None).await?;

    // Scoped, not drop(): the guard must not be live across an .await.
    {
        let mut config = state.config.lock().unwrap();
        config.bots.retain(|b| b.id != bot.id);
        config.bots.push(bot.clone());
    }
    Ok(BotRegistrado { bot, warning })
}

/// Bot recién registrado más el aviso opcional (p. ej. intent de miembros).
#[derive(Debug, Clone, serde::Serialize)]
pub struct BotRegistrado {
    #[serde(flatten)]
    pub bot: BotConfig,
    pub warning: Option<String>,
}

/// Valida el token con `GET /users/@me` y guarda el bot (token cifrado) con
/// los datos oficiales de Discord. Un token rechazado no guarda nada.
pub async fn registrar_bot(
    pool: &sqlx::SqlitePool,
    token: &str,
    base_url: Option<&str>,
) -> Result<(BotConfig, Option<String>), String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Invalid token".to_string());
    }
    let user = crate::discord::fetch_current_user(token, base_url).await?;
    let application = crate::discord::fetch_current_application(token, base_url).await?;
    let token_ciphertext =
        crypto::encrypt(token).map_err(|e| format!("Error encrypting the token: {}", e))?;
    let now = Utc::now().to_rfc3339();
    let bot = BotConfig {
        id: user.id.to_string(),
        name: user.name.clone(),
        token_ciphertext,
        avatar: user.avatar.map(|a| a.to_string()),
        application_id: Some(application.id.to_string()),
        allowed_guilds: Vec::new(),
        created_at: now.clone(),
        updated_at: now,
    };
    db::upsert_bot(pool, &bot)
        .await
        .map_err(|e| e.to_string())?;
    Ok((bot, crate::discord::aviso_intent_miembros(&application)))
}

/// Enlace para invitar al bot activo a un servidor. Si el bot se registró antes
/// de guardar su id de aplicación, se pide a Discord y se guarda.
#[tauri::command]
pub async fn invite_url(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let st = state.clone();
    let resultado = invite_url_en(app, state).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn invite_url_en(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    enlace_de_invitacion(&pool, &state, None).await
}

/// Ruta del binario `argus-mcp`, que se instala junto al ejecutable de la app.
pub fn ruta_del_mcp() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not locate ARGUS: {e}"))?;
    let nombre = if cfg!(windows) {
        "argus-mcp.exe"
    } else {
        "argus-mcp"
    };
    let dir = exe.parent().ok_or("Could not locate the ARGUS folder")?;
    Ok(dir.join(nombre).to_string_lossy().into_owned())
}

#[tauri::command]
pub fn ruta_mcp(state: State<'_, AppState>) -> Result<String, String> {
    crate::i18n::localizar_error(&state, ruta_del_mcp())
}

pub async fn enlace_de_invitacion(
    pool: &sqlx::SqlitePool,
    state: &AppState,
    base_url: Option<&str>,
) -> Result<String, String> {
    let mut bot = state
        .get_active_bot()
        .ok_or_else(|| "No bot selected".to_string())?;
    if bot.application_id.is_none() {
        let token = crypto::decrypt(&bot.token_ciphertext)
            .map_err(|e| format!("Error decrypting the token: {}", e))?;
        let application = crate::discord::fetch_current_application(&token, base_url).await?;
        bot.application_id = Some(application.id.to_string());
        db::upsert_bot(pool, &bot)
            .await
            .map_err(|e| e.to_string())?;
        // Scoped: el guard no debe vivir a través de un .await.
        {
            let mut config = state.config.lock().unwrap();
            if let Some(b) = config.bots.iter_mut().find(|b| b.id == bot.id) {
                b.application_id = bot.application_id.clone();
            }
        }
    }
    let id = bot.application_id.unwrap_or_default();
    Ok(crate::discord::build_invite_url(&id))
}

#[tauri::command]
pub async fn update_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    bot: BotConfig,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = update_bot_en(app, state, bot).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn update_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
    mut bot: BotConfig,
) -> Result<String, String> {
    // Encrypt token if not already encrypted
    if !bot.token_ciphertext.starts_with("encrypted:") {
        bot.token_ciphertext = crypto::encrypt(&bot.token_ciphertext)
            .map_err(|e| format!("Error encrypting the token: {}", e))?;
    }

    // Scoped, not drop(): the guard must not be live across the .await below.
    {
        let mut config = state.config.lock().unwrap();
        if let Some(idx) = config.bots.iter().position(|b| b.id == bot.id) {
            config.bots[idx] = bot.clone();
        }
    }

    // Save to DB
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    let now = Utc::now().to_rfc3339();
    let bot_db = db::BotConfig {
        id: bot.id.clone(),
        name: bot.name.clone(),
        token_ciphertext: bot.token_ciphertext.clone(),
        avatar: bot.avatar.clone(),
        application_id: bot.application_id.clone(),
        allowed_guilds: bot.allowed_guilds.clone(),
        created_at: now.clone(),
        updated_at: now,
    };
    db::upsert_bot(&pool, &bot_db)
        .await
        .map_err(|e| e.to_string())?;

    Ok("Bot updated".to_string())
}

#[tauri::command]
pub async fn delete_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_bot_en(app, state, bot_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<String, String> {
    // Scoped, not drop(): the guard must not be live across the .await below.
    {
        let mut config = state.config.lock().unwrap();
        config.bots.retain(|b| b.id != bot_id);
        if config.active_bot_id.as_ref() == Some(&bot_id) {
            config.active_bot_id = config.bots.first().map(|b| b.id.clone());
        }
    }

    // Delete from DB
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::delete_bot(&pool, &bot_id)
        .await
        .map_err(|e| e.to_string())?;
    state
        .save_config_to_db(&app)
        .await
        .map_err(|e| e.to_string())?;

    Ok("Bot deleted".to_string())
}

#[tauri::command]
pub async fn set_active_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = set_active_bot_en(app, state, bot_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn set_active_bot_en(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<String, String> {
    let existe = state
        .config
        .lock()
        .unwrap()
        .bots
        .iter()
        .any(|b| b.id == bot_id);
    if !existe {
        return Err("The bot is not registered".to_string());
    }
    state.set_active_bot(&bot_id);
    state
        .save_config_to_db(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Active bot changed".to_string())
}

// Templates
#[tauri::command]
pub async fn list_templates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<db::Template>, String> {
    let st = state.clone();
    let resultado = list_templates_en(app, state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_templates_en(
    app: AppHandle,
    _state: State<'_, AppState>,
) -> Result<Vec<db::Template>, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::list_templates(&pool).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_template(
    app: AppHandle,
    state: State<'_, AppState>,
    template: db::Template,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_template_en(app, state, template).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_template_en(
    app: AppHandle,
    _state: State<'_, AppState>,
    template: db::Template,
) -> Result<String, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::save_template(&pool, &template)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Template saved".to_string())
}

#[tauri::command]
pub async fn delete_template(
    app: AppHandle,
    state: State<'_, AppState>,
    template_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = delete_template_en(app, state, template_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn delete_template_en(
    app: AppHandle,
    _state: State<'_, AppState>,
    template_id: String,
) -> Result<String, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::delete_template(&pool, &template_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Template deleted".to_string())
}

// Vigilance config
#[tauri::command]
pub async fn get_vigilance_config(state: State<'_, AppState>) -> Result<VigilanceConfig, String> {
    let st = state.clone();
    let resultado = get_vigilance_config_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_vigilance_config_en(
    state: State<'_, AppState>,
) -> Result<VigilanceConfig, String> {
    let config = state.config.lock().unwrap();
    Ok(config.vigilance.clone())
}

#[tauri::command]
pub async fn save_vigilance_config(
    app: AppHandle,
    state: State<'_, AppState>,
    vigilance: VigilanceConfig,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_vigilance_config_en(app, state, vigilance).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_vigilance_config_en(
    app: AppHandle,
    state: State<'_, AppState>,
    vigilance: VigilanceConfig,
) -> Result<String, String> {
    // Scoped, not drop(): the guard must not be live across the .await below.
    {
        let mut config = state.config.lock().unwrap();
        config.vigilance = vigilance.clone();
    }

    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::save_vigilance(&pool, &vigilance)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Monitoring settings saved".to_string())
}

// Ajustes propios de cada servidor (del bot activo)
#[tauri::command]
pub async fn get_guild_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<db::GuildSettings, String> {
    let st = state.clone();
    let resultado = get_guild_settings_en(app, state, guild_id).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn get_guild_settings_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<db::GuildSettings, String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::get_guild_settings(&pool, &bot.id, &guild_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_guild_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    settings: db::GuildSettings,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_guild_settings_en(app, state, guild_id, settings).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_guild_settings_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    settings: db::GuildSettings,
) -> Result<String, String> {
    let bot = state.get_active_bot().ok_or("No bot selected")?;
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::save_guild_settings(&pool, &bot.id, &guild_id, &settings)
        .await
        .map_err(|e| e.to_string())?;
    if settings.personality_enabled {
        // También se registra al habilitar el chat con el Gateway ya conectado.
        tauri::async_runtime::spawn(async move {
            let resultado = async {
                let guild = discord::parse_id(&guild_id, "server")?;
                let token = crypto::decrypt(&bot.token_ciphertext).map_err(|e| e.to_string())?;
                let aplicacion = match bot.application_id {
                    Some(id) => discord::parse_id(&id, "application")?,
                    None => discord::fetch_current_application(&token, None).await?.id,
                };
                let cliente = discord::build_client(&token, None);
                crate::responder::ordenar::registrar(&cliente, aplicacion, guild).await
            }
            .await;
            if let Err(e) = resultado {
                tracing::warn!("Could not register /ordenar in {guild_id}: {e}");
            }
        });
    }
    Ok("Server settings saved".to_string())
}

// CLI Agents
#[tauri::command]
pub async fn list_cli_agents(state: State<'_, AppState>) -> Result<Vec<CliAgentConfig>, String> {
    let st = state.clone();
    let resultado = list_cli_agents_en(state).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn list_cli_agents_en(
    state: State<'_, AppState>,
) -> Result<Vec<CliAgentConfig>, String> {
    let config = state.config.lock().unwrap();
    Ok(config.cli_agents.values().cloned().collect())
}

#[tauri::command]
pub async fn save_cli_agent(
    app: AppHandle,
    state: State<'_, AppState>,
    agent: CliAgentConfig,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = save_cli_agent_en(app, state, agent).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn save_cli_agent_en(
    app: AppHandle,
    state: State<'_, AppState>,
    agent: CliAgentConfig,
) -> Result<String, String> {
    // Scoped, not drop(): the guard must not be live across the .await below.
    {
        let mut config = state.config.lock().unwrap();
        config.cli_agents.insert(agent.id.clone(), agent.clone());
    }

    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::upsert_cli_agent(&pool, &agent)
        .await
        .map_err(|e| e.to_string())?;
    Ok("CLI agent saved".to_string())
}

// Messages / Context
#[tauri::command]
pub async fn search_messages(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
    guild_id: Option<String>,
    channel_id: Option<String>,
    user_id: Option<String>,
    limit: i64,
) -> Result<Vec<db::Message>, String> {
    let st = state.clone();
    let resultado =
        search_messages_en(app, state, query, guild_id, channel_id, user_id, limit).await;
    crate::i18n::localizar_error(&st, resultado)
}

pub(super) async fn search_messages_en(
    app: AppHandle,
    _state: State<'_, AppState>,
    query: String,
    guild_id: Option<String>,
    channel_id: Option<String>,
    user_id: Option<String>,
    limit: i64,
) -> Result<Vec<db::Message>, String> {
    let pool = db::get_pool(&app).await.map_err(|e| e.to_string())?;
    db::search_messages_fts(
        &pool,
        &query,
        guild_id.as_deref(),
        channel_id.as_deref(),
        user_id.as_deref(),
        limit,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cleanup_context(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
) -> Result<String, String> {
    let st = state.clone();
    let resultado = cleanup_context_en(app, state, guild_id, user_id).await;
    crate::i18n::localizar_texto(&st, resultado)
}

pub(super) async fn cleanup_context_en(
    app: AppHandle,
    state: State<'_, AppState>,
    guild_id: String,
    user_id: String,
) -> Result<String, String> {
    state
        .cleanup_user_context(&app, &guild_id, &user_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Context cleared".to_string())
}
