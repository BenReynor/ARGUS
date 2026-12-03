use anyhow::Result;
use sqlx::{Row, SqlitePool};
use tauri::AppHandle;
use tauri::Manager;

const DB_NAME: &str = "argus.db";

pub async fn get_pool(app: &AppHandle) -> Result<SqlitePool> {
    let pool = app
        .try_state::<sqlx::Pool<sqlx::Sqlite>>()
        .ok_or_else(|| anyhow::anyhow!("The database is not open"))?;
    Ok(pool.inner().clone())
}

/// Ruta de la base de datos: `<config del sistema>/argus/argus.db`
/// (en Linux `~/.config/argus/argus.db`).
pub fn ruta_bd(app: &AppHandle) -> Result<std::path::PathBuf> {
    Ok(app.path().config_dir()?.join("argus").join(DB_NAME))
}

/// Variable de entorno que fuerza la ruta de la base de datos.
pub const VAR_RUTA_BD: &str = "ARGUS_DB";

/// Ruta efectiva: `ARGUS_DB` si está definida y no vacía; si no, `por_defecto`.
pub fn ruta_efectiva(por_defecto: &std::path::Path) -> std::path::PathBuf {
    match std::env::var_os(VAR_RUTA_BD) {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => por_defecto.to_path_buf(),
    }
}

/// Ruta por defecto sin Tauri: `<config del sistema>/argus/argus.db`, la
/// misma carpeta que `ruta_bd` (el `config_dir` de Tauri), para que
/// `argus-mcp` lea los bots que registró la app:
/// Linux `$XDG_CONFIG_HOME` o `~/.config`; Windows `%APPDATA%`;
/// macOS `~/Library/Application Support`.
pub fn ruta_por_defecto() -> Result<std::path::PathBuf> {
    Ok(carpeta_config(|v| std::env::var_os(v))?
        .join("argus")
        .join(DB_NAME))
}

fn carpeta_config(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Result<std::path::PathBuf> {
    let no_vacia = |v: &str| {
        var(v)
            .filter(|x| !x.is_empty())
            .map(std::path::PathBuf::from)
    };
    let base = if cfg!(windows) {
        no_vacia("APPDATA")
    } else if cfg!(target_os = "macos") {
        no_vacia("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        no_vacia("XDG_CONFIG_HOME").or_else(|| no_vacia("HOME").map(|h| h.join(".config")))
    };
    base.ok_or_else(|| anyhow::anyhow!("Configuration folder not found"))
}

/// Abre la base de datos en `ruta` (o en `ARGUS_DB` si está definida) y aplica
/// las migraciones.
pub async fn abrir_bd_por_ruta(ruta: &std::path::Path) -> Result<SqlitePool> {
    abrir_bd(&ruta_efectiva(ruta)).await
}

/// Abre (o crea) la base de datos en `ruta` y aplica las migraciones.
/// La carpeta queda con permisos 0700 y el archivo con 0600 en Unix.
pub async fn abrir_bd(ruta: &std::path::Path) -> Result<SqlitePool> {
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let opciones = SqliteConnectOptions::new()
        .filename(ruta)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opciones)
        .await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600))?;
    }
    run_migrations(&pool).await?;
    Ok(pool)
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

// Config table (key-value JSON)
pub async fn get_config(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let row = sqlx::query("SELECT value FROM config WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get("value")))
}

pub async fn set_config(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO config (key, value, updated_at) VALUES (?, ?, CURRENT_TIMESTAMP)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_all_config(pool: &SqlitePool) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query("SELECT key, value FROM config")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get("key"), r.get("value")))
        .collect())
}

// Bots table
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BotConfig {
    pub id: String,
    pub name: String,
    pub token_ciphertext: String,
    #[serde(default)]
    pub avatar: Option<String>,
    /// Id de aplicación de Discord (`GET /applications/@me`).
    #[serde(default)]
    pub application_id: Option<String>,
    pub allowed_guilds: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn list_bots(pool: &SqlitePool) -> Result<Vec<BotConfig>> {
    let rows = sqlx::query(
        "SELECT id, name, token_ciphertext, avatar, application_id, allowed_guilds, created_at, updated_at FROM bots",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| BotConfig {
            id: r.get("id"),
            name: r.get("name"),
            token_ciphertext: r.get("token_ciphertext"),
            avatar: r.get("avatar"),
            application_id: r.get("application_id"),
            allowed_guilds: serde_json::from_str(&r.get::<String, _>("allowed_guilds"))
                .unwrap_or_default(),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn get_bot(pool: &SqlitePool, id: &str) -> Result<Option<BotConfig>> {
    let row = sqlx::query("SELECT id, name, token_ciphertext, avatar, application_id, allowed_guilds, created_at, updated_at FROM bots WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| BotConfig {
        id: r.get("id"),
        name: r.get("name"),
        token_ciphertext: r.get("token_ciphertext"),
        avatar: r.get("avatar"),
        application_id: r.get("application_id"),
        allowed_guilds: serde_json::from_str(&r.get::<String, _>("allowed_guilds"))
            .unwrap_or_default(),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }))
}

pub async fn upsert_bot(pool: &SqlitePool, bot: &BotConfig) -> Result<()> {
    sqlx::query(
        "INSERT INTO bots (id, name, token_ciphertext, avatar, application_id, allowed_guilds, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, token_ciphertext = excluded.token_ciphertext, avatar = excluded.avatar, application_id = excluded.application_id, allowed_guilds = excluded.allowed_guilds, updated_at = CURRENT_TIMESTAMP"
    )
    .bind(&bot.id)
    .bind(&bot.name)
    .bind(&bot.token_ciphertext)
    .bind(&bot.avatar)
    .bind(&bot.application_id)
    .bind(serde_json::to_string(&bot.allowed_guilds)?)
    .bind(&bot.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_bot(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM bots WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// Guilds cache
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GuildCache {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub member_count: i64,
    pub joined_at: Option<String>,
}

pub async fn upsert_guild(pool: &SqlitePool, guild: &GuildCache) -> Result<()> {
    sqlx::query(
        "INSERT INTO guilds (id, name, icon, member_count, joined_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, icon = excluded.icon, member_count = excluded.member_count, joined_at = excluded.joined_at"
    )
    .bind(&guild.id)
    .bind(&guild.name)
    .bind(&guild.icon)
    .bind(guild.member_count)
    .bind(&guild.joined_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Deja la tabla `guilds` con exactamente los servidores dados.
pub async fn replace_guilds(pool: &SqlitePool, guilds: &[GuildCache]) -> Result<()> {
    sqlx::query("DELETE FROM guilds").execute(pool).await?;
    for g in guilds {
        upsert_guild(pool, g).await?;
    }
    Ok(())
}

pub async fn list_guilds_cached(pool: &SqlitePool) -> Result<Vec<GuildCache>> {
    let rows = sqlx::query("SELECT id, name, icon, member_count, joined_at FROM guilds")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| GuildCache {
            id: r.get("id"),
            name: r.get("name"),
            icon: r.get("icon"),
            member_count: r.get("member_count"),
            joined_at: r.get("joined_at"),
        })
        .collect())
}

// Server maps
pub async fn get_server_map(pool: &SqlitePool, guild_id: &str) -> Result<Option<String>> {
    let row = sqlx::query("SELECT data FROM server_maps WHERE guild_id = ?")
        .bind(guild_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get("data")))
}

/// Todos los mapas guardados: (guild_id, JSON).
pub async fn list_server_maps(pool: &SqlitePool) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query("SELECT guild_id, data FROM server_maps")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get("guild_id"), r.get("data")))
        .collect())
}

pub async fn upsert_server_map(pool: &SqlitePool, guild_id: &str, data: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO server_maps (guild_id, data, updated_at) VALUES (?, ?, CURRENT_TIMESTAMP)
         ON CONFLICT(guild_id) DO UPDATE SET data = excluded.data, updated_at = CURRENT_TIMESTAMP",
    )
    .bind(guild_id)
    .bind(data)
    .execute(pool)
    .await?;
    Ok(())
}

// Templates
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub tags: String,
    pub data: String,
    pub version: i64,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn list_templates(pool: &SqlitePool) -> Result<Vec<Template>> {
    let rows = sqlx::query("SELECT id, name, COALESCE(description, '') AS description, tags, data, version, created_at, updated_at FROM templates ORDER BY created_at DESC")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| Template {
            id: r.get("id"),
            name: r.get("name"),
            description: r.get("description"),
            tags: r.get("tags"),
            data: r.get("data"),
            version: r.get("version"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn get_template(pool: &SqlitePool, id: &str) -> Result<Option<Template>> {
    let row = sqlx::query("SELECT id, name, COALESCE(description, '') AS description, tags, data, version, created_at, updated_at FROM templates WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| Template {
        id: r.get("id"),
        name: r.get("name"),
        description: r.get("description"),
        tags: r.get("tags"),
        data: r.get("data"),
        version: r.get("version"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }))
}

pub async fn save_template(pool: &SqlitePool, t: &Template) -> Result<()> {
    sqlx::query(
        "INSERT INTO templates (id, name, description, tags, data, version, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, tags = excluded.tags, data = excluded.data, version = excluded.version, updated_at = CURRENT_TIMESTAMP"
    )
    .bind(&t.id)
    .bind(&t.name)
    .bind(&t.description)
    .bind(&t.tags)
    .bind(&t.data)
    .bind(t.version)
    .bind(&t.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_template(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM templates WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// CLI Agents
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CliAgentConfig {
    pub id: String,
    pub name: String,
    pub mode: String, // "auto" | "manual"
    pub binary_path: Option<String>,
    pub model: Option<String>,
    pub config: serde_json::Value,
    pub enabled: bool,
}

impl Default for CliAgentConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            mode: "auto".to_string(),
            binary_path: None,
            model: None,
            config: serde_json::Value::Object(serde_json::Map::new()),
            enabled: true,
        }
    }
}

pub async fn list_cli_agents(pool: &SqlitePool) -> Result<Vec<CliAgentConfig>> {
    let rows =
        sqlx::query("SELECT id, name, mode, binary_path, model, config, enabled FROM cli_agents")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|r| CliAgentConfig {
            id: r.get("id"),
            name: r.get("name"),
            mode: r.get("mode"),
            binary_path: r.get("binary_path"),
            model: r.get("model"),
            config: serde_json::from_str(&r.get::<String, _>("config")).unwrap_or_default(),
            enabled: r.get::<i64, _>("enabled") != 0,
        })
        .collect())
}

pub async fn upsert_cli_agent(pool: &SqlitePool, a: &CliAgentConfig) -> Result<()> {
    sqlx::query(
        "INSERT INTO cli_agents (id, name, mode, binary_path, model, config, enabled)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, mode = excluded.mode, binary_path = excluded.binary_path, model = excluded.model, config = excluded.config, enabled = excluded.enabled"
    )
    .bind(&a.id)
    .bind(&a.name)
    .bind(&a.mode)
    .bind(&a.binary_path)
    .bind(&a.model)
    .bind(serde_json::to_string(&a.config)?)
    .bind(if a.enabled { 1 } else { 0 })
    .execute(pool)
    .await?;
    Ok(())
}

// Vigilance config
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct VigilanceConfig {
    pub preset: String,
    pub enabled_events: Vec<String>,
    pub filters: serde_json::Value,
}

pub async fn get_vigilance(pool: &SqlitePool) -> Result<VigilanceConfig> {
    let row = sqlx::query("SELECT preset, enabled_events, filters FROM vigilance WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(row
        .map(|r| VigilanceConfig {
            preset: r.get("preset"),
            enabled_events: serde_json::from_str(&r.get::<String, _>("enabled_events"))
                .unwrap_or_default(),
            filters: serde_json::from_str(&r.get::<String, _>("filters")).unwrap_or_default(),
        })
        .unwrap_or_default())
}

pub async fn save_vigilance(pool: &SqlitePool, v: &VigilanceConfig) -> Result<()> {
    sqlx::query(
        "INSERT INTO vigilance (id, preset, enabled_events, filters) VALUES (1, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET preset = excluded.preset, enabled_events = excluded.enabled_events, filters = excluded.filters"
    )
    .bind(&v.preset)
    .bind(serde_json::to_string(&v.enabled_events)?)
    .bind(serde_json::to_string(&v.filters)?)
    .execute(pool)
    .await?;
    Ok(())
}

// Messages (chat history / context)
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub id: i64,
    pub guild_id: String,
    pub channel_id: String,
    pub user_id: String,
    pub username: String,
    pub content: String,
    pub role: String, // "user" | "assistant" | "system"
    pub provider: Option<String>,
    pub timestamp: String,
    pub is_archived: bool,
}

pub async fn insert_message(pool: &SqlitePool, m: &Message) -> Result<i64> {
    let row = sqlx::query(
        "INSERT INTO messages (guild_id, channel_id, user_id, username, content, role, provider, timestamp, is_archived)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id"
    )
    .bind(&m.guild_id)
    .bind(&m.channel_id)
    .bind(&m.user_id)
    .bind(&m.username)
    .bind(&m.content)
    .bind(&m.role)
    .bind(&m.provider)
    .bind(&m.timestamp)
    .bind(if m.is_archived { 1 } else { 0 })
    .fetch_one(pool)
    .await?;
    Ok(row.get("id"))
}

pub async fn get_messages(
    pool: &SqlitePool,
    guild_id: &str,
    user_id: &str,
    limit: i64,
) -> Result<Vec<Message>> {
    let rows = sqlx::query(
        "SELECT id, guild_id, channel_id, user_id, username, content, role, provider, timestamp, is_archived
         FROM messages
         WHERE guild_id = ? AND user_id = ? AND is_archived = 0
         ORDER BY timestamp DESC
         LIMIT ?"
    )
    .bind(guild_id)
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Message {
            id: r.get("id"),
            guild_id: r.get("guild_id"),
            channel_id: r.get("channel_id"),
            user_id: r.get("user_id"),
            username: r.get("username"),
            content: r.get("content"),
            role: r.get("role"),
            provider: r.get("provider"),
            timestamp: r.get("timestamp"),
            is_archived: r.get::<i64, _>("is_archived") != 0,
        })
        .collect())
}

pub async fn cleanup_user_context(
    pool: &SqlitePool,
    guild_id: &str,
    user_id: &str,
    keep: i64,
) -> Result<u64> {
    let result = sqlx::query(
        "DELETE FROM messages
         WHERE guild_id = ? AND user_id = ? AND is_archived = 0
         AND id NOT IN (
             SELECT id FROM messages
             WHERE guild_id = ? AND user_id = ? AND is_archived = 0
             ORDER BY timestamp DESC
             LIMIT ?
         )",
    )
    .bind(guild_id)
    .bind(user_id)
    .bind(guild_id)
    .bind(user_id)
    .bind(keep)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

pub async fn search_messages_fts(
    pool: &SqlitePool,
    query: &str,
    guild_id: Option<&str>,
    channel_id: Option<&str>,
    user_id: Option<&str>,
    limit: i64,
) -> Result<Vec<Message>> {
    let mut q = String::from(
        "SELECT m.id, m.guild_id, m.channel_id, m.user_id, m.username, m.content, m.role, m.provider, m.timestamp, m.is_archived
         FROM messages m
         JOIN messages_fts f ON m.id = f.rowid
         WHERE messages_fts MATCH ?
         AND m.is_archived = 0"
    );
    let mut params: Vec<Box<dyn sqlx::Encode<'_, sqlx::Sqlite> + Send + Sync>> =
        vec![Box::new(query.to_string())];

    if let Some(g) = guild_id {
        q.push_str(" AND m.guild_id = ?");
        params.push(Box::new(g.to_string()));
    }
    if let Some(c) = channel_id {
        q.push_str(" AND m.channel_id = ?");
        params.push(Box::new(c.to_string()));
    }
    if let Some(u) = user_id {
        q.push_str(" AND m.user_id = ?");
        params.push(Box::new(u.to_string()));
    }
    q.push_str(" ORDER BY m.timestamp DESC LIMIT ?");
    params.push(Box::new(limit.to_string()));

    // Note: dynamic query building with sqlx is complex; in practice use query_as with bind
    // For now, simplified version:
    let rows = sqlx::query(&q)
        .bind(query)
        .bind(limit)
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(|r| Message {
            id: r.get("id"),
            guild_id: r.get("guild_id"),
            channel_id: r.get("channel_id"),
            user_id: r.get("user_id"),
            username: r.get("username"),
            content: r.get("content"),
            role: r.get("role"),
            provider: r.get("provider"),
            timestamp: r.get("timestamp"),
            is_archived: r.get::<i64, _>("is_archived") != 0,
        })
        .collect())
}

// Incidents
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Incident {
    pub id: i64,
    pub guild_id: Option<String>,
    pub type_: String,
    pub payload: String,
    pub created_at: String,
}

pub async fn insert_incident(pool: &SqlitePool, i: &Incident) -> Result<()> {
    sqlx::query("INSERT INTO incidents (guild_id, type, payload, created_at) VALUES (?, ?, ?, ?)")
        .bind(&i.guild_id)
        .bind(&i.type_)
        .bind(&i.payload)
        .bind(&i.created_at)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_incidents(
    pool: &SqlitePool,
    guild_id: Option<&str>,
    limit: i64,
) -> Result<Vec<Incident>> {
    let rows = if let Some(g) = guild_id {
        sqlx::query("SELECT id, guild_id, type, payload, created_at FROM incidents WHERE guild_id = ? ORDER BY created_at DESC LIMIT ?")
            .bind(g)
            .bind(limit)
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query("SELECT id, guild_id, type, payload, created_at FROM incidents ORDER BY created_at DESC LIMIT ?")
            .bind(limit)
            .fetch_all(pool)
            .await?
    };
    Ok(rows
        .into_iter()
        .map(|r| Incident {
            id: r.get("id"),
            guild_id: r.get("guild_id"),
            type_: r.get("type"),
            payload: r.get("payload"),
            created_at: r.get("created_at"),
        })
        .collect())
}

// Settings
pub async fn get_setting(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let row = sqlx::query("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get("value")))
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// Capacidades de las órdenes de Discord; no restringen las acciones de la app.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PermisosOrdenes {
    pub estructura: bool,
    pub borrar_canales_roles: bool,
    pub silenciar: bool,
    pub expulsar: bool,
    pub banear: bool,
    pub borrar_mensajes: bool,
    pub avisos: bool,
}

impl Default for PermisosOrdenes {
    fn default() -> Self {
        Self {
            estructura: true,
            borrar_canales_roles: false,
            silenciar: true,
            expulsar: true,
            banear: false,
            borrar_mensajes: true,
            avisos: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DestructionSettings {
    pub enabled: bool,
    pub threshold: usize,
    pub window_seconds: u64,
    pub remove_roles: bool,
}
impl Default for DestructionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 5,
            window_seconds: 60,
            remove_roles: false,
        }
    }
}
impl DestructionSettings {
    pub fn normalize(&mut self) {
        self.threshold = self.threshold.clamp(2, 100);
        self.window_seconds = self.window_seconds.clamp(1, 3600);
    }
}

// Ajustes propios de cada servidor (por bot)
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GuildSettings {
    #[serde(default)]
    pub enabled_connectors: Vec<String>,
    /// Omite la confirmación de lecturas grandes de Moderación en este servidor.
    #[serde(default)]
    pub moderacion_no_preguntar: bool,
    pub alias: Option<String>,
    pub notes: String,
    pub vigilance_enabled: bool,
    pub destruction: DestructionSettings,
    /// Interruptor de la conversación del bot en este servidor.
    pub personality_enabled: bool,
    pub templates_enabled: bool,
    /// Agente de línea de comandos: "claude", "opencode" o "codex".
    #[serde(default = "chat_agente_defecto")]
    pub chat_agente: String,
    #[serde(default)]
    pub chat_modelo: String,
    /// Texto libre: nombre, tono, rol, reglas.
    #[serde(default)]
    pub chat_personalidad: String,
    /// IDs de canales donde conversa; vacía = todos.
    #[serde(default)]
    pub chat_canales: Vec<String>,
    /// Espera mínima por usuario, en segundos.
    #[serde(default = "chat_espera_defecto")]
    pub chat_espera_s: u32,
    /// Respuestas diarias por servidor (UTC); 0 = sin límite.
    pub chat_max_diario: u32,
    /// Contador informativo; se ignora al recibir o deserializar los ajustes.
    #[serde(skip_deserializing)]
    pub chat_respuestas_hoy: u32,
    /// Mensajes previos del canal que se le pasan (máximo 30).
    #[serde(default = "chat_contexto_defecto")]
    pub chat_contexto: u32,
    /// Máximo de caracteres del contexto del servidor en el prompt (500–6000).
    #[serde(default = "chat_contexto_max_defecto")]
    pub chat_contexto_max: u32,
    /// Memoria breve por persona (desactivada por defecto).
    #[serde(default)]
    pub chat_memoria: bool,
    /// Respuestas sin mención (desactivadas por defecto).
    #[serde(default)]
    pub chat_espontaneo: ChatEspontaneo,
    /// IDs de usuarios a los que responde; vacía = todos.
    #[serde(default)]
    pub chat_usuarios: Vec<String>,
    #[serde(default)]
    pub chat_roles: Vec<String>,
    #[serde(default)]
    pub chat_consultas: bool,
    #[serde(default)]
    pub chat_consultas_usuarios: Vec<String>,
    #[serde(default)]
    pub chat_consultas_roles: Vec<String>,
    /// Permite dar órdenes al agente desde Discord.
    #[serde(default)]
    pub chat_ordenes: bool,
    /// IDs de usuarios que pueden dar órdenes; vacía = nadie.
    #[serde(default)]
    pub chat_ordenes_usuarios: Vec<String>,
    #[serde(default)]
    pub chat_ordenes_roles: Vec<String>,
    /// Pedir confirmación antes de ejecutar una orden.
    #[serde(default = "ordenes_confirmar_defecto")]
    pub chat_ordenes_confirmar: bool,
    /// Modo personaje: el agente interpreta al personaje dentro de la escena
    /// (los mensajes son lo que dicen otros personajes, no peticiones para
    /// un asistente): puede negarse, dar órdenes en el rol o callarse.
    #[serde(default = "verdadero")]
    pub chat_personaje: bool,
    /// Una sola conversación continua del agente por bot y servidor, que
    /// recuerda los turnos anteriores; la personalidad va en cada turno, así
    /// sigue mandando aunque el agente comprima su contexto.
    #[serde(default = "verdadero")]
    pub chat_sesion_continua: bool,
    /// Máximo de acciones por orden de Discord (1–500).
    #[serde(default = "ordenes_max_acciones_defecto")]
    pub ordenes_max_acciones: u32,
    pub ordenes_permitidas: PermisosOrdenes,
    /// Agente que ejecuta las órdenes.
    #[serde(default = "ordenes_agente_defecto")]
    pub ordenes_agente: String,
    /// Modelo que ejecuta las órdenes.
    #[serde(default = "ordenes_modelo_defecto")]
    pub ordenes_modelo: String,
}

pub const CHAT_CONTEXTO_MAX: u32 = 30;
pub const CHAT_CONTEXTO_CHARS_MIN: u32 = 500;
pub const CHAT_CONTEXTO_CHARS_MAX: u32 = 6000;
pub const CHAT_CONTEXTO_CHARS_DEFECTO: u32 = 1500;

/// Ajusta el límite de caracteres del contexto del servidor al rango permitido.
pub fn limitar_contexto_max(v: u32) -> u32 {
    v.clamp(CHAT_CONTEXTO_CHARS_MIN, CHAT_CONTEXTO_CHARS_MAX)
}

/// Pausa mínima por canal entre respuestas espontáneas (minutos).
pub const ESPONTANEO_PAUSA_DEFECTO: u32 = 10;
pub const ESPONTANEO_PAUSA_MAX: u32 = 1440;
const ESPONTANEO_MAX_PALABRAS: usize = 50;

fn espontaneo_pausa_defecto() -> u32 {
    ESPONTANEO_PAUSA_DEFECTO
}

/// Responder sin mención: solo con palabra clave o por probabilidad.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChatEspontaneo {
    #[serde(default)]
    pub activo: bool,
    /// Palabras clave (sin distinguir mayúsculas).
    #[serde(default)]
    pub palabras: Vec<String>,
    /// Probabilidad de responder a cualquier mensaje, 0–100.
    #[serde(default)]
    pub probabilidad: u32,
    /// Pausa mínima por canal, en minutos.
    #[serde(default = "espontaneo_pausa_defecto")]
    pub pausa_min: u32,
}

impl Default for ChatEspontaneo {
    fn default() -> Self {
        Self {
            activo: false,
            palabras: Vec::new(),
            probabilidad: 0,
            pausa_min: ESPONTANEO_PAUSA_DEFECTO,
        }
    }
}

impl ChatEspontaneo {
    /// Ajusta al rango permitido y limpia la lista de palabras.
    pub fn normalizar(&mut self) {
        self.probabilidad = self.probabilidad.min(100);
        self.pausa_min = self.pausa_min.clamp(1, ESPONTANEO_PAUSA_MAX);
        let mut vistas: Vec<String> = Vec::new();
        for p in &self.palabras {
            let p = p.trim().to_lowercase();
            if !p.is_empty() && !vistas.contains(&p) && vistas.len() < ESPONTANEO_MAX_PALABRAS {
                vistas.push(p);
            }
        }
        self.palabras = vistas;
    }
}

fn ordenes_max_acciones_defecto() -> u32 {
    50
}

fn ordenes_confirmar_defecto() -> bool {
    true
}
fn ordenes_agente_defecto() -> String {
    "claude".into()
}
fn ordenes_modelo_defecto() -> String {
    "sonnet".into()
}

/// True solo si las órdenes están activas y `autor` está en la lista permitida
/// (con la lista vacía, nunca).
pub fn ordenes_activas(ajustes: &GuildSettings, autor: &str, roles: &[String]) -> bool {
    ajustes.chat_ordenes
        && (ajustes.chat_ordenes_usuarios.iter().any(|u| u == autor)
            || roles.iter().any(|r| ajustes.chat_ordenes_roles.contains(r)))
}

fn chat_agente_defecto() -> String {
    "claude".into()
}
fn chat_espera_defecto() -> u32 {
    10
}
fn chat_contexto_defecto() -> u32 {
    10
}
fn verdadero() -> bool {
    true
}
fn chat_contexto_max_defecto() -> u32 {
    CHAT_CONTEXTO_CHARS_DEFECTO
}

impl Default for GuildSettings {
    fn default() -> Self {
        Self {
            enabled_connectors: Vec::new(),
            moderacion_no_preguntar: false,
            alias: None,
            notes: String::new(),
            vigilance_enabled: false,
            destruction: DestructionSettings::default(),
            personality_enabled: false,
            templates_enabled: false,
            chat_agente: chat_agente_defecto(),
            chat_modelo: String::new(),
            chat_personalidad: String::new(),
            chat_canales: Vec::new(),
            chat_espera_s: chat_espera_defecto(),
            chat_max_diario: 200,
            chat_respuestas_hoy: 0,
            chat_contexto: chat_contexto_defecto(),
            chat_contexto_max: chat_contexto_max_defecto(),
            chat_memoria: false,
            chat_espontaneo: ChatEspontaneo::default(),
            chat_usuarios: Vec::new(),
            chat_roles: Vec::new(),
            chat_consultas: false,
            chat_consultas_usuarios: Vec::new(),
            chat_consultas_roles: Vec::new(),
            chat_ordenes: false,
            chat_ordenes_usuarios: Vec::new(),
            chat_ordenes_roles: Vec::new(),
            chat_ordenes_confirmar: ordenes_confirmar_defecto(),
            chat_personaje: true,
            chat_sesion_continua: true,
            ordenes_max_acciones: ordenes_max_acciones_defecto(),
            ordenes_permitidas: PermisosOrdenes::default(),
            ordenes_agente: ordenes_agente_defecto(),
            ordenes_modelo: ordenes_modelo_defecto(),
        }
    }
}

impl GuildSettings {
    /// Corrige valores fuera de rango (agente desconocido, contexto > 30).
    pub fn normalizado(mut self) -> Self {
        if !matches!(self.chat_agente.as_str(), "claude" | "opencode" | "codex") {
            self.chat_agente = chat_agente_defecto();
        }
        self.destruction.normalize();
        self.chat_contexto = self.chat_contexto.min(CHAT_CONTEXTO_MAX);
        self.chat_contexto_max = limitar_contexto_max(self.chat_contexto_max);
        self.chat_espontaneo.normalizar();
        self.ordenes_max_acciones = self.ordenes_max_acciones.clamp(1, 500);
        self
    }
}

pub async fn get_guild_settings(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
) -> Result<GuildSettings> {
    let row = sqlx::query("SELECT data FROM guild_settings WHERE bot_id = ? AND guild_id = ?")
        .bind(bot_id)
        .bind(guild_id)
        .fetch_optional(pool)
        .await?;
    let mut settings = match row {
        Some(r) => {
            let data: String = r.get("data");
            serde_json::from_str::<GuildSettings>(&data)
                .unwrap_or_default()
                .normalizado()
        }
        None => GuildSettings::default(),
    };
    settings.chat_respuestas_hoy = respuestas_del_dia(pool, bot_id, guild_id, &dia_chat()).await?;
    Ok(settings)
}

pub async fn save_guild_settings(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    settings: &GuildSettings,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO guild_settings (bot_id, guild_id, data, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(serde_json::to_string(&settings.clone().normalizado())?)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// Días del presupuesto en UTC, como las fechas guardadas en la BD.
pub fn dia_chat() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

pub async fn respuestas_del_dia(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    dia: &str,
) -> Result<u32> {
    let n: Option<i64> = sqlx::query_scalar(
        "SELECT respuestas FROM chat_diario WHERE bot_id = ? AND guild_id = ? AND dia = ?",
    )
    .bind(bot)
    .bind(guild)
    .bind(dia)
    .fetch_optional(pool)
    .await?;
    Ok(n.unwrap_or(0) as u32)
}

/// Reserva atómica ANTES de gastar: incluso las peticiones simultáneas y los
/// agentes fallidos consumen cupo. Los fallos no permiten reintentos sin límite.
pub async fn reservar_respuesta(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    dia: &str,
    max: u32,
) -> Result<bool> {
    let r = sqlx::query(
        "INSERT INTO chat_diario (bot_id, guild_id, dia, respuestas) VALUES (?, ?, ?, 1)
         ON CONFLICT(bot_id, guild_id, dia) DO UPDATE SET respuestas = respuestas + 1
         WHERE ? = 0 OR respuestas < ?",
    )
    .bind(bot)
    .bind(guild)
    .bind(dia)
    .bind(max)
    .bind(max)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Un único aviso por bot, servidor y día, también después de reiniciar la app.
pub async fn tomar_aviso_diario(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    dia: &str,
    max: u32,
) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE chat_diario SET avisado = 1 WHERE bot_id = ? AND guild_id = ? AND dia = ?
         AND avisado = 0 AND ? > 0 AND respuestas >= ?",
    )
    .bind(bot)
    .bind(guild)
    .bind(dia)
    .bind(max)
    .bind(max)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Nota breve guardada sobre una persona del servidor.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NotaMemoria {
    pub user_id: String,
    pub nota: String,
    pub updated_at: String,
}

pub async fn leer_nota_memoria(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    user: &str,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT nota FROM chat_memoria WHERE bot_id = ? AND guild_id = ? AND user_id = ?",
    )
    .bind(bot)
    .bind(guild)
    .bind(user)
    .fetch_optional(pool)
    .await?)
}

/// Guarda la nota de la persona, reemplazando la anterior.
pub async fn guardar_nota_memoria(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    user: &str,
    nota: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO chat_memoria (bot_id, guild_id, user_id, nota, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id, user_id) DO UPDATE SET nota = excluded.nota, updated_at = excluded.updated_at",
    )
    .bind(bot)
    .bind(guild)
    .bind(user)
    .bind(nota)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn listar_notas_memoria(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
) -> Result<Vec<NotaMemoria>> {
    let rows = sqlx::query(
        "SELECT user_id, nota, updated_at FROM chat_memoria WHERE bot_id = ? AND guild_id = ?
         ORDER BY updated_at DESC",
    )
    .bind(bot)
    .bind(guild)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| NotaMemoria {
            user_id: r.get("user_id"),
            nota: r.get("nota"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn borrar_nota_memoria(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    user: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM chat_memoria WHERE bot_id = ? AND guild_id = ? AND user_id = ?")
        .bind(bot)
        .bind(guild)
        .bind(user)
        .execute(pool)
        .await?;
    Ok(())
}

/// Conversación continua del chat: (agente, id de sesión) guardada para el bot
/// y el servidor, o `None`.
pub async fn leer_sesion_chat(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
) -> Result<Option<(String, String)>> {
    Ok(sqlx::query_as::<_, (String, String)>(
        "SELECT agente, session_id FROM chat_sesiones WHERE bot_id = ? AND guild_id = ?",
    )
    .bind(bot)
    .bind(guild)
    .fetch_optional(pool)
    .await?)
}

pub async fn guardar_sesion_chat(
    pool: &SqlitePool,
    bot: &str,
    guild: &str,
    agente: &str,
    sesion: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO chat_sesiones (bot_id, guild_id, agente, session_id, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id) DO UPDATE SET agente = excluded.agente,
         session_id = excluded.session_id, updated_at = excluded.updated_at",
    )
    .bind(bot)
    .bind(guild)
    .bind(agente)
    .bind(sesion)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// Olvida la conversación continua: el siguiente mensaje empieza una nueva.
pub async fn borrar_sesion_chat(pool: &SqlitePool, bot: &str, guild: &str) -> Result<()> {
    sqlx::query("DELETE FROM chat_sesiones WHERE bot_id = ? AND guild_id = ?")
        .bind(bot)
        .bind(guild)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn borrar_todas_notas_memoria(pool: &SqlitePool, bot: &str, guild: &str) -> Result<()> {
    sqlx::query("DELETE FROM chat_memoria WHERE bot_id = ? AND guild_id = ?")
        .bind(bot)
        .bind(guild)
        .execute(pool)
        .await?;
    Ok(())
}

// Plan del servidor y conversación del asistente IA (por bot y servidor)
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConversacionAsistente {
    #[serde(default)]
    pub lectura_confirmada: u32,
    pub agente: String,
    pub modelo: String,
    pub session_id: Option<String>,
    pub mensajes: serde_json::Value,
}

pub async fn leer_plan(pool: &SqlitePool, bot_id: &str, guild_id: &str) -> Result<String> {
    let row = sqlx::query("SELECT contenido FROM plan_servidor WHERE bot_id = ? AND guild_id = ?")
        .bind(bot_id)
        .bind(guild_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get("contenido")).unwrap_or_default())
}

pub async fn guardar_plan(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    contenido: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO plan_servidor (bot_id, guild_id, contenido, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id) DO UPDATE SET contenido = excluded.contenido, updated_at = excluded.updated_at",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(contenido)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn leer_contexto(pool: &SqlitePool, bot_id: &str, guild_id: &str) -> Result<String> {
    let row =
        sqlx::query("SELECT contenido FROM contexto_servidor WHERE bot_id = ? AND guild_id = ?")
            .bind(bot_id)
            .bind(guild_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.get("contenido")).unwrap_or_default())
}

pub async fn guardar_contexto(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    contenido: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO contexto_servidor (bot_id, guild_id, contenido, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id) DO UPDATE SET contenido = excluded.contenido, updated_at = excluded.updated_at",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(contenido)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// Conversación guardada. Si `agente` se indica y no es el de la conversación,
/// esta se descarta (la sesión de un agente no sirve para otro) y devuelve `None`.
pub async fn leer_conversacion(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    tipo: &str,
    agente: Option<&str>,
) -> Result<Option<ConversacionAsistente>> {
    let row = sqlx::query(
        "SELECT agente, modelo, session_id, mensajes, lectura_confirmada FROM conversacion_asistente
         WHERE bot_id = ? AND guild_id = ? AND tipo = ?",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(tipo)
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let guardado: String = r.get("agente");
    if agente.is_some_and(|a| a != guardado) {
        borrar_conversacion(pool, bot_id, guild_id, tipo).await?;
        return Ok(None);
    }
    let mensajes: String = r.get("mensajes");
    Ok(Some(ConversacionAsistente {
        lectura_confirmada: r.get("lectura_confirmada"),
        agente: guardado,
        modelo: r.get("modelo"),
        session_id: r.get("session_id"),
        mensajes: serde_json::from_str(&mensajes).unwrap_or_else(|_| serde_json::json!([])),
    }))
}

pub async fn guardar_conversacion(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    tipo: &str,
    c: &ConversacionAsistente,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO conversacion_asistente
            (bot_id, guild_id, tipo, agente, modelo, session_id, mensajes, updated_at, lectura_confirmada)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(bot_id, guild_id, tipo) DO UPDATE SET agente = excluded.agente,
            modelo = excluded.modelo, session_id = excluded.session_id,
            mensajes = excluded.mensajes, updated_at = excluded.updated_at,
            lectura_confirmada = excluded.lectura_confirmada",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(tipo)
    .bind(&c.agente)
    .bind(&c.modelo)
    .bind(&c.session_id)
    .bind(serde_json::to_string(&c.mensajes)?)
    .bind(chrono::Utc::now().to_rfc3339())
    .bind(c.lectura_confirmada)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn borrar_conversacion(
    pool: &SqlitePool,
    bot_id: &str,
    guild_id: &str,
    tipo: &str,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM conversacion_asistente WHERE bot_id = ? AND guild_id = ? AND tipo = ?",
    )
    .bind(bot_id)
    .bind(guild_id)
    .bind(tipo)
    .execute(pool)
    .await?;
    Ok(())
}

/// Un aviso guardado a un miembro.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Aviso {
    pub id: i64,
    pub guild_id: String,
    pub user_id: String,
    pub motivo: String,
    pub mensaje_id: Option<String>,
    pub autor: String,
    pub fecha: String,
}

/// Guarda un aviso y devuelve cuántos lleva ya el usuario (incluido este).
pub async fn guardar_aviso(
    pool: &SqlitePool,
    guild_id: &str,
    user_id: &str,
    motivo: &str,
    mensaje_id: Option<&str>,
    autor: &str,
) -> Result<(Aviso, i64)> {
    let fecha = chrono::Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO avisos (guild_id, user_id, motivo, mensaje_id, autor, fecha) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(guild_id)
    .bind(user_id)
    .bind(motivo)
    .bind(mensaje_id)
    .bind(autor)
    .bind(&fecha)
    .execute(pool)
    .await?;
    let total = contar_avisos(pool, guild_id, user_id).await?;
    let aviso = Aviso {
        id: res.last_insert_rowid(),
        guild_id: guild_id.into(),
        user_id: user_id.into(),
        motivo: motivo.into(),
        mensaje_id: mensaje_id.map(String::from),
        autor: autor.into(),
        fecha,
    };
    Ok((aviso, total))
}

pub async fn contar_avisos(pool: &SqlitePool, guild_id: &str, user_id: &str) -> Result<i64> {
    let row = sqlx::query("SELECT COUNT(*) AS n FROM avisos WHERE guild_id = ? AND user_id = ?")
        .bind(guild_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.get("n"))
}

/// Recuento de avisos por usuario del servidor (o solo de `user_id`), de más a menos.
pub async fn recuento_avisos(
    pool: &SqlitePool,
    guild_id: &str,
    user_id: Option<&str>,
) -> Result<Vec<(String, i64)>> {
    let rows = sqlx::query(
        "SELECT user_id, COUNT(*) AS n FROM avisos WHERE guild_id = ? AND (? IS NULL OR user_id = ?)
         GROUP BY user_id ORDER BY n DESC, user_id",
    )
    .bind(guild_id)
    .bind(user_id)
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("user_id"), r.get("n")))
        .collect())
}

/// Últimos `limite` avisos del servidor (o solo de `user_id`), el más reciente primero.
pub async fn ultimos_avisos(
    pool: &SqlitePool,
    guild_id: &str,
    user_id: Option<&str>,
    limite: i64,
) -> Result<Vec<Aviso>> {
    let rows = sqlx::query(
        "SELECT id, guild_id, user_id, motivo, mensaje_id, autor, fecha FROM avisos
         WHERE guild_id = ? AND (? IS NULL OR user_id = ?) ORDER BY id DESC LIMIT ?",
    )
    .bind(guild_id)
    .bind(user_id)
    .bind(user_id)
    .bind(limite)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Aviso {
            id: r.get("id"),
            guild_id: r.get("guild_id"),
            user_id: r.get("user_id"),
            motivo: r.get("motivo"),
            mensaje_id: r.get("mensaje_id"),
            autor: r.get("autor"),
            fecha: r.get("fecha"),
        })
        .collect())
}

#[cfg(test)]
mod asistente_datos_tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool_temporal(nombre: &str) -> (SqlitePool, std::path::PathBuf) {
        let ruta = std::env::temp_dir().join(format!(
            "argus_test_asist_{}_{}.db",
            nombre,
            std::process::id()
        ));
        let _ = std::fs::remove_file(&ruta);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!("sqlite://{}?mode=rwc", ruta.display()))
            .await
            .expect("BD temporal");
        run_migrations(&pool).await.expect("migraciones");
        (pool, ruta)
    }

    fn conv(agente: &str, sesion: Option<&str>) -> ConversacionAsistente {
        ConversacionAsistente {
            lectura_confirmada: 0,
            agente: agente.into(),
            modelo: "m1".into(),
            session_id: sesion.map(String::from),
            mensajes: serde_json::json!([{"rol": "user", "texto": "hola"}]),
        }
    }

    #[tokio::test]
    async fn plan_se_guarda_y_se_lee() {
        let (pool, ruta) = pool_temporal("plan").await;
        assert_eq!(leer_plan(&pool, "b1", "g1").await.unwrap(), "");
        guardar_plan(&pool, "b1", "g1", "# Plan").await.unwrap();
        assert_eq!(leer_plan(&pool, "b1", "g1").await.unwrap(), "# Plan");
        guardar_plan(&pool, "b1", "g1", "# Nuevo").await.unwrap();
        assert_eq!(leer_plan(&pool, "b1", "g1").await.unwrap(), "# Nuevo");
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn contexto_se_guarda_y_se_lee_por_servidor() {
        let (pool, ruta) = pool_temporal("contexto").await;
        assert_eq!(leer_contexto(&pool, "b1", "g1").await.unwrap(), "");
        guardar_contexto(&pool, "b1", "g1", "Pirates")
            .await
            .unwrap();
        guardar_contexto(&pool, "b1", "g2", "Space").await.unwrap();
        guardar_contexto(&pool, "b2", "g1", "Farm").await.unwrap();
        assert_eq!(leer_contexto(&pool, "b1", "g1").await.unwrap(), "Pirates");
        assert_eq!(leer_contexto(&pool, "b1", "g2").await.unwrap(), "Space");
        assert_eq!(leer_contexto(&pool, "b2", "g1").await.unwrap(), "Farm");
        guardar_contexto(&pool, "b1", "g1", "Navy").await.unwrap();
        assert_eq!(leer_contexto(&pool, "b1", "g1").await.unwrap(), "Navy");
        // independiente del plan
        assert_eq!(leer_plan(&pool, "b1", "g1").await.unwrap(), "");
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn cada_servidor_y_bot_tiene_lo_suyo() {
        let (pool, ruta) = pool_temporal("aislado").await;
        guardar_plan(&pool, "b1", "g1", "uno").await.unwrap();
        guardar_plan(&pool, "b1", "g2", "dos").await.unwrap();
        guardar_plan(&pool, "b2", "g1", "tres").await.unwrap();
        assert_eq!(leer_plan(&pool, "b1", "g1").await.unwrap(), "uno");
        assert_eq!(leer_plan(&pool, "b1", "g2").await.unwrap(), "dos");
        assert_eq!(leer_plan(&pool, "b2", "g1").await.unwrap(), "tres");
        const T: &str = "construccion";
        guardar_conversacion(&pool, "b1", "g1", T, &conv("claude", Some("s1")))
            .await
            .unwrap();
        guardar_conversacion(&pool, "b1", "g2", T, &conv("opencode", Some("s2")))
            .await
            .unwrap();
        let a = leer_conversacion(&pool, "b1", "g1", T, None).await.unwrap();
        let b = leer_conversacion(&pool, "b1", "g2", T, None).await.unwrap();
        assert_eq!(a.unwrap().session_id.as_deref(), Some("s1"));
        assert_eq!(b.unwrap().session_id.as_deref(), Some("s2"));
        assert!(leer_conversacion(&pool, "b2", "g1", T, None)
            .await
            .unwrap()
            .is_none());
        borrar_conversacion(&pool, "b1", "g1", T).await.unwrap();
        assert!(leer_conversacion(&pool, "b1", "g1", T, None)
            .await
            .unwrap()
            .is_none());
        assert!(leer_conversacion(&pool, "b1", "g2", T, None)
            .await
            .unwrap()
            .is_some());
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn construccion_y_moderacion_no_se_mezclan() {
        let (pool, ruta) = pool_temporal("tipos").await;
        let (c, m) = ("construccion", "moderacion");
        guardar_conversacion(&pool, "b1", "g1", c, &conv("claude", Some("sc")))
            .await
            .unwrap();
        assert!(leer_conversacion(&pool, "b1", "g1", m, None)
            .await
            .unwrap()
            .is_none());
        guardar_conversacion(&pool, "b1", "g1", m, &conv("claude", Some("sm")))
            .await
            .unwrap();
        let lc = leer_conversacion(&pool, "b1", "g1", c, None).await.unwrap();
        let lm = leer_conversacion(&pool, "b1", "g1", m, None).await.unwrap();
        assert_eq!(lc.unwrap().session_id.as_deref(), Some("sc"));
        assert_eq!(lm.unwrap().session_id.as_deref(), Some("sm"));
        // cambiar de agente en moderación no toca la de construcción
        assert!(leer_conversacion(&pool, "b1", "g1", m, Some("opencode"))
            .await
            .unwrap()
            .is_none());
        assert!(leer_conversacion(&pool, "b1", "g1", c, None)
            .await
            .unwrap()
            .is_some());
        borrar_conversacion(&pool, "b1", "g1", c).await.unwrap();
        assert!(leer_conversacion(&pool, "b1", "g1", c, None)
            .await
            .unwrap()
            .is_none());
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn conversacion_guarda_sesion_y_mensajes() {
        let (pool, ruta) = pool_temporal("conv").await;
        let c = conv("claude", Some("sess-9"));
        guardar_conversacion(&pool, "b1", "g1", "construccion", &c)
            .await
            .unwrap();
        let leida = leer_conversacion(&pool, "b1", "g1", "construccion", Some("claude"))
            .await
            .unwrap();
        assert_eq!(leida, Some(c));
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn cambiar_de_agente_descarta_la_conversacion() {
        let (pool, ruta) = pool_temporal("cambio").await;
        guardar_conversacion(
            &pool,
            "b1",
            "g1",
            "construccion",
            &conv("claude", Some("s1")),
        )
        .await
        .unwrap();
        let otra = leer_conversacion(&pool, "b1", "g1", "construccion", Some("opencode"))
            .await
            .unwrap();
        assert!(otra.is_none());
        // ya no queda nada, ni siquiera volviendo al agente anterior
        assert!(leer_conversacion(&pool, "b1", "g1", "construccion", None)
            .await
            .unwrap()
            .is_none());
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }
}

#[cfg(test)]
mod guild_settings_tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn moderacion_no_preguntar_se_recuerda_al_reabrir_y_aisla_servidores() {
        let (pool, ruta) = pool_temporal("moderacion_confirmacion").await;
        let antiguo: GuildSettings = serde_json::from_str(r#"{"notes":"anterior"}"#).unwrap();
        assert!(!antiguo.moderacion_no_preguntar);
        let mut ajustes = get_guild_settings(&pool, "b1", "g1").await.unwrap();
        assert!(!ajustes.moderacion_no_preguntar);
        ajustes.moderacion_no_preguntar = true;
        ajustes.notes = "conservar ajustes".into();
        save_guild_settings(&pool, "b1", "g1", &ajustes)
            .await
            .unwrap();
        let conversacion = ConversacionAsistente {
            agente: "codex".into(),
            lectura_confirmada: 1000,
            mensajes: serde_json::json!([]),
            ..Default::default()
        };
        guardar_conversacion(&pool, "b1", "g1", "moderacion", &conversacion)
            .await
            .unwrap();
        pool.close().await;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!("sqlite://{}", ruta.display()))
            .await
            .unwrap();
        let guardado = get_guild_settings(&pool, "b1", "g1").await.unwrap();
        assert!(guardado.moderacion_no_preguntar);
        assert_eq!(guardado.notes, "conservar ajustes");
        assert!(
            !get_guild_settings(&pool, "b1", "g2")
                .await
                .unwrap()
                .moderacion_no_preguntar
        );
        assert!(
            !get_guild_settings(&pool, "b2", "g1")
                .await
                .unwrap()
                .moderacion_no_preguntar
        );
        assert_eq!(
            leer_conversacion(&pool, "b1", "g1", "moderacion", Some("codex"))
                .await
                .unwrap()
                .unwrap()
                .lectura_confirmada,
            1000
        );
        assert!(leer_conversacion(&pool, "b1", "g1", "construccion", None)
            .await
            .unwrap()
            .is_none());
        borrar_conversacion(&pool, "b1", "g1", "moderacion")
            .await
            .unwrap();
        assert!(leer_conversacion(&pool, "b1", "g1", "moderacion", None)
            .await
            .unwrap()
            .is_none());
        // Reiniciar la conversación no revoca la preferencia del servidor.
        assert!(
            get_guild_settings(&pool, "b1", "g1")
                .await
                .unwrap()
                .moderacion_no_preguntar
        );
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    async fn pool_temporal(nombre: &str) -> (SqlitePool, std::path::PathBuf) {
        let ruta =
            std::env::temp_dir().join(format!("argus_test_{}_{}.db", nombre, std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!("sqlite://{}?mode=rwc", ruta.display()))
            .await
            .expect("BD temporal");
        run_migrations(&pool).await.expect("migraciones");
        (pool, ruta)
    }

    #[tokio::test]
    async fn permisos_ordenes_defaults_antiguos_y_persistencia() {
        let (pool, ruta) = pool_temporal("permisos_ordenes").await;
        let esperado = PermisosOrdenes {
            estructura: true,
            borrar_canales_roles: false,
            silenciar: true,
            expulsar: true,
            banear: false,
            borrar_mensajes: true,
            avisos: true,
        };
        assert_eq!(PermisosOrdenes::default(), esperado);
        assert_eq!(
            get_guild_settings(&pool, "b1", "g1")
                .await
                .unwrap()
                .ordenes_permitidas,
            esperado
        );
        // Simula datos anteriores a este ajuste, ya guardados en guild_settings.
        sqlx::query(
            "INSERT INTO guild_settings (bot_id, guild_id, data, updated_at) VALUES (?, ?, ?, ?)",
        )
        .bind("b1")
        .bind("g1")
        .bind(r#"{"notes":"legacy","chat_ordenes":true}"#)
        .bind("2026-01-01T00:00:00Z")
        .execute(&pool)
        .await
        .unwrap();
        let mut s = get_guild_settings(&pool, "b1", "g1").await.unwrap();
        assert_eq!(s.ordenes_permitidas, esperado);
        assert_eq!(s.notes, "legacy");
        s.ordenes_permitidas = PermisosOrdenes {
            estructura: false,
            borrar_canales_roles: true,
            silenciar: false,
            expulsar: false,
            banear: true,
            borrar_mensajes: false,
            avisos: false,
        };
        save_guild_settings(&pool, "b1", "g1", &s).await.unwrap();
        assert_eq!(get_guild_settings(&pool, "b1", "g1").await.unwrap(), s);
        assert_eq!(
            get_guild_settings(&pool, "b1", "g2")
                .await
                .unwrap()
                .ordenes_permitidas,
            esperado
        );
        assert_eq!(
            get_guild_settings(&pool, "b2", "g1")
                .await
                .unwrap()
                .ordenes_permitidas,
            esperado
        );
        let parcial: PermisosOrdenes = serde_json::from_str(r#"{"estructura":false}"#).unwrap();
        assert!(!parcial.estructura && parcial.silenciar && !parcial.banear);
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn sin_ajustes_guardados_devuelve_valores_por_defecto() {
        let (pool, ruta) = pool_temporal("defecto").await;
        let s = get_guild_settings(&pool, "b1", "g1").await.unwrap();
        assert_eq!(s, GuildSettings::default());
        assert!(!s.vigilance_enabled && !s.personality_enabled && !s.templates_enabled);
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn guarda_y_lee_ajustes_separados_por_servidor_y_bot() {
        let (pool, ruta) = pool_temporal("guardar").await;
        let a = GuildSettings {
            alias: Some("Principal".into()),
            notes: "notas".into(),
            vigilance_enabled: true,
            ..Default::default()
        };
        save_guild_settings(&pool, "b1", "g1", &a).await.unwrap();
        assert_eq!(get_guild_settings(&pool, "b1", "g1").await.unwrap(), a);
        assert_eq!(
            get_guild_settings(&pool, "b1", "g2").await.unwrap(),
            GuildSettings::default()
        );
        assert_eq!(
            get_guild_settings(&pool, "b2", "g1").await.unwrap(),
            GuildSettings::default()
        );
        let b = GuildSettings {
            templates_enabled: true,
            ..a.clone()
        };
        save_guild_settings(&pool, "b1", "g1", &b).await.unwrap();
        assert_eq!(get_guild_settings(&pool, "b1", "g1").await.unwrap(), b);
        pool.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn json_parcial_usa_valores_por_defecto() {
        let s: GuildSettings = serde_json::from_str("{\"notes\":\"x\"}").unwrap();
        assert_eq!(s.notes, "x");
        assert!(!s.personality_enabled);
    }

    #[test]
    fn limite_de_ordenes_se_normaliza() {
        for (entrada, esperado) in [(0, 1), (1, 1), (50, 50), (500, 500), (501, 500)] {
            let s = GuildSettings {
                ordenes_max_acciones: entrada,
                ..Default::default()
            }
            .normalizado();
            assert_eq!(s.ordenes_max_acciones, esperado);
        }
    }

    #[test]
    fn los_ajustes_de_chat_tienen_valores_por_defecto() {
        let s = GuildSettings::default();
        assert_eq!(s.chat_agente, "claude");
        assert!(s.chat_modelo.is_empty() && s.chat_personalidad.is_empty());
        assert!(s.chat_canales.is_empty());
        assert_eq!(s.chat_espera_s, 10);
        assert_eq!(s.chat_contexto, 10);
    }

    #[test]
    fn configuracion_antigua_sin_campos_de_chat_se_lee_con_defectos() {
        let antigua = "{\"alias\":\"A\",\"notes\":\"n\",\"vigilance_enabled\":true,\
                       \"personality_enabled\":true,\"templates_enabled\":false}";
        let s: GuildSettings = serde_json::from_str(antigua).unwrap();
        assert!(s.personality_enabled && s.vigilance_enabled);
        assert_eq!(s.alias.as_deref(), Some("A"));
        assert_eq!(s.chat_agente, "claude");
        assert!(s.chat_canales.is_empty());
        assert_eq!((s.chat_espera_s, s.chat_contexto), (10, 10));
        assert!(!s.chat_consultas);
        assert!(s.chat_consultas_usuarios.is_empty() && s.chat_consultas_roles.is_empty());
    }

    #[test]
    fn los_ajustes_de_ordenes_y_usuarios_tienen_valores_por_defecto() {
        let s = GuildSettings::default();
        assert!(s.chat_usuarios.is_empty());
        assert!(!s.chat_ordenes);
        assert!(s.chat_ordenes_usuarios.is_empty());
        assert!(s.chat_ordenes_confirmar);
        assert_eq!(s.ordenes_max_acciones, 50);
        assert_eq!(s.ordenes_agente, "claude");
        assert_eq!(s.ordenes_modelo, "sonnet");
    }

    #[test]
    fn configuracion_antigua_sin_campos_de_ordenes_se_lee_con_defectos() {
        let antigua = "{\"notes\":\"n\",\"chat_agente\":\"opencode\",\"chat_contexto\":5}";
        let s: GuildSettings = serde_json::from_str(antigua).unwrap();
        assert_eq!(s.chat_agente, "opencode");
        assert_eq!(s.chat_contexto, 5);
        assert!(s.chat_usuarios.is_empty());
        assert!(!s.chat_ordenes && s.chat_ordenes_confirmar);
        assert_eq!(s.ordenes_max_acciones, 50);
        assert!(s.chat_ordenes_usuarios.is_empty());
        assert_eq!(
            (s.ordenes_agente.as_str(), s.ordenes_modelo.as_str()),
            ("claude", "sonnet")
        );
    }

    #[test]
    fn ordenes_activas_exige_interruptor_y_autor_en_la_lista() {
        let mut s = GuildSettings::default();
        assert!(!ordenes_activas(&s, "42", &[]));
        s.chat_ordenes = true;
        assert!(!ordenes_activas(&s, "42", &[]), "lista vacía: nunca");
        s.chat_ordenes_usuarios = vec!["42".into()];
        assert!(ordenes_activas(&s, "42", &[]));
        assert!(!ordenes_activas(&s, "43", &[]));
        s.chat_ordenes = false;
        assert!(!ordenes_activas(&s, "42", &[]));
    }

    #[test]
    fn ordenes_admiten_usuario_o_rol_y_ajustes_antiguos() {
        let mut s: GuildSettings =
            serde_json::from_str(r#"{"chat_usuarios":["42"],"chat_ordenes_usuarios":["42"]}"#)
                .unwrap();
        assert!(s.chat_roles.is_empty() && s.chat_ordenes_roles.is_empty());
        assert!(!ordenes_activas(&s, "42", &["7".into()]));
        s.chat_ordenes = true;
        s.chat_ordenes_usuarios.clear();
        assert!(!ordenes_activas(&s, "42", &[]));
        s.chat_ordenes_usuarios.push("42".into());
        assert!(ordenes_activas(&s, "42", &[]));
        assert!(!ordenes_activas(&s, "43", &[]));
        s.chat_ordenes_usuarios.clear();
        s.chat_ordenes_roles.push("7".into());
        assert!(ordenes_activas(&s, "43", &["7".into()]));
        assert!(!ordenes_activas(&s, "43", &["8".into()]));
        s.chat_ordenes = false;
        assert!(!ordenes_activas(&s, "43", &["7".into()]));
    }

    #[test]
    fn contexto_max_defecto_y_ajuste_de_rango() {
        assert_eq!(GuildSettings::default().chat_contexto_max, 1500);
        let antigua: GuildSettings = serde_json::from_str("{\"notes\":\"n\"}").unwrap();
        assert_eq!(antigua.chat_contexto_max, 1500);
        for (entrada, esperado) in [
            (0, 500),
            (499, 500),
            (500, 500),
            (3000, 3000),
            (6000, 6000),
            (6001, 6000),
            (u32::MAX, 6000),
        ] {
            let s = GuildSettings {
                chat_contexto_max: entrada,
                ..Default::default()
            }
            .normalizado();
            assert_eq!(s.chat_contexto_max, esperado);
        }
    }

    #[test]
    fn normalizado_limita_contexto_y_agente() {
        let s = GuildSettings {
            chat_agente: "otro".into(),
            chat_contexto: 99,
            ..Default::default()
        }
        .normalizado();
        assert_eq!(s.chat_agente, "claude");
        assert_eq!(s.chat_contexto, 30);
        let o = GuildSettings {
            chat_agente: "opencode".into(),
            ..Default::default()
        }
        .normalizado();
        assert_eq!(o.chat_agente, "opencode");
        let codex = GuildSettings {
            chat_agente: "codex".into(),
            chat_modelo: "default".into(),
            ordenes_agente: "codex".into(),
            ordenes_modelo: "default".into(),
            ..Default::default()
        };
        assert_eq!(codex.clone().normalizado(), codex);
        assert_eq!(
            serde_json::from_str::<GuildSettings>(&serde_json::to_string(&codex).unwrap()).unwrap(),
            codex
        );
    }
}

#[cfg(test)]
mod abrir_bd_tests {
    use super::*;

    #[tokio::test]
    async fn crea_la_bd_aplica_migraciones_y_se_reabre() {
        let dir = std::env::temp_dir().join(format!("argus_abrir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ruta = dir.join("argus").join(DB_NAME);

        let pool = abrir_bd(&ruta).await.expect("primera apertura");
        assert!(ruta.exists());
        assert!(list_bots(&pool).await.expect("tabla bots").is_empty());
        pool.close().await;

        // Reabrir una BD existente no falla (migraciones ya aplicadas)
        let pool = abrir_bd(&ruta).await.expect("segunda apertura");
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn carpeta_config_coincide_con_la_de_tauri() {
        use std::path::PathBuf;
        let entorno = |pares: &'static [(&'static str, &'static str)]| {
            move |v: &str| {
                pares
                    .iter()
                    .find(|(k, _)| *k == v)
                    .map(|(_, x)| std::ffi::OsString::from(x))
            }
        };
        let todo = entorno(&[
            ("APPDATA", "C:/Users/u/AppData/Roaming"),
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "/xdg"),
        ]);
        let esperado = if cfg!(windows) {
            PathBuf::from("C:/Users/u/AppData/Roaming")
        } else if cfg!(target_os = "macos") {
            PathBuf::from("/home/u/Library/Application Support")
        } else {
            PathBuf::from("/xdg")
        };
        assert_eq!(super::carpeta_config(todo).unwrap(), esperado);
        assert!(super::carpeta_config(entorno(&[])).is_err());
        if cfg!(all(unix, not(target_os = "macos"))) {
            let sin_xdg = entorno(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "")]);
            assert_eq!(
                super::carpeta_config(sin_xdg).unwrap(),
                PathBuf::from("/home/u/.config")
            );
        }
    }

    #[tokio::test]
    async fn abrir_bd_por_ruta_respeta_argus_db() {
        let dir = std::env::temp_dir().join(format!("argus_envdb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let por_defecto = dir.join("defecto").join(DB_NAME);
        let forzada = dir.join("forzada").join(DB_NAME);

        std::env::remove_var(VAR_RUTA_BD);
        assert_eq!(ruta_efectiva(&por_defecto), por_defecto);

        std::env::set_var(VAR_RUTA_BD, &forzada);
        assert_eq!(ruta_efectiva(&por_defecto), forzada);
        let pool = abrir_bd_por_ruta(&por_defecto).await.expect("abrir");
        std::env::remove_var(VAR_RUTA_BD);
        assert!(forzada.exists());
        assert!(!por_defecto.exists());
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_chat_diario {
    use super::*;

    async fn pool() -> SqlitePool {
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        run_migrations(&p).await.unwrap();
        p
    }

    #[tokio::test]
    async fn cupo_atomico_aislado_y_aviso_unico_con_rafaga() {
        let p = pool().await;
        let mut tareas = Vec::new();
        for _ in 0..50 {
            let p = p.clone();
            tareas.push(tokio::spawn(async move {
                let acepta = reservar_respuesta(&p, "bot", "guild", "2026-11-17", 7)
                    .await
                    .unwrap();
                let avisa = tomar_aviso_diario(&p, "bot", "guild", "2026-11-17", 7)
                    .await
                    .unwrap();
                (acepta as u32, avisa as u32)
            }));
        }
        let (mut aceptadas, mut avisos) = (0, 0);
        for t in tareas {
            let (a, v) = t.await.unwrap();
            aceptadas += a;
            avisos += v;
        }
        assert_eq!((aceptadas, avisos), (7, 1));
        assert_eq!(
            respuestas_del_dia(&p, "bot", "guild", "2026-11-17")
                .await
                .unwrap(),
            7
        );
        assert!(reservar_respuesta(&p, "otro", "guild", "2026-11-17", 7)
            .await
            .unwrap());
        assert!(reservar_respuesta(&p, "bot", "otro", "2026-11-17", 7)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn reinicio_diario_y_cero_sin_tope() {
        let p = pool().await;
        for dia in ["2026-11-17", "2026-11-18"] {
            assert_eq!(
                respuestas_del_dia(&p, "bot", "guild", dia).await.unwrap(),
                0
            );
            assert!(!tomar_aviso_diario(&p, "bot", "guild", dia, 1)
                .await
                .unwrap());
            assert!(reservar_respuesta(&p, "bot", "guild", dia, 1)
                .await
                .unwrap());
            assert!(!reservar_respuesta(&p, "bot", "guild", dia, 1)
                .await
                .unwrap());
            assert!(tomar_aviso_diario(&p, "bot", "guild", dia, 1)
                .await
                .unwrap());
            assert!(!tomar_aviso_diario(&p, "bot", "guild", dia, 1)
                .await
                .unwrap());
        }
        for _ in 0..210 {
            assert!(reservar_respuesta(&p, "bot", "guild", "2026-11-18", 0)
                .await
                .unwrap());
            assert!(!tomar_aviso_diario(&p, "bot", "guild", "2026-11-18", 0)
                .await
                .unwrap());
        }
        assert_eq!(
            respuestas_del_dia(&p, "bot", "guild", "2026-11-18")
                .await
                .unwrap(),
            211
        );
    }

    #[tokio::test]
    async fn reiniciar_app_o_guardar_ajustes_no_borra_cupo_ni_aviso() {
        let ruta = std::env::temp_dir()
            .join(format!("argus-cupo-{}", uuid::Uuid::new_v4()))
            .join("argus.db");
        let p = abrir_bd(&ruta).await.unwrap();
        let s: GuildSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.chat_max_diario, 200);
        let s = GuildSettings {
            chat_max_diario: 1,
            ..s
        };
        save_guild_settings(&p, "bot", "guild", &s).await.unwrap();
        assert!(reservar_respuesta(&p, "bot", "guild", &dia_chat(), 1)
            .await
            .unwrap());
        assert!(tomar_aviso_diario(&p, "bot", "guild", &dia_chat(), 1)
            .await
            .unwrap());
        p.close().await;
        let p = abrir_bd(&ruta).await.unwrap();
        let mut leida = get_guild_settings(&p, "bot", "guild").await.unwrap();
        assert_eq!((leida.chat_max_diario, leida.chat_respuestas_hoy), (1, 1));
        leida.chat_respuestas_hoy = 0;
        save_guild_settings(&p, "bot", "guild", &leida)
            .await
            .unwrap();
        assert_eq!(
            get_guild_settings(&p, "bot", "guild")
                .await
                .unwrap()
                .chat_respuestas_hoy,
            1
        );
        assert!(!reservar_respuesta(&p, "bot", "guild", &dia_chat(), 1)
            .await
            .unwrap());
        assert!(!tomar_aviso_diario(&p, "bot", "guild", &dia_chat(), 1)
            .await
            .unwrap());
        p.close().await;
        let _ = std::fs::remove_file(ruta);
    }

    #[tokio::test]
    async fn memoria_por_persona_guarda_reemplaza_y_borra() {
        let pool = pool().await;
        assert!(!GuildSettings::default().chat_memoria);
        assert!(
            !serde_json::from_str::<GuildSettings>("{}")
                .unwrap()
                .chat_memoria
        );
        assert_eq!(
            leer_nota_memoria(&pool, "b", "g", "u1").await.unwrap(),
            None
        );
        guardar_nota_memoria(&pool, "b", "g", "u1", "uno")
            .await
            .unwrap();
        guardar_nota_memoria(&pool, "b", "g", "u1", "dos")
            .await
            .unwrap();
        guardar_nota_memoria(&pool, "b", "g", "u2", "otra")
            .await
            .unwrap();
        guardar_nota_memoria(&pool, "b", "g2", "u1", "otro servidor")
            .await
            .unwrap();
        assert_eq!(
            leer_nota_memoria(&pool, "b", "g", "u1")
                .await
                .unwrap()
                .as_deref(),
            Some("dos")
        );
        assert_eq!(
            listar_notas_memoria(&pool, "b", "g").await.unwrap().len(),
            2
        );
        borrar_nota_memoria(&pool, "b", "g", "u1").await.unwrap();
        assert_eq!(
            leer_nota_memoria(&pool, "b", "g", "u1").await.unwrap(),
            None
        );
        assert_eq!(
            listar_notas_memoria(&pool, "b", "g").await.unwrap().len(),
            1
        );
        borrar_todas_notas_memoria(&pool, "b", "g").await.unwrap();
        assert!(listar_notas_memoria(&pool, "b", "g")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(
            listar_notas_memoria(&pool, "b", "g2").await.unwrap().len(),
            1
        );
        pool.close().await;
    }
}
