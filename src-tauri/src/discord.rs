//! Cliente de Discord (REST) sobre twilight-http con URL base configurable.

use twilight_http::client::ClientBuilder;
use twilight_http::error::ErrorType;
use twilight_http::request::AuditLogReason;
use twilight_http::Client;

/// Construye un cliente de Discord a partir de un token.
///
/// Si `base_url` es `Some("host:puerto")`, las peticiones van por HTTP a ese
/// proxy (Discord falso en tests) y se desactiva el rate-limiter local.
/// Con `None` se usa la API oficial de Discord.
pub fn build_client(token: &str, base_url: Option<&str>) -> std::sync::Arc<Client> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    // Un cliente por (token, URL) reutilizado: el control de límites de
    // velocidad de twilight vive dentro del cliente. Con uno nuevo en cada
    // petición, las operaciones masivas (aplicar una propuesta grande, buscar
    // en todos los canales) chocaban con el 429 de Discord.
    // Con una URL de pruebas (Discord falso, sin límites) se crea uno nuevo:
    // los puertos de los servidores falsos se reutilizan entre tests y un
    // cliente guardado conservaría conexiones a un servidor ya cerrado.
    if let Some(url) = base_url {
        return Arc::new(
            ClientBuilder::new()
                .token(token.to_string())
                .proxy(url.to_string(), true)
                .ratelimiter(None)
                .build(),
        );
    }
    static CLIENTES: OnceLock<Mutex<HashMap<String, Arc<Client>>>> = OnceLock::new();
    let mut clientes = CLIENTES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    clientes
        .entry(token.to_string())
        .or_insert_with(|| Arc::new(ClientBuilder::new().token(token.to_string()).build()))
        .clone()
}

/// Obtiene el usuario del token (`GET /users/@me`). Un 401 se traduce a
/// "Invalid token".
pub async fn fetch_current_user(
    token: &str,
    base_url: Option<&str>,
) -> Result<twilight_model::user::CurrentUser, String> {
    let client = build_client(token, base_url);
    let response = client.current_user().await.map_err(traducir_error)?;
    response
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))
}

/// Obtiene la aplicación del bot (`GET /applications/@me`; twilight usa su
/// alias `/oauth2/applications/@me`), de donde sale el id de aplicación para el
/// enlace de invitación.
pub async fn fetch_current_application(
    token: &str,
    base_url: Option<&str>,
) -> Result<twilight_model::oauth::Application, String> {
    let client = build_client(token, base_url);
    let response = client
        .current_user_application()
        .await
        .map_err(traducir_error)?;
    response
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))
}

/// Aviso (no error) cuando la aplicación no tiene activo el intent de miembros.
pub const AVISO_INTENT_MIEMBROS: &str =
    "Enable «Server Members Intent» in the Developer Portal → Bot";

/// Comprueba los `flags` de la aplicación: GATEWAY_GUILD_MEMBERS (1<<14) o
/// GATEWAY_GUILD_MEMBERS_LIMITED (1<<15). Sin `flags` en la respuesta no hay
/// base para avisar.
pub fn aviso_intent_miembros(application: &twilight_model::oauth::Application) -> Option<String> {
    let flags = application.flags?.bits();
    if flags & ((1 << 14) | (1 << 15)) == 0 {
        Some(AVISO_INTENT_MIEMBROS.to_string())
    } else {
        None
    }
}

/// Permisos que ARGUS pide al invitar al bot a un servidor (bits de Discord):
/// ver canales (1<<10), enviar mensajes (1<<11), leer historial (1<<16),
/// gestionar canales (1<<4), gestionar roles (1<<28), moderar miembros
/// —timeout— (1<<40), expulsar (1<<1) y banear (1<<2).
pub const INVITE_PERMISSIONS: u64 =
    (1 << 10) | (1 << 11) | (1 << 16) | (1 << 4) | (1 << 28) | (1 << 40) | (1 << 1) | (1 << 2);

/// Enlace OAuth2 para invitar al bot (`scope=bot applications.commands`).
pub fn build_invite_url(application_id: &str) -> String {
    format!(
        "https://discord.com/oauth2/authorize?client_id={application_id}&scope=bot%20applications.commands&permissions={INVITE_PERMISSIONS}"
    )
}

/// Lista los servidores donde está el bot (`GET /users/@me/guilds`).
pub async fn fetch_current_user_guilds(
    token: &str,
    base_url: Option<&str>,
) -> Result<Vec<twilight_model::user::CurrentUserGuild>, String> {
    let client = build_client(token, base_url);
    let response = client.current_user_guilds().await.map_err(traducir_error)?;
    response
        .models()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))
}

/// Nombre en español de un permiso de Discord (nombre de la API en mayúsculas).
fn nombre_permiso(api: &str) -> String {
    match api {
        "ADMINISTRATOR" => "Administrador",
        "VIEW_CHANNEL" => "Ver canales",
        "SEND_MESSAGES" => "Enviar mensajes",
        "READ_MESSAGE_HISTORY" => "Leer el historial de mensajes",
        "MANAGE_CHANNELS" => "Gestionar canales",
        "MANAGE_ROLES" => "Gestionar roles",
        "MANAGE_GUILD" => "Gestionar el servidor",
        "MANAGE_MESSAGES" => "Gestionar mensajes",
        "KICK_MEMBERS" => "Expulsar miembros",
        "BAN_MEMBERS" => "Banear miembros",
        "MODERATE_MEMBERS" => "Moderar miembros",
        otro => return otro.to_string(),
    }
    .to_string()
}

/// Busca en el texto de Discord un nombre de permiso (`MANAGE_ROLES`…).
fn permiso_en_texto(texto: &str) -> Option<String> {
    texto
        .split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
        .find(|p| (p.len() > 4 && p.contains('_')) || *p == "ADMINISTRATOR")
        .map(nombre_permiso)
}

/// Único conversor de respuestas de error de Discord a mensajes en español.
/// `cuerpo` es el JSON de error de Discord (puede venir vacío o no ser JSON).
pub fn traducir_respuesta(status: u16, cuerpo: &[u8]) -> String {
    let json: Option<serde_json::Value> = serde_json::from_slice(cuerpo).ok();
    let texto = json
        .as_ref()
        .and_then(|j| j.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("");
    match status {
        401 => "Invalid token".to_string(),
        403 if json
            .as_ref()
            .and_then(|j| j.get("code"))
            .and_then(|c| c.as_u64())
            == Some(50005) =>
        {
            "The bot can only edit its own messages".to_string()
        }
        403 => match permiso_en_texto(texto) {
            Some(p) => format!("The bot is missing the permission «{p}»"),
            None => "The bot is missing a permission to do this on the server".to_string(),
        },
        404 if json
            .as_ref()
            .and_then(|j| j.get("code"))
            .and_then(|c| c.as_u64())
            == Some(10014) =>
        {
            "Unknown emoji: it does not exist or the bot cannot use it".to_string()
        }
        404 => {
            "Not found: the server, channel, role or member does not exist or the bot has no access"
                .to_string()
        }
        429 => {
            let espera = json
                .as_ref()
                .and_then(|j| j.get("retry_after"))
                .and_then(|r| r.as_f64());
            match espera {
                Some(s) => format!(
                    "Discord rate limited the requests; try again in {:.0} s",
                    s.ceil()
                ),
                None => "Discord rate limited the requests; try again in a few seconds".to_string(),
            }
        }
        _ if texto.is_empty() => format!("Discord responded with an error ({status})"),
        _ => {
            // «Invalid Form Body» (50035) trae el motivo real en `errors`.
            let texto = match json
                .as_ref()
                .and_then(|j| primer_error_de_campo(j.get("errors")?, ""))
            {
                Some(detalle) => format!("{texto} ({detalle})"),
                None => texto.to_string(),
            };
            format!("Discord responded with an error ({status}): {texto}")
        }
    }
}

/// Primer `campo: mensaje` del árbol `errors` de un error 50035 de Discord
/// (p. ej. `type: Value must be one of {0, 2, 4}`); antes se descartaba.
fn primer_error_de_campo(v: &serde_json::Value, ruta: &str) -> Option<String> {
    let obj = v.as_object()?;
    if let Some(m) = obj
        .get("_errors")
        .and_then(|e| e.get(0))
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
    {
        let campo = if ruta.is_empty() { "body" } else { ruta };
        return Some(format!("{campo}: {m}"));
    }
    obj.iter().find_map(|(k, hijo)| {
        let r = if ruta.is_empty() {
            k.clone()
        } else {
            format!("{ruta}.{k}")
        };
        primer_error_de_campo(hijo, &r)
    })
}

/// Convierte un error de twilight-http en un mensaje en español. Lo usan todas
/// las funciones de este módulo, y con ellas todos los comandos de Discord.
pub fn traducir_error(e: twilight_http::Error) -> String {
    match e.kind() {
        ErrorType::Response { status, body, .. } => traducir_respuesta(status.get(), body),
        ErrorType::Unauthorized => traducir_respuesta(401, b""),
        _ => format!("Could not reach Discord: {e}"),
    }
}

/// Convierte un canal de Discord al tipo `Channel` de ARGUS, con sus overwrites.
pub fn convertir_canal(c: twilight_model::channel::Channel) -> crate::state::Channel {
    use twilight_model::channel::permission_overwrite::PermissionOverwriteType;
    let overwrites = c.permission_overwrites.map(|v| {
        v.into_iter()
            .map(|o| crate::state::Overwrite {
                id: o.id.to_string(),
                type_: match o.kind {
                    PermissionOverwriteType::Member => 1,
                    _ => 0,
                },
                allow: o.allow.bits().to_string(),
                deny: o.deny.bits().to_string(),
            })
            .collect()
    });
    crate::state::Channel {
        id: c.id.to_string(),
        name: c.name.unwrap_or_default(),
        channel_type: u8::from(c.kind),
        parent_id: c.parent_id.map(|p| p.to_string()),
        position: c.position.unwrap_or(0),
        overwrites,
        // `GET /guilds/{id}/channels` no trae permisos calculados del bot.
        permissions_bitfield: None,
        topic: c.topic,
    }
}

/// Convierte un rol de Discord al tipo `Role` de ARGUS. Discord no informa de
/// cuántos miembros tiene cada rol, así que `member_count` queda en 0.
pub fn convertir_rol(r: twilight_model::guild::Role) -> crate::state::Role {
    let permisos = r.permissions.bits().to_string();
    crate::state::Role {
        id: r.id.to_string(),
        name: r.name,
        color: r.color,
        position: r.position as i32,
        permissions: permisos.clone(),
        permissions_bitfield: Some(permisos),
        member_count: 0,
        mentionable: r.mentionable,
        hoist: r.hoist,
    }
}

fn parse_guild_id(
    guild_id: &str,
) -> Result<twilight_model::id::Id<twilight_model::id::marker::GuildMarker>, String> {
    guild_id
        .parse::<u64>()
        .ok()
        .and_then(twilight_model::id::Id::new_checked)
        .ok_or_else(|| "Invalid server ID".to_string())
}

/// Lee los canales de un servidor (`GET /guilds/{id}/channels`).
pub async fn fetch_guild_channels(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Vec<crate::state::Channel>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let response = client.guild_channels(gid).await.map_err(traducir_error)?;
    let canales = response
        .models()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(canales.into_iter().map(convertir_canal).collect())
}

/// Lee los roles de un servidor (`GET /guilds/{id}/roles`).
pub async fn fetch_guild_roles(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Vec<crate::state::Role>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let response = client.roles(gid).await.map_err(traducir_error)?;
    let roles = response
        .models()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(roles.into_iter().map(convertir_rol).collect())
}

/// Convierte un miembro de Discord al tipo `Member` de ARGUS.
pub fn convertir_miembro(m: twilight_model::guild::Member) -> crate::state::Member {
    crate::state::Member {
        user_id: m.user.id.to_string(),
        username: m.user.name,
        nickname: m.nick,
        roles: m.roles.iter().map(|r| r.to_string()).collect(),
        bot: m.user.bot,
        joined_at: Some(m.joined_at.iso_8601().to_string()),
        // Solo el avatar de usuario: el de servidor tiene otra URL en el CDN.
        avatar: m.user.avatar.map(|a| a.to_string()),
        flags: Some(m.flags.bits()),
    }
}

/// Tamaño de página al listar miembros (máximo que admite Discord).
const PAGINA_MIEMBROS: u16 = 1000;

/// Lee todos los miembros de un servidor paginando
/// `GET /guilds/{id}/members?limit=1000&after=<último id>` hasta agotar.
pub async fn fetch_guild_members(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Vec<crate::state::Member>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let mut todos = Vec::new();
    let mut despues: Option<twilight_model::id::Id<twilight_model::id::marker::UserMarker>> = None;
    loop {
        let mut peticion = client
            .guild_members(gid)
            .limit(PAGINA_MIEMBROS)
            .map_err(|e| format!("Invalid request: {e}"))?;
        if let Some(id) = despues {
            peticion = peticion.after(id);
        }
        let pagina = peticion
            .await
            .map_err(traducir_error)?
            .models()
            .await
            .map_err(|e| format!("Invalid response from Discord: {e}"))?;
        let completa = pagina.len() >= PAGINA_MIEMBROS as usize;
        despues = pagina.last().map(|m| m.user.id);
        todos.extend(pagina.into_iter().map(convertir_miembro));
        if !completa || despues.is_none() {
            break;
        }
    }
    Ok(todos)
}

/// Lee un miembro (`GET /guilds/{id}/members/{user_id}`).
pub async fn fetch_guild_member(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
) -> Result<crate::state::Member, String> {
    buscar_miembro(token, base_url, guild_id, user_id, false)
        .await?
        .ok_or_else(|| "Member not found".to_string())
}

/// Para operaciones por ID que también son válidas si el usuario no pertenece al servidor.
pub(crate) async fn buscar_miembro(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    admitir_ausente: bool,
) -> Result<Option<crate::state::Member>, String> {
    let gid = parse_guild_id(guild_id)?;
    let uid = user_id
        .parse::<u64>()
        .ok()
        .and_then(twilight_model::id::Id::new_checked)
        .ok_or_else(|| "Invalid user ID".to_string())?;
    let client = build_client(token, base_url);
    let respuesta = match client.guild_member(gid, uid).await {
        Ok(respuesta) => respuesta,
        Err(error) => {
            if let ErrorType::Response { status, body, .. } = error.kind() {
                if admitir_ausente
                    && status.get() == 404
                    && serde_json::from_slice::<serde_json::Value>(body)
                        .ok()
                        .and_then(|v| v["code"].as_u64())
                        == Some(10007)
                {
                    return Ok(None);
                }
            }
            return Err(traducir_error(error));
        }
    };
    let miembro = respuesta
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(Some(convertir_miembro(miembro)))
}

/// Longitud máxima de un mensaje de Discord (caracteres).
pub const MAX_LONGITUD_MENSAJE: usize = 2000;

/// Valida el contenido antes de llamar a Discord: no vacío y ≤ 2000 caracteres.
pub fn validar_contenido(content: &str) -> Result<(), String> {
    if content.trim().is_empty() {
        return Err("The message cannot be empty".to_string());
    }
    let n = content.chars().count();
    if n > MAX_LONGITUD_MENSAJE {
        return Err(format!(
            "The message is too long ({n} characters; the maximum is {MAX_LONGITUD_MENSAJE})"
        ));
    }
    Ok(())
}

pub const MAX_TITULO_EMBED: usize = 256;
pub const MAX_DESCRIPCION_EMBED: usize = 4096;
pub const MAX_CAMPOS_EMBED: usize = 25;
pub const MAX_NOMBRE_CAMPO_EMBED: usize = 256;
pub const MAX_VALOR_CAMPO_EMBED: usize = 1024;
pub const MAX_PIE_EMBED: usize = 2048;
pub const MAX_TOTAL_EMBED: usize = 6000;

#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize, rmcp::schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CampoEmbed {
    /// Nombre del campo (hasta 256 caracteres).
    pub nombre: String,
    /// Valor del campo (hasta 1024 caracteres).
    pub valor: String,
    /// Si el campo se muestra en línea con los demás (por defecto no).
    #[serde(default)]
    pub en_linea: bool,
}

/// Embed de un mensaje, con los datos que ARGUS permite configurar.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize, rmcp::schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EmbedMensaje {
    /// Título (hasta 256 caracteres).
    pub titulo: Option<String>,
    /// Descripción (hasta 4096 caracteres).
    pub descripcion: Option<String>,
    /// Color en hexadecimal, p. ej. `#5865F2`.
    pub color: Option<String>,
    /// Texto del pie (hasta 2048 caracteres).
    pub pie: Option<String>,
    /// Hasta 25 campos nombre/valor.
    pub campos: Option<Vec<CampoEmbed>>,
    /// URL (http/https) de la imagen.
    pub imagen_url: Option<String>,
}

fn texto_no_vacio(o: &Option<String>) -> Option<&str> {
    o.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Convierte `#RRGGBB` / `RRGGBB` (también `0x`) a entero.
pub fn parsear_color_hex(color: &str) -> Result<u32, String> {
    let c = color.trim();
    let c = c
        .strip_prefix('#')
        .or_else(|| c.strip_prefix("0x"))
        .unwrap_or(c);
    if c.len() != 6 || !c.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid embed color «{color}»: use hexadecimal like #5865F2"
        ));
    }
    u32::from_str_radix(c, 16).map_err(|_| format!("Invalid embed color «{color}»"))
}

impl EmbedMensaje {
    pub fn esta_vacio(&self) -> bool {
        texto_no_vacio(&self.titulo).is_none()
            && texto_no_vacio(&self.descripcion).is_none()
            && texto_no_vacio(&self.pie).is_none()
            && texto_no_vacio(&self.imagen_url).is_none()
            && self.campos.as_ref().map_or(true, |c| c.is_empty())
    }

    /// Valida los límites de Discord antes de enviar.
    pub fn validar(&self) -> Result<(), String> {
        let n = |t: &str| t.chars().count();
        let mut total = 0usize;
        if let Some(t) = texto_no_vacio(&self.titulo) {
            if n(t) > MAX_TITULO_EMBED {
                return Err(format!(
                    "The embed title is too long ({} characters; the maximum is {MAX_TITULO_EMBED})",
                    n(t)
                ));
            }
            total += n(t);
        }
        if let Some(d) = texto_no_vacio(&self.descripcion) {
            if n(d) > MAX_DESCRIPCION_EMBED {
                return Err(format!(
                    "The embed description is too long ({} characters; the maximum is {MAX_DESCRIPCION_EMBED})",
                    n(d)
                ));
            }
            total += n(d);
        }
        if let Some(p) = texto_no_vacio(&self.pie) {
            if n(p) > MAX_PIE_EMBED {
                return Err(format!(
                    "The embed footer is too long ({} characters; the maximum is {MAX_PIE_EMBED})",
                    n(p)
                ));
            }
            total += n(p);
        }
        if let Some(c) = texto_no_vacio(&self.color) {
            parsear_color_hex(c)?;
        }
        if let Some(u) = texto_no_vacio(&self.imagen_url) {
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err("The embed image URL must start with http:// or https://".to_string());
            }
        }
        let campos = self.campos.as_deref().unwrap_or(&[]);
        if campos.len() > MAX_CAMPOS_EMBED {
            return Err(format!(
                "The embed has too many fields ({}; the maximum is {MAX_CAMPOS_EMBED})",
                campos.len()
            ));
        }
        for (i, c) in campos.iter().enumerate() {
            let (nom, val) = (c.nombre.trim(), c.valor.trim());
            if nom.is_empty() || val.is_empty() {
                return Err(format!(
                    "Embed field {} needs both a name and a value",
                    i + 1
                ));
            }
            if n(nom) > MAX_NOMBRE_CAMPO_EMBED {
                return Err(format!(
                    "The name of embed field {} is too long ({} characters; the maximum is {MAX_NOMBRE_CAMPO_EMBED})",
                    i + 1,
                    n(nom)
                ));
            }
            if n(val) > MAX_VALOR_CAMPO_EMBED {
                return Err(format!(
                    "The value of embed field {} is too long ({} characters; the maximum is {MAX_VALOR_CAMPO_EMBED})",
                    i + 1,
                    n(val)
                ));
            }
            total += n(nom) + n(val);
        }
        if total > MAX_TOTAL_EMBED {
            return Err(format!(
                "The embed is too large ({total} characters in total; the maximum is {MAX_TOTAL_EMBED})"
            ));
        }
        Ok(())
    }

    fn a_twilight(&self) -> Result<twilight_model::channel::message::Embed, String> {
        use twilight_model::channel::message::embed::{EmbedField, EmbedFooter, EmbedImage};
        self.validar()?;
        let color = match texto_no_vacio(&self.color) {
            Some(c) => Some(parsear_color_hex(c)?),
            None => None,
        };
        Ok(twilight_model::channel::message::Embed {
            author: None,
            color,
            description: texto_no_vacio(&self.descripcion).map(str::to_string),
            fields: self
                .campos
                .iter()
                .flatten()
                .map(|c| EmbedField {
                    inline: c.en_linea,
                    name: c.nombre.trim().to_string(),
                    value: c.valor.trim().to_string(),
                })
                .collect(),
            footer: texto_no_vacio(&self.pie).map(|t| EmbedFooter {
                icon_url: None,
                proxy_icon_url: None,
                text: t.to_string(),
            }),
            image: texto_no_vacio(&self.imagen_url).map(|u| EmbedImage {
                height: None,
                proxy_url: None,
                url: u.to_string(),
                width: None,
            }),
            kind: "rich".to_string(),
            provider: None,
            thumbnail: None,
            timestamp: None,
            title: texto_no_vacio(&self.titulo).map(str::to_string),
            url: None,
            video: None,
        })
    }
}

/// Contenido y/o embed: al menos uno; valida límites. Devuelve el texto
/// (si lo hay) y el embed convertido.
fn preparar_cuerpo(
    content: Option<&str>,
    embed: Option<&EmbedMensaje>,
) -> Result<
    (
        Option<String>,
        Option<twilight_model::channel::message::Embed>,
    ),
    String,
> {
    let texto = content.filter(|c| !c.trim().is_empty());
    let embed = embed.filter(|e| !e.esta_vacio() || texto_no_vacio(&e.color).is_some());
    if texto.is_none() && embed.is_none() {
        return Err("The message cannot be empty: provide content or an embed".to_string());
    }
    if let Some(t) = texto {
        validar_contenido(t)?;
    }
    let tw = embed.map(EmbedMensaje::a_twilight).transpose()?;
    Ok((texto.map(str::to_string), tw))
}

pub(crate) fn parse_id<M>(texto: &str, que: &str) -> Result<twilight_model::id::Id<M>, String> {
    texto
        .parse::<u64>()
        .ok()
        .and_then(twilight_model::id::Id::new_checked)
        .ok_or_else(|| format!("Invalid {que} ID"))
}

/// Envía un mensaje a un canal (`POST /channels/{id}/messages`) y devuelve el
/// id del mensaje creado.
pub async fn send_channel_message(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    content: &str,
) -> Result<String, String> {
    send_channel_reply(token, base_url, channel_id, content, None).await
}

/// Como [`send_channel_message`], pero con `reply_to` el mensaje sale como
/// respuesta a ese mensaje del mismo canal.
pub async fn send_channel_reply(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    content: &str,
    reply_to: Option<&str>,
) -> Result<String, String> {
    send_channel_embed(token, base_url, channel_id, Some(content), None, reply_to).await
}

/// Envía contenido y/o un embed (al menos uno) con respuesta opcional.
pub async fn send_channel_embed(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    content: Option<&str>,
    embed: Option<&EmbedMensaje>,
    reply_to: Option<&str>,
) -> Result<String, String> {
    let (texto, tw) = preparar_cuerpo(content, embed)?;
    let cid = parse_id(channel_id, "channel")?;
    let client = build_client(token, base_url);
    let embeds: Vec<_> = tw.into_iter().collect();
    let mut peticion = client.create_message(cid);
    if let Some(t) = texto.as_deref() {
        peticion = peticion
            .content(t)
            .map_err(|e| format!("Invalid message: {e}"))?;
    }
    peticion = peticion
        .embeds(&embeds)
        .map_err(|e| format!("Invalid message: {e}"))?;
    if let Some(mid) = reply_to {
        peticion = peticion.reply(parse_id(mid, "message")?);
    }
    let mensaje = peticion
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(mensaje.id.to_string())
}

/// Edita el texto de un mensaje del propio bot
/// (`PATCH /channels/{id}/messages/{id}`). Devuelve el id del mensaje.
pub async fn edit_channel_message(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    message_id: &str,
    content: &str,
) -> Result<String, String> {
    edit_channel_embed(token, base_url, channel_id, message_id, Some(content), None).await
}

/// Edita contenido y/o embed (al menos uno). Lo que no se indica no se toca.
pub async fn edit_channel_embed(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    message_id: &str,
    content: Option<&str>,
    embed: Option<&EmbedMensaje>,
) -> Result<String, String> {
    let (texto, tw) = preparar_cuerpo(content, embed)?;
    let cid = parse_id(channel_id, "channel")?;
    let mid = parse_id(message_id, "message")?;
    let client = build_client(token, base_url);
    let embeds: Vec<_> = tw.into_iter().collect();
    let mut peticion = client.update_message(cid, mid);
    if let Some(t) = texto.as_deref() {
        peticion = peticion
            .content(Some(t))
            .map_err(|e| format!("Invalid message: {e}"))?;
    }
    if !embeds.is_empty() {
        peticion = peticion
            .embeds(Some(&embeds))
            .map_err(|e| format!("Invalid message: {e}"))?;
    }
    let mensaje = peticion
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(mensaje.id.to_string())
}

/// Emoji ya validado: unicode o personalizado (`nombre:id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiReaccion {
    Unicode(String),
    Personalizado { nombre: String, id: String },
}

const ERROR_EMOJI: &str = "Invalid emoji: use a Unicode emoji (👍) or a custom one as name:id";

/// Valida el emoji antes de llamar a Discord. Acepta un emoji unicode, uno
/// personalizado `nombre:id` y las formas `<:nombre:id>` / `<a:nombre:id>`.
pub fn validar_emoji(emoji: &str) -> Result<EmojiReaccion, String> {
    let e = emoji.trim();
    let e = e
        .strip_prefix("<a:")
        .or_else(|| e.strip_prefix("<:"))
        .and_then(|r| r.strip_suffix('>'))
        .unwrap_or(e);
    if e.is_empty() || e.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ERROR_EMOJI.to_string());
    }
    if let Some((nombre, id)) = e.split_once(':') {
        let nombre_ok = (2..=32).contains(&nombre.chars().count())
            && nombre
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        let id_ok = id.parse::<u64>().map(|n| n > 0).unwrap_or(false);
        if nombre_ok && id_ok {
            return Ok(EmojiReaccion::Personalizado {
                nombre: nombre.to_string(),
                id: id.to_string(),
            });
        }
        return Err(ERROR_EMOJI.to_string());
    }
    // Unicode: sin letras ASCII; solo se admiten dígitos, `#` o `*` en una
    // secuencia keycap (`1️⃣`).
    let keycap = e.ends_with('\u{20E3}')
        && e.chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '#' || c == '*');
    let ok = e.chars().count() <= 20
        && (keycap || e.chars().all(|c| !c.is_ascii()))
        && e.chars().any(|c| !c.is_ascii() || keycap);
    if ok {
        Ok(EmojiReaccion::Unicode(e.to_string()))
    } else {
        Err(ERROR_EMOJI.to_string())
    }
}

/// Añade (`PUT`) o quita (`DELETE`) la reacción del propio bot:
/// `/channels/{id}/messages/{id}/reactions/{emoji}/@me`. Solo toca la del bot.
pub async fn set_own_reaction(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    message_id: &str,
    emoji: &str,
    anadir: bool,
) -> Result<(), String> {
    use twilight_http::request::channel::reaction::RequestReactionType;
    let emoji = validar_emoji(emoji)?;
    let cid = parse_id(channel_id, "channel")?;
    let mid = parse_id(message_id, "message")?;
    let eid = match &emoji {
        EmojiReaccion::Personalizado { id, .. } => Some(parse_id(id, "emoji")?),
        EmojiReaccion::Unicode(_) => None,
    };
    let tipo = match (&emoji, eid) {
        (EmojiReaccion::Personalizado { nombre, .. }, Some(id)) => RequestReactionType::Custom {
            id,
            name: Some(nombre.as_str()),
        },
        (EmojiReaccion::Unicode(n), _) => RequestReactionType::Unicode { name: n.as_str() },
        _ => return Err(ERROR_EMOJI.to_string()),
    };
    let client = build_client(token, base_url);
    let r = if anadir {
        client.create_reaction(cid, mid, &tipo).await
    } else {
        client.delete_current_user_reaction(cid, mid, &tipo).await
    };
    r.map(|_| ()).map_err(|e| {
        // Discord responde 403 sin permiso; el aviso nombra el permiso concreto.
        if anadir && matches!(e.kind(), ErrorType::Response { status, .. } if status.get() == 403) {
            let t = traducir_error(e);
            if t.starts_with("The bot is missing a permission") {
                return "The bot is missing the permission «Añadir reacciones»".to_string();
            }
            return t;
        }
        traducir_error(e)
    })
}

/// Máximo de etiquetas que puede tener un canal de foro.
pub const ETIQUETAS_FORO_MAX: usize = 20;
/// Máximo de caracteres del nombre de una etiqueta.
pub const ETIQUETA_NOMBRE_MAX: usize = 20;
/// Máximo de etiquetas aplicadas a un post.
pub const ETIQUETAS_POST_MAX: usize = 5;

/// Etiqueta de un canal de foro.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct EtiquetaForo {
    pub id: String,
    pub name: String,
    /// Emoji unicode, o `nombre:id` si es personalizado.
    pub emoji: Option<String>,
    pub moderated: bool,
}

fn etiqueta_desde_json(v: &serde_json::Value) -> Option<EtiquetaForo> {
    let id = v.get("id")?.as_str()?.to_string();
    let name = v.get("name")?.as_str()?.to_string();
    let emoji = match (
        v.get("emoji_id").and_then(|x| x.as_str()),
        v.get("emoji_name").and_then(|x| x.as_str()),
    ) {
        (Some(id), n) => Some(format!("{}:{id}", n.unwrap_or("emoji"))),
        (None, Some(n)) => Some(n.to_string()),
        _ => None,
    };
    Some(EtiquetaForo {
        id,
        name,
        emoji,
        moderated: v
            .get("moderated")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
    })
}

fn etiqueta_a_json(e: &EtiquetaForo) -> serde_json::Value {
    let mut v = serde_json::json!({"id": e.id, "name": e.name, "moderated": e.moderated});
    match e.emoji.as_deref().map(validar_emoji) {
        Some(Ok(EmojiReaccion::Personalizado { nombre, id })) => {
            v["emoji_id"] = serde_json::json!(id);
            v["emoji_name"] = serde_json::json!(nombre);
        }
        Some(Ok(EmojiReaccion::Unicode(n))) => {
            v["emoji_name"] = serde_json::json!(n);
        }
        _ => {}
    }
    v
}

pub(crate) async fn pedir_json(
    token: &str,
    base_url: Option<&str>,
    ruta: twilight_http::routing::Route<'_>,
    cuerpo: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut b = twilight_http::request::Request::builder(&ruta);
    if let Some(c) = cuerpo {
        b = b.json(&c).map_err(|e| format!("Invalid request: {e}"))?;
    }
    let bytes = build_client(token, base_url)
        .request::<twilight_http::response::marker::EmptyBody>(b.build())
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    if bytes.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid response from Discord: {e}"))
}

fn etiquetas_de_canal(canal: &serde_json::Value) -> Vec<EtiquetaForo> {
    canal
        .get("available_tags")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(etiqueta_desde_json).collect())
        .unwrap_or_default()
}

/// Lista las etiquetas de un canal de foro (`GET /channels/{id}`).
pub async fn get_forum_tags(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
) -> Result<Vec<EtiquetaForo>, String> {
    let cid = parse_id::<twilight_model::id::marker::ChannelMarker>(channel_id, "channel")?;
    let canal = pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::GetChannel {
            channel_id: cid.get(),
        },
        None,
    )
    .await?;
    match canal.get("type").and_then(|t| t.as_u64()) {
        Some(15) | Some(16) => {}
        _ => return Err("The channel is not a forum".to_string()),
    }
    Ok(etiquetas_de_canal(&canal))
}

/// Un cambio de etiqueta: crea la etiqueta `nombre` o, si ya existe (por
/// nombre o id), la renombra (`nuevo_nombre`) y/o le cambia el emoji.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CambioEtiqueta {
    pub nombre: String,
    pub nuevo_nombre: Option<String>,
    pub emoji: Option<String>,
}

fn validar_nombre_etiqueta(n: &str) -> Result<String, String> {
    let n = n.trim();
    if n.is_empty() {
        return Err("The tag name cannot be empty".to_string());
    }
    if n.chars().count() > ETIQUETA_NOMBRE_MAX {
        return Err("The tag name is too long (the maximum is 20 characters)".to_string());
    }
    Ok(n.to_string())
}

fn posicion_etiqueta(tags: &[EtiquetaForo], nombre: &str) -> Option<usize> {
    let n = nombre.trim();
    tags.iter().position(|t| t.id == n).or_else(|| {
        tags.iter()
            .position(|t| t.name.to_lowercase() == n.to_lowercase())
    })
}

/// Resuelve nombres o ids de etiqueta a ids (máximo 5, todas existentes).
pub fn resolver_etiquetas(
    disponibles: &[EtiquetaForo],
    pedidas: &[String],
) -> Result<Vec<String>, String> {
    if pedidas.len() > ETIQUETAS_POST_MAX {
        return Err("A post can have at most 5 tags".to_string());
    }
    let mut ids: Vec<String> = Vec::new();
    for p in pedidas {
        let i = posicion_etiqueta(disponibles, p)
            .ok_or_else(|| format!("Unknown forum tag: {}", p.trim()))?;
        if !ids.contains(&disponibles[i].id) {
            ids.push(disponibles[i].id.clone());
        }
    }
    Ok(ids)
}

/// Crea o renombra etiquetas del foro (`PATCH /channels/{id}` con
/// `available_tags`, que debe llevar la lista completa). Devuelve la lista final.
pub async fn edit_forum_tags(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    cambios: &[CambioEtiqueta],
) -> Result<Vec<EtiquetaForo>, String> {
    if cambios.is_empty() {
        return Err("Provide at least one tag".to_string());
    }
    let cid = parse_id::<twilight_model::id::marker::ChannelMarker>(channel_id, "channel")?;
    // Validación previa (sin red) de nombres y emojis.
    for c in cambios {
        validar_nombre_etiqueta(&c.nombre)?;
        if let Some(n) = &c.nuevo_nombre {
            validar_nombre_etiqueta(n)?;
        }
        if let Some(e) = &c.emoji {
            validar_emoji(e)?;
        }
    }
    let mut tags = get_forum_tags(token, base_url, channel_id).await?;
    for c in cambios {
        let nombre = c.nombre.trim().to_string();
        match posicion_etiqueta(&tags, &nombre) {
            Some(i) => {
                if let Some(n) = &c.nuevo_nombre {
                    tags[i].name = n.trim().to_string();
                }
                if let Some(e) = &c.emoji {
                    tags[i].emoji = Some(e.trim().to_string());
                }
            }
            None => tags.push(EtiquetaForo {
                id: String::new(),
                name: c
                    .nuevo_nombre
                    .as_deref()
                    .unwrap_or(&nombre)
                    .trim()
                    .to_string(),
                emoji: c.emoji.as_ref().map(|e| e.trim().to_string()),
                moderated: false,
            }),
        }
        if tags.len() > ETIQUETAS_FORO_MAX {
            return Err("A forum can have at most 20 tags".to_string());
        }
    }
    let lista: Vec<serde_json::Value> = tags
        .iter()
        .map(|t| {
            let mut v = etiqueta_a_json(t);
            if t.id.is_empty() {
                if let Some(o) = v.as_object_mut() {
                    o.remove("id");
                }
            }
            v
        })
        .collect();
    let canal = pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::UpdateChannel {
            channel_id: cid.get(),
        },
        Some(serde_json::json!({"available_tags": lista})),
    )
    .await?;
    Ok(etiquetas_de_canal(&canal))
}

/// Asigna etiquetas (por nombre o id) a un post (`PATCH /channels/{post}`),
/// sustituyendo las que tuviera. Devuelve los ids aplicados.
pub async fn tag_forum_post(
    token: &str,
    base_url: Option<&str>,
    post_id: &str,
    etiquetas: &[String],
) -> Result<Vec<String>, String> {
    let pid = parse_id::<twilight_model::id::marker::ChannelMarker>(post_id, "post")?;
    if etiquetas.len() > ETIQUETAS_POST_MAX {
        return Err("A post can have at most 5 tags".to_string());
    }
    let post = pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::GetChannel {
            channel_id: pid.get(),
        },
        None,
    )
    .await?;
    let foro = post
        .get("parent_id")
        .and_then(|p| p.as_str())
        .ok_or_else(|| "The channel is not a forum post".to_string())?
        .to_string();
    let disponibles = get_forum_tags(token, base_url, &foro).await?;
    let ids = resolver_etiquetas(&disponibles, etiquetas)?;
    pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::UpdateChannel {
            channel_id: pid.get(),
        },
        Some(serde_json::json!({"applied_tags": ids})),
    )
    .await?;
    Ok(ids)
}

/// Crea un post en un canal de foro (`POST /channels/{id}/threads`) con un
/// título, un primer mensaje y etiquetas opcionales (nombre o id, máximo 5).
/// Devuelve el id del post (hilo).
pub async fn create_forum_post(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    title: &str,
    content: &str,
    etiquetas: &[String],
) -> Result<String, String> {
    validar_contenido(content)?;
    if title.trim().is_empty() {
        return Err("The post title cannot be empty".to_string());
    }
    if title.chars().count() > 100 {
        return Err("The post title is too long (the maximum is 100 characters)".to_string());
    }
    if etiquetas.len() > ETIQUETAS_POST_MAX {
        return Err("A post can have at most 5 tags".to_string());
    }
    let cid = parse_id::<twilight_model::id::marker::ChannelMarker>(channel_id, "channel")?;
    let mut cuerpo = serde_json::json!({
        "name": title.trim(),
        "message": {"content": content},
    });
    if !etiquetas.is_empty() {
        let disponibles = get_forum_tags(token, base_url, channel_id).await?;
        cuerpo["applied_tags"] = serde_json::json!(resolver_etiquetas(&disponibles, etiquetas)?);
    }
    let post = pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::CreateForumThread {
            channel_id: cid.get(),
        },
        Some(cuerpo),
    )
    .await?;
    post.get("id")
        .and_then(|i| i.as_str())
        .map(str::to_string)
        .ok_or_else(|| "Invalid response from Discord: missing post id".to_string())
}

/// Abre (o recupera) el DM con un usuario (`POST /users/@me/channels`) y le
/// envía el mensaje. Devuelve el id del mensaje creado.
pub async fn send_direct_message(
    token: &str,
    base_url: Option<&str>,
    user_id: &str,
    content: &str,
) -> Result<String, String> {
    validar_contenido(content)?;
    let uid = parse_id(user_id, "user")?;
    let client = build_client(token, base_url);
    let canal = client
        .create_private_channel(uid)
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    send_channel_message(token, base_url, &canal.id.to_string(), content).await
}

/// Añade (`PUT`) o quita (`DELETE`) un rol a un miembro:
/// `/guilds/{id}/members/{user_id}/roles/{role_id}`.
pub async fn set_member_role(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    role_id: &str,
    anadir: bool,
) -> Result<(), String> {
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id(user_id, "user")?;
    let rid = parse_id(role_id, "role")?;
    let client = build_client(token, base_url);
    if anadir {
        client
            .add_guild_member_role(gid, uid, rid)
            .await
            .map_err(traducir_error)?;
    } else {
        client
            .remove_guild_member_role(gid, uid, rid)
            .await
            .map_err(traducir_error)?;
    }
    Ok(())
}

/// Máximo que admite Discord para un timeout: 28 días.
pub const TIMEOUT_MAX_MINUTOS: u32 = 28 * 24 * 60;
pub const ERROR_TIMEOUT_MAX: &str = "A timeout cannot exceed 28 days (40320 minutes)";

/// Silencia a un miembro (`PATCH /guilds/{id}/members/{user_id}` con
/// `communication_disabled_until`). 0 minutos quita el timeout.
pub async fn set_member_timeout(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    minutos: u32,
    motivo: Option<&str>,
) -> Result<(), String> {
    if minutos > TIMEOUT_MAX_MINUTOS {
        return Err(ERROR_TIMEOUT_MAX.to_string());
    }
    let motivo = validar_motivo(motivo)?;
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id(user_id, "user")?;
    let hasta = if minutos == 0 {
        None
    } else {
        let secs = chrono::Utc::now().timestamp() + i64::from(minutos) * 60;
        Some(
            twilight_model::util::Timestamp::from_secs(secs)
                .map_err(|_| "Invalid timeout date".to_string())?,
        )
    };
    let client = build_client(token, base_url);
    let mut peticion = client
        .update_guild_member(gid, uid)
        .communication_disabled_until(hasta)
        .map_err(|_| "Invalid timeout duration".to_string())?;
    if let Some(m) = motivo {
        peticion = peticion
            .reason(m)
            .map_err(|_| "Invalid reason".to_string())?;
    }
    peticion.await.map_err(traducir_error)?;
    Ok(())
}

/// Id del dueño del servidor (`GET /guilds/{id}`).
pub async fn fetch_guild_owner_id(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Option<String>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let cuerpo = client
        .guild(gid)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(serde_json::from_slice::<serde_json::Value>(&cuerpo)
        .ok()
        .and_then(|v| v.get("owner_id")?.as_str().map(str::to_string)))
}

/// Máximo de caracteres del motivo de auditoría que admite Discord.
const MAX_MOTIVO: usize = 512;

fn validar_motivo(motivo: Option<&str>) -> Result<Option<&str>, String> {
    let motivo = motivo.map(str::trim).filter(|m| !m.is_empty());
    if motivo.is_some_and(|m| m.chars().count() > MAX_MOTIVO) {
        return Err(format!("The reason cannot exceed {MAX_MOTIVO} characters"));
    }
    Ok(motivo)
}

/// Expulsa a un miembro (`DELETE /guilds/{id}/members/{user_id}`); el motivo
/// viaja en la cabecera `X-Audit-Log-Reason`.
pub async fn kick_guild_member(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
) -> Result<(), String> {
    let motivo = validar_motivo(motivo)?;
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id(user_id, "user")?;
    let client = build_client(token, base_url);
    let mut peticion = client.remove_guild_member(gid, uid);
    if let Some(m) = motivo {
        peticion = peticion
            .reason(m)
            .map_err(|_| "Invalid reason".to_string())?;
    }
    peticion.await.map_err(traducir_error)?;
    Ok(())
}

/// Motivo codificado como lo espera `X-Audit-Log-Reason` (porcentaje UTF-8).
fn codificar_motivo(motivo: &str) -> String {
    let mut s = String::new();
    for b in motivo.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Máximo de días de mensajes que se pueden borrar al banear.
pub const BAN_DIAS_MAX: u8 = 7;

/// Banea a un miembro (`PUT /guilds/{id}/bans/{user_id}`) borrando sus mensajes
/// de los últimos `dias` (0–7); el motivo va en `X-Audit-Log-Reason`.
pub async fn ban_guild_member(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
    dias: u8,
) -> Result<(), String> {
    if dias > BAN_DIAS_MAX {
        return Err("The days of messages to delete must be between 0 and 7".to_string());
    }
    let motivo = validar_motivo(motivo)?;
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id::<twilight_model::id::marker::UserMarker>(user_id, "user")?;
    // twilight 0.15 manda `delete_message_seconds` en la query, pero Discord lo
    // lee del cuerpo JSON: se arma la petición a mano (con la cabecera de motivo).
    let cuerpo = serde_json::json!({"delete_message_seconds": u32::from(dias) * 86_400});
    let mut constructor =
        twilight_http::request::Request::builder(&twilight_http::routing::Route::CreateBan {
            delete_message_seconds: None,
            guild_id: gid.get(),
            user_id: uid.get(),
        })
        .json(&cuerpo)
        .map_err(|e| format!("Invalid request: {e}"))?;
    if let Some(m) = motivo {
        // Los tipos de cabecera son los de la versión de `http` de twilight:
        // se obtienen por inferencia con `parse`.
        let nombre = "x-audit-log-reason"
            .parse()
            .map_err(|_| "Invalid reason".to_string())?;
        let valor = codificar_motivo(m)
            .parse()
            .map_err(|_| "Invalid reason".to_string())?;
        constructor = constructor.headers(std::iter::once((nombre, valor)));
    }
    build_client(token, base_url)
        .request::<twilight_http::response::marker::EmptyBody>(constructor.build())
        .await
        .map_err(traducir_error)?;
    Ok(())
}

/// Quita un ban (`DELETE /guilds/{id}/bans/{user_id}`).
pub async fn unban_guild_member(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    motivo: Option<&str>,
) -> Result<(), String> {
    let motivo = validar_motivo(motivo)?;
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id(user_id, "user")?;
    let client = build_client(token, base_url);
    let mut peticion = client.delete_ban(gid, uid);
    if let Some(m) = motivo {
        peticion = peticion
            .reason(m)
            .map_err(|_| "Invalid reason".to_string())?;
    }
    peticion.await.map_err(traducir_error)?;
    Ok(())
}

/// Un ban del servidor, listo para la UI.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Ban {
    pub user_id: String,
    pub username: String,
    pub reason: Option<String>,
}

/// Lista los bans (`GET /guilds/{id}/bans`).
pub async fn fetch_guild_bans(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Vec<Ban>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let bans = client
        .bans(gid)
        .await
        .map_err(traducir_error)?
        .models()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(bans
        .into_iter()
        .map(|b| Ban {
            user_id: b.user.id.to_string(),
            username: b.user.name,
            reason: b.reason,
        })
        .collect())
}

/// Cambia el apodo de un miembro (`PATCH /guilds/{id}/members/{user_id}`);
/// `None` o vacío lo borra.
pub async fn set_member_nickname(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    user_id: &str,
    apodo: Option<&str>,
    motivo: Option<&str>,
) -> Result<(), String> {
    let apodo = apodo.map(str::trim).filter(|a| !a.is_empty());
    if apodo.is_some_and(|a| a.chars().count() > 32) {
        return Err("The nickname cannot exceed 32 characters".to_string());
    }
    let motivo = validar_motivo(motivo)?;
    let gid = parse_guild_id(guild_id)?;
    let uid = parse_id(user_id, "user")?;
    let client = build_client(token, base_url);
    let mut peticion = client
        .update_guild_member(gid, uid)
        .nick(apodo)
        .map_err(|_| "Invalid nickname".to_string())?;
    if let Some(m) = motivo {
        peticion = peticion
            .reason(m)
            .map_err(|_| "Invalid reason".to_string())?;
    }
    peticion.await.map_err(traducir_error)?;
    Ok(())
}

/// Tipos de canal que ARGUS sabe crear: texto, voz, categoría, anuncios y foro.
pub const TIPOS_DE_CANAL: [u8; 5] = [0, 2, 4, 5, 15];
const MAX_SLOWMODE_SEGUNDOS: u16 = 21600;

/// Campos editables de un canal. En `update_channel` solo se envían los `Some`.
/// `parent_id` vacío (`""`) saca el canal de su categoría.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DatosCanal {
    #[serde(default)]
    pub permission_overwrites:
        Option<Vec<twilight_model::channel::permission_overwrite::PermissionOverwrite>>,
    pub name: Option<String>,
    pub channel_type: Option<u8>,
    pub parent_id: Option<String>,
    pub topic: Option<String>,
    pub nsfw: Option<bool>,
    pub rate_limit_per_user: Option<u16>,
}

fn validar_datos_canal(datos: &DatosCanal) -> Result<(), String> {
    if let Some(nombre) = &datos.name {
        let largo = nombre.trim().chars().count();
        if largo == 0 || largo > 100 {
            return Err("The channel name must be between 1 and 100 characters".to_string());
        }
    }
    if let Some(tipo) = datos.channel_type {
        if !TIPOS_DE_CANAL.contains(&tipo) {
            return Err("Unsupported channel type".to_string());
        }
    }
    if datos
        .rate_limit_per_user
        .is_some_and(|s| s > MAX_SLOWMODE_SEGUNDOS)
    {
        return Err("Slowmode cannot exceed 6 hours (21600 s)".to_string());
    }
    if datos
        .topic
        .as_ref()
        .is_some_and(|t| t.chars().count() > 1024)
    {
        return Err("The channel topic cannot exceed 1024 characters".to_string());
    }
    Ok(())
}

/// Lee el recurso por el ID recibido de Discord, independientemente del servidor activo.
pub async fn read_channel(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
) -> Result<crate::state::Channel, String> {
    let id = parse_id(channel_id, "channel")?;
    let channel = build_client(token, base_url)
        .channel(id)
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(convertir_canal(channel))
}

/// Crea un canal o categoría (`POST /guilds/{id}/channels`).
pub async fn create_guild_channel(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    datos: &DatosCanal,
) -> Result<crate::state::Channel, String> {
    use twilight_model::channel::ChannelType;
    validar_datos_canal(datos)?;
    let nombre = datos
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or("The channel needs a name")?;
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let tipo = datos.channel_type.unwrap_or(0);
    let padre = match datos.parent_id.as_deref().filter(|p| !p.is_empty()) {
        Some(_) if tipo == 4 => {
            return Err("A category cannot be inside another category".to_string())
        }
        Some(p) => Some(parse_id(p, "category")?),
        None => None,
    };
    // Un canal creado por la API NO hereda los permisos de su categoría (eso lo
    // hace la app de Discord al crearlo a mano). Se copian, como un canal
    // «sincronizado»: sin esto, una categoría privada tenía canales visibles.
    // Los canales de anuncios solo existen en servidores con Comunidad: sin
    // esto Discord responde un «Invalid Form Body» que no explica nada.
    if tipo == 5 {
        // Solo hace falta `features`: se lee como JSON genérico (el modelo
        // completo de twilight es frágil ante campos que faltan o cambian).
        let cuerpo = client
            .guild(gid)
            .await
            .map_err(traducir_error)?
            .bytes()
            .await
            .map_err(|e| format!("Invalid response from Discord: {e}"))?;
        let guild: serde_json::Value = serde_json::from_slice(&cuerpo)
            .map_err(|e| format!("Invalid response from Discord: {e}"))?;
        let comunidad = guild["features"]
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x == "COMMUNITY"));
        if !comunidad {
            return Err(
                "Announcement channels need Community enabled on the server (Server Settings → Enable Community); use a text channel instead"
                    .to_string(),
            );
        }
    }
    let mut permisos_padre = match padre {
        Some(pid) => client
            .channel(pid)
            .await
            .map_err(traducir_error)?
            .model()
            .await
            .map_err(|e| format!("Invalid response from Discord: {e}"))?
            .permission_overwrites
            .unwrap_or_default(),
        None => Vec::new(),
    };
    for overwrite in datos.permission_overwrites.iter().flatten() {
        permisos_padre.retain(|p| p.id != overwrite.id || p.kind != overwrite.kind);
        permisos_padre.push(overwrite.clone());
    }
    let mut peticion = client
        .create_guild_channel(gid, nombre)
        .map_err(|_| "Invalid channel name".to_string())?;
    peticion = peticion.kind(ChannelType::from(tipo));
    if let Some(pid) = padre {
        peticion = peticion.parent_id(pid);
    }
    if !permisos_padre.is_empty() {
        peticion = peticion.permission_overwrites(&permisos_padre);
    }
    // Voz (2), escenario (13) y categoría (4) no tienen descripción: Discord
    // rechaza el canal entero («word that is not allowed») si se manda una,
    // venga de una propuesta de la IA, del MCP o de la app.
    let admite_tema = !matches!(tipo, 2 | 4 | 13);
    if let Some(tema) = datos.topic.as_deref().filter(|_| admite_tema) {
        peticion = peticion
            .topic(tema)
            .map_err(|_| "Invalid channel topic".to_string())?;
    }
    if let Some(nsfw) = datos.nsfw {
        peticion = peticion.nsfw(nsfw);
    }
    if let Some(segundos) = datos.rate_limit_per_user {
        peticion = peticion
            .rate_limit_per_user(segundos)
            .map_err(|_| "Invalid slowmode".to_string())?;
    }
    // A cancelled request may still be processed by Discord. Never repeat POST.
    let espera = if cfg!(test) { 3_000 } else { 15_000 };
    let respuesta = tokio::time::timeout(std::time::Duration::from_millis(espera), async {
        peticion
            .await
            .map_err(traducir_error)?
            .model()
            .await
            .map_err(|e| format!("Invalid response from Discord: {e}"))
    })
    .await;
    let canal = match respuesta {
        Ok(result) => result?,
        Err(_) => {
            // Search twice: the gateway/REST view may lag behind the timed-out POST.
            // A matching name is not proof of ownership, so do not claim success.
            for intento in 0..2 {
                if intento > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(if cfg!(test) {
                        100
                    } else {
                        1000
                    }))
                    .await;
                }
                match fetch_guild_channels(token, base_url, guild_id).await {
                    Ok(channels) if channels.iter().any(|c| c.name == nombre && c.channel_type == tipo && c.parent_id.as_deref() == datos.parent_id.as_deref().filter(|s| !s.is_empty())) => {
                        return Err("The create request timed out; a matching channel exists but its origin cannot be verified; inspect it before retrying".into());
                    }
                    Err(_) => return Err("The create request timed out; channel search failed; inspect the server before retrying".into()),
                    _ => {}
                }
            }
            return Err("The create request timed out; no matching channel was found yet; inspect the server before retrying".into());
        }
    };
    Ok(convertir_canal(canal))
}

/// Edita un canal (`PATCH /channels/{id}`), incluido moverlo de categoría.
pub async fn update_channel(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    datos: &DatosCanal,
) -> Result<crate::state::Channel, String> {
    use twilight_model::channel::ChannelType;
    validar_datos_canal(datos)?;
    let cid = parse_id(channel_id, "channel")?;
    let client = build_client(token, base_url);
    let mut peticion = client.update_channel(cid);
    if let Some(nombre) = datos.name.as_deref() {
        peticion = peticion
            .name(nombre.trim())
            .map_err(|_| "Invalid channel name".to_string())?;
    }
    if let Some(tipo) = datos.channel_type {
        peticion = peticion.kind(ChannelType::from(tipo));
    }
    if let Some(padre) = datos.parent_id.as_deref() {
        let padre = if padre.is_empty() {
            None
        } else {
            Some(parse_id(padre, "category")?)
        };
        peticion = peticion.parent_id(padre);
    }
    if let Some(tema) = datos.topic.as_deref() {
        peticion = peticion
            .topic(tema)
            .map_err(|_| "Invalid channel topic".to_string())?;
    }
    if let Some(nsfw) = datos.nsfw {
        peticion = peticion.nsfw(nsfw);
    }
    if let Some(segundos) = datos.rate_limit_per_user {
        peticion = peticion
            .rate_limit_per_user(segundos)
            .map_err(|_| "Invalid slowmode".to_string())?;
    }
    let canal = peticion
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(convertir_canal(canal))
}

/// Borra un canal o categoría (`DELETE /channels/{id}`).
pub async fn delete_channel(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
) -> Result<(), String> {
    let cid = parse_id(channel_id, "channel")?;
    build_client(token, base_url)
        .delete_channel(cid)
        .await
        .map_err(traducir_error)?;
    Ok(())
}

fn parse_bits_permisos(
    texto: &str,
    que: &str,
) -> Result<twilight_model::guild::Permissions, String> {
    texto
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(twilight_model::guild::Permissions::from_bits)
        .ok_or_else(|| format!("The {que} permissions are not valid"))
}

/// Crea o cambia un overwrite de canal (`PUT /channels/{id}/permissions/{target}`).
/// `es_miembro` distingue miembro (`true`) de rol (`false`); `allow` y `deny`
/// son bits como texto.
pub async fn set_channel_overwrite(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    target_id: &str,
    es_miembro: bool,
    allow: &str,
    deny: &str,
) -> Result<(), String> {
    use twilight_model::http::permission_overwrite::{
        PermissionOverwrite, PermissionOverwriteType,
    };
    let cid = parse_id(channel_id, "channel")?;
    let permitidos = parse_bits_permisos(allow, "allowed")?;
    let denegados = parse_bits_permisos(deny, "denied")?;
    if permitidos.intersects(denegados) {
        return Err("A permission cannot be both allowed and denied".to_string());
    }
    let overwrite = PermissionOverwrite {
        allow: Some(permitidos),
        deny: Some(denegados),
        id: parse_id(target_id, if es_miembro { "member" } else { "role" })?,
        kind: if es_miembro {
            PermissionOverwriteType::Member
        } else {
            PermissionOverwriteType::Role
        },
    };
    build_client(token, base_url)
        .update_channel_permission(cid, &overwrite)
        .await
        .map_err(traducir_error)?;
    Ok(())
}

/// Quita un overwrite de canal (`DELETE /channels/{id}/permissions/{target}`).
pub async fn delete_channel_overwrite(
    token: &str,
    base_url: Option<&str>,
    channel_id: &str,
    target_id: &str,
    es_miembro: bool,
) -> Result<(), String> {
    let cid = parse_id(channel_id, "channel")?;
    let client = build_client(token, base_url);
    let peticion = client.delete_channel_permission(cid);
    if es_miembro {
        peticion
            .member(parse_id(target_id, "member")?)
            .await
            .map_err(traducir_error)?;
    } else {
        peticion
            .role(parse_id(target_id, "role")?)
            .await
            .map_err(traducir_error)?;
    }
    Ok(())
}

/// Cambia las posiciones de varios canales
/// (`PATCH /guilds/{id}/channels`). Cada par es (id del canal, posición).
pub async fn reorder_guild_channels(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    posiciones: &[(String, u64)],
) -> Result<(), String> {
    if posiciones.is_empty() {
        return Err("There are no positions to change".to_string());
    }
    let gid = parse_guild_id(guild_id)?;
    let pares = posiciones
        .iter()
        .map(|(id, pos)| {
            Ok(
                twilight_http::request::guild::update_guild_channel_positions::Position::from((
                    parse_id(id, "channel")?,
                    *pos,
                )),
            )
        })
        .collect::<Result<Vec<_>, String>>()?;
    build_client(token, base_url)
        .update_guild_channel_positions(gid, &pares)
        .await
        .map_err(traducir_error)?;
    Ok(())
}

/// Campos editables de un rol. En `update_role` solo se envían los `Some`.
/// `permissions` es el texto de bits de Discord (p. ej. `"8"`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DatosRol {
    pub name: Option<String>,
    pub color: Option<u32>,
    pub hoist: Option<bool>,
    pub mentionable: Option<bool>,
    pub permissions: Option<String>,
}

fn validar_datos_rol(datos: &DatosRol) -> Result<(), String> {
    if let Some(nombre) = &datos.name {
        let largo = nombre.trim().chars().count();
        if largo == 0 || largo > 100 {
            return Err("The role name must be between 1 and 100 characters".to_string());
        }
    }
    if datos.color.is_some_and(|c| c > 0xFF_FFFF) {
        return Err("The role color is not valid".to_string());
    }
    parse_permisos(datos)?;
    Ok(())
}

fn parse_permisos(datos: &DatosRol) -> Result<Option<twilight_model::guild::Permissions>, String> {
    datos
        .permissions
        .as_deref()
        .map(|t| {
            t.trim()
                .parse::<u64>()
                .ok()
                .and_then(twilight_model::guild::Permissions::from_bits)
                .ok_or_else(|| "The role permissions are not valid".to_string())
        })
        .transpose()
}

/// Crea un rol (`POST /guilds/{id}/roles`).
pub async fn create_guild_role(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    datos: &DatosRol,
) -> Result<crate::state::Role, String> {
    validar_datos_rol(datos)?;
    let nombre = datos
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or("The role needs a name")?;
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let mut peticion = client.create_role(gid).name(nombre);
    if let Some(color) = datos.color {
        peticion = peticion.color(color);
    }
    if let Some(separado) = datos.hoist {
        peticion = peticion.hoist(separado);
    }
    if let Some(mencionable) = datos.mentionable {
        peticion = peticion.mentionable(mencionable);
    }
    if let Some(permisos) = parse_permisos(datos)? {
        peticion = peticion.permissions(permisos);
    }
    let rol = peticion
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(convertir_rol(rol))
}

/// Edita un rol (`PATCH /guilds/{id}/roles/{role_id}`).
pub async fn update_guild_role(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    role_id: &str,
    datos: &DatosRol,
) -> Result<crate::state::Role, String> {
    validar_datos_rol(datos)?;
    let gid = parse_guild_id(guild_id)?;
    let rid = parse_id(role_id, "role")?;
    let client = build_client(token, base_url);
    let mut peticion = client.update_role(gid, rid);
    if let Some(nombre) = datos.name.as_deref() {
        peticion = peticion.name(Some(nombre.trim()));
    }
    if let Some(color) = datos.color {
        peticion = peticion.color(Some(color));
    }
    if let Some(separado) = datos.hoist {
        peticion = peticion.hoist(separado);
    }
    if let Some(mencionable) = datos.mentionable {
        peticion = peticion.mentionable(mencionable);
    }
    if let Some(permisos) = parse_permisos(datos)? {
        peticion = peticion.permissions(permisos);
    }
    let rol = peticion
        .await
        .map_err(traducir_error)?
        .model()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(convertir_rol(rol))
}

/// Borra un rol (`DELETE /guilds/{id}/roles/{role_id}`).
pub async fn delete_guild_role(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    role_id: &str,
) -> Result<(), String> {
    let gid = parse_guild_id(guild_id)?;
    let rid = parse_id(role_id, "role")?;
    build_client(token, base_url)
        .delete_role(gid, rid)
        .await
        .map_err(traducir_error)?;
    Ok(())
}

/// Cambia las posiciones de varios roles (`PATCH /guilds/{id}/roles`).
/// Cada par es (id del rol, posición).
pub async fn reorder_guild_roles(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    posiciones: &[(String, u64)],
) -> Result<(), String> {
    if posiciones.is_empty() {
        return Err("There are no positions to change".to_string());
    }
    let gid = parse_guild_id(guild_id)?;
    // twilight 0.15 serializa estos pares como `["id", pos]`, pero Discord
    // espera objetos `{"id", "position"}`: se arma el cuerpo a mano.
    let cuerpo = posiciones
        .iter()
        .map(|(id, pos)| {
            parse_id::<twilight_model::id::marker::RoleMarker>(id, "role")?;
            Ok(serde_json::json!({"id": id, "position": pos}))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let peticion = twilight_http::request::Request::builder(
        &twilight_http::routing::Route::UpdateRolePositions {
            guild_id: gid.get(),
        },
    )
    .json(&cuerpo)
    .map_err(|e| format!("Invalid request: {e}"))?
    .build();
    build_client(token, base_url)
        .request::<twilight_http::response::marker::EmptyBody>(peticion)
        .await
        .map_err(traducir_error)?;
    Ok(())
}

/// Permisos de Discord: (posición del bit, nombre en español).
const PERMISOS_DISCORD: &[(u32, &str)] = &[
    (0, "Crear invitaciones"),
    (1, "Expulsar miembros"),
    (2, "Banear miembros"),
    (3, "Administrador"),
    (4, "Gestionar canales"),
    (5, "Gestionar servidor"),
    (6, "Añadir reacciones"),
    (7, "Ver registro de auditoría"),
    (8, "Voz prioritaria"),
    (9, "Transmitir vídeo"),
    (10, "Ver canales"),
    (11, "Enviar mensajes"),
    (12, "Enviar mensajes de texto a voz"),
    (13, "Gestionar mensajes"),
    (14, "Insertar enlaces"),
    (15, "Adjuntar archivos"),
    (16, "Leer el historial de mensajes"),
    (17, "Mencionar a @everyone"),
    (18, "Usar emojis externos"),
    (19, "Ver estadísticas del servidor"),
    (20, "Conectar a voz"),
    (21, "Hablar en voz"),
    (22, "Silenciar miembros en voz"),
    (23, "Ensordecer miembros"),
    (24, "Mover miembros de voz"),
    (25, "Usar detección de voz"),
    (26, "Cambiar apodo"),
    (27, "Gestionar apodos"),
    (28, "Gestionar roles"),
    (29, "Gestionar webhooks"),
    (30, "Gestionar expresiones"),
    (31, "Usar comandos de aplicación"),
    (32, "Pedir hablar"),
    (33, "Gestionar eventos"),
    (34, "Gestionar hilos"),
    (35, "Crear hilos públicos"),
    (36, "Crear hilos privados"),
    (37, "Usar stickers externos"),
    (38, "Enviar mensajes en hilos"),
    (39, "Usar actividades"),
    (40, "Moderar miembros"),
    (41, "Ver analíticas de monetización"),
    (42, "Usar el panel de sonidos"),
    (43, "Crear expresiones"),
    (44, "Crear eventos"),
    (45, "Usar sonidos externos"),
    (46, "Enviar mensajes de voz"),
    (49, "Crear encuestas"),
    (50, "Usar aplicaciones externas"),
];

const BIT_ADMINISTRADOR: u64 = 1 << 3;

/// Todos los permisos que ARGUS conoce.
fn todos_los_permisos() -> u64 {
    PERMISOS_DISCORD
        .iter()
        .fold(0, |acc, (bit, _)| acc | (1 << bit))
}

/// Permisos efectivos de un miembro en un servidor (sin overwrites de canal):
/// los del rol @everyone (su id es el del servidor) más los de sus roles.
/// El dueño o quien tenga Administrator lo tiene todo.
pub fn calcular_permisos(
    guild_id: &str,
    owner_id: Option<&str>,
    user_id: &str,
    roles_servidor: &[crate::state::Role],
    roles_miembro: &[String],
) -> u64 {
    if owner_id == Some(user_id) {
        return todos_los_permisos();
    }
    let bits = roles_servidor
        .iter()
        .filter(|r| r.id == guild_id || roles_miembro.contains(&r.id))
        .filter_map(|r| r.permissions.parse::<u64>().ok())
        .fold(0, |acc, p| acc | p);
    if bits & BIT_ADMINISTRADOR != 0 {
        todos_los_permisos()
    } else {
        bits
    }
}

/// Nombres en español de los permisos activos en `bits`.
pub fn nombres_de_permisos(bits: u64) -> Vec<String> {
    PERMISOS_DISCORD
        .iter()
        .filter(|(bit, _)| bits & (1 << bit) != 0)
        .map(|(_, nombre)| nombre.to_string())
        .collect()
}

/// Nombres de la API de Discord de cada permiso (posición del bit, nombre).
const PERMISOS_API: &[(u32, &str)] = &[
    (0, "CreateInstantInvite"),
    (1, "KickMembers"),
    (2, "BanMembers"),
    (3, "Administrator"),
    (4, "ManageChannels"),
    (5, "ManageGuild"),
    (6, "AddReactions"),
    (7, "ViewAuditLog"),
    (8, "PrioritySpeaker"),
    (9, "Stream"),
    (10, "ViewChannel"),
    (11, "SendMessages"),
    (12, "SendTtsMessages"),
    (13, "ManageMessages"),
    (14, "EmbedLinks"),
    (15, "AttachFiles"),
    (16, "ReadMessageHistory"),
    (17, "MentionEveryone"),
    (18, "UseExternalEmojis"),
    (19, "ViewGuildInsights"),
    (20, "Connect"),
    (21, "Speak"),
    (22, "MuteMembers"),
    (23, "DeafenMembers"),
    (24, "MoveMembers"),
    (25, "UseVad"),
    (26, "ChangeNickname"),
    (27, "ManageNicknames"),
    (28, "ManageRoles"),
    (29, "ManageWebhooks"),
    (30, "ManageGuildExpressions"),
    (31, "UseApplicationCommands"),
    (32, "RequestToSpeak"),
    (33, "ManageEvents"),
    (34, "ManageThreads"),
    (35, "CreatePublicThreads"),
    (36, "CreatePrivateThreads"),
    (37, "UseExternalStickers"),
    (38, "SendMessagesInThreads"),
    (39, "UseEmbeddedActivities"),
    (40, "ModerateMembers"),
    (41, "ViewCreatorMonetizationAnalytics"),
    (42, "UseSoundboard"),
    (43, "CreateGuildExpressions"),
    (44, "CreateEvents"),
    (45, "UseExternalSounds"),
    (46, "SendVoiceMessages"),
    (49, "SendPolls"),
    (50, "UseExternalApps"),
];

fn normalizar_permiso(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Convierte una lista de nombres de permisos en el texto de bits que espera
/// Discord. Acepta el nombre de la API (`ManageMessages`, `MANAGE_MESSAGES`) o
/// el nombre en español que ARGUS muestra («Gestionar mensajes»).
/// Nombres de la API de Discord (`ViewChannel`, `SendMessages`…) de los bits
/// activos: los mismos que acepta `bits_desde_nombres`.
pub fn nombres_api_de_permisos(bits: u64) -> Vec<String> {
    PERMISOS_API
        .iter()
        .filter(|(bit, _)| bits & (1u64 << bit) != 0)
        .map(|(_, nombre)| nombre.to_string())
        .collect()
}

pub fn bits_desde_nombres(nombres: &[String]) -> Result<String, String> {
    let mut bits: u64 = 0;
    for nombre in nombres {
        let buscado = normalizar_permiso(nombre);
        let bit = PERMISOS_API
            .iter()
            .chain(PERMISOS_DISCORD.iter())
            .find(|(_, n)| normalizar_permiso(n) == buscado)
            .map(|(bit, _)| *bit)
            .ok_or_else(|| format!("Unknown permission: «{}»", nombre.trim()))?;
        bits |= 1 << bit;
    }
    Ok(bits.to_string())
}

/// Datos del servidor con recuento aproximado de miembros
/// (`GET /guilds/{id}?with_counts=true`).
pub async fn fetch_guild_info(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<crate::state::Guild, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    let cuerpo = client
        .guild(gid)
        .with_counts(true)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let json: serde_json::Value = serde_json::from_slice(&cuerpo)
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let texto = |k: &str| json.get(k).and_then(|v| v.as_str()).map(str::to_string);
    Ok(crate::state::Guild {
        id: texto("id").unwrap_or_else(|| guild_id.to_string()),
        name: texto("name").unwrap_or_default(),
        icon: texto("icon"),
        member_count: json
            .get("approximate_member_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as _,
        joined_at: None,
    })
}

/// Permisos del bot en un servidor: `GET /guilds/{id}` (dueño),
/// `GET /guilds/{id}/roles` y `GET /guilds/{id}/members/{bot_id}`.
pub async fn fetch_bot_permissions(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    bot_id: &str,
) -> Result<Vec<String>, String> {
    let gid = parse_guild_id(guild_id)?;
    let client = build_client(token, base_url);
    // Solo hace falta `owner_id`: no se deserializa el servidor completo.
    let cuerpo = client
        .guild(gid)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let owner_id = serde_json::from_slice::<serde_json::Value>(&cuerpo)
        .ok()
        .and_then(|v| v.get("owner_id")?.as_str().map(str::to_string));
    // Roles en JSON: twilight 0.15 descarta los bits que no conoce (p. ej. el
    // 49, «Crear encuestas») al deserializar `Permissions`.
    let roles: Vec<crate::state::Role> = pedir_json(
        token,
        base_url,
        twilight_http::routing::Route::GetGuildRoles {
            guild_id: gid.get(),
        },
        None,
    )
    .await?
    .as_array()
    .map(|a| {
        a.iter()
            .filter_map(|r| {
                let permisos = r.get("permissions")?.as_str()?.to_string();
                Some(crate::state::Role {
                    id: r.get("id")?.as_str()?.to_string(),
                    name: String::new(),
                    color: 0,
                    position: 0,
                    permissions: permisos.clone(),
                    permissions_bitfield: Some(permisos),
                    member_count: 0,
                    mentionable: false,
                    hoist: false,
                })
            })
            .collect()
    })
    .unwrap_or_default();
    let miembro = fetch_guild_member(token, base_url, guild_id, bot_id).await?;
    let bits = calcular_permisos(
        guild_id,
        owner_id.as_deref(),
        bot_id,
        &roles,
        &miembro.roles,
    );
    Ok(nombres_de_permisos(bits))
}

/// Ajustes generales de un servidor, tal como los edita la UI.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AjustesServidor {
    pub name: String,
    pub description: Option<String>,
    pub verification_level: u8,
    pub explicit_content_filter: u8,
    pub default_message_notifications: u8,
    pub system_channel_id: Option<String>,
    pub afk_channel_id: Option<String>,
    pub afk_timeout: u32,
}

/// Tiempos de inactividad (segundos) que admite Discord.
const AFK_TIEMPOS: [u32; 5] = [60, 300, 900, 1800, 3600];

fn id_opcional(texto: &Option<String>, que: &str) -> Result<Option<String>, String> {
    match texto.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => {
            parse_id::<twilight_model::id::marker::ChannelMarker>(t, que)?;
            Ok(Some(t.to_string()))
        }
    }
}

fn validar_ajustes(a: &AjustesServidor) -> Result<serde_json::Value, String> {
    let nombre = a.name.trim();
    if nombre.chars().count() < 2 || nombre.chars().count() > 100 {
        return Err("The server name must be between 2 and 100 characters".to_string());
    }
    let descripcion = a
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    if descripcion.is_some_and(|d| d.chars().count() > 120) {
        return Err("The description cannot exceed 120 characters".to_string());
    }
    if a.verification_level > 4 {
        return Err("Invalid verification level (0–4)".to_string());
    }
    if a.explicit_content_filter > 2 {
        return Err("Invalid content filter (0–2)".to_string());
    }
    if a.default_message_notifications > 1 {
        return Err("Invalid default notifications (0–1)".to_string());
    }
    if !AFK_TIEMPOS.contains(&a.afk_timeout) {
        return Err("The AFK timeout must be 60, 300, 900, 1800 or 3600 seconds".to_string());
    }
    let sistema = id_opcional(&a.system_channel_id, "canal del sistema")?;
    let afk = id_opcional(&a.afk_channel_id, "canal AFK")?;
    Ok(serde_json::json!({
        "name": nombre,
        "description": descripcion,
        "verification_level": a.verification_level,
        "explicit_content_filter": a.explicit_content_filter,
        "default_message_notifications": a.default_message_notifications,
        "system_channel_id": sistema,
        "afk_channel_id": afk,
        "afk_timeout": a.afk_timeout,
    }))
}

fn ajustes_desde_json(json: &serde_json::Value) -> AjustesServidor {
    let texto = |k: &str| json.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let numero = |k: &str| json.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    AjustesServidor {
        name: texto("name").unwrap_or_default(),
        description: texto("description"),
        verification_level: numero("verification_level") as u8,
        explicit_content_filter: numero("explicit_content_filter") as u8,
        default_message_notifications: numero("default_message_notifications") as u8,
        system_channel_id: texto("system_channel_id"),
        afk_channel_id: texto("afk_channel_id"),
        afk_timeout: numero("afk_timeout") as u32,
    }
}

/// Lee los ajustes del servidor (`GET /guilds/{id}`).
pub async fn fetch_guild_settings(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<AjustesServidor, String> {
    let gid = parse_guild_id(guild_id)?;
    let cuerpo = build_client(token, base_url)
        .guild(gid)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let json: serde_json::Value = serde_json::from_slice(&cuerpo)
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(ajustes_desde_json(&json))
}

/// Guarda los ajustes del servidor (`PATCH /guilds/{id}`) y devuelve los
/// valores que Discord confirma.
pub async fn update_guild_settings(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
    ajustes: &AjustesServidor,
) -> Result<AjustesServidor, String> {
    let cuerpo = validar_ajustes(ajustes)?;
    let gid = parse_guild_id(guild_id)?;
    let peticion =
        twilight_http::request::Request::builder(&twilight_http::routing::Route::UpdateGuild {
            guild_id: gid.get(),
        })
        .json(&cuerpo)
        .map_err(|e| format!("Invalid request: {e}"))?
        .build();
    let respuesta = build_client(token, base_url)
        .request::<twilight_http::response::marker::EmptyBody>(peticion)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let json: serde_json::Value = serde_json::from_slice(&respuesta)
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(ajustes_desde_json(&json))
}

/// Una entrada del registro de auditoría con textos legibles en español.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EntradaAuditoria {
    pub id: String,
    pub action_type: u32,
    pub accion: String,
    pub autor: String,
    pub objetivo: String,
    pub reason: Option<String>,
    pub fecha: String,
}

/// Número máximo de entradas de auditoría que se devuelven.
pub const AUDITORIA_LIMITE: u16 = 50;

fn nombre_accion(tipo: u32) -> String {
    match tipo {
        1 => "Servidor modificado",
        10 => "Canal creado",
        11 => "Canal modificado",
        12 => "Canal eliminado",
        13 => "Permiso de canal creado",
        14 => "Permiso de canal modificado",
        15 => "Permiso de canal eliminado",
        20 => "Miembro expulsado",
        21 => "Miembros purgados",
        22 => "Miembro baneado",
        23 => "Ban quitado",
        24 => "Miembro modificado",
        25 => "Roles de miembro modificados",
        26 => "Miembro movido de voz",
        27 => "Miembro desconectado de voz",
        28 => "Bot añadido",
        30 => "Rol creado",
        31 => "Rol modificado",
        32 => "Rol eliminado",
        40 => "Invitación creada",
        41 => "Invitación modificada",
        42 => "Invitación eliminada",
        50 => "Webhook creado",
        51 => "Webhook modificado",
        52 => "Webhook eliminado",
        60 => "Emoji creado",
        61 => "Emoji modificado",
        62 => "Emoji eliminado",
        72 => "Mensaje eliminado",
        73 => "Mensajes eliminados en masa",
        74 => "Mensaje fijado",
        75 => "Mensaje desfijado",
        80 => "Integración creada",
        81 => "Integración modificada",
        82 => "Integración eliminada",
        110 => "Hilo creado",
        111 => "Hilo modificado",
        112 => "Hilo eliminado",
        _ => return format!("Acción {tipo}"),
    }
    .to_string()
}

/// Fecha UTC legible (`dd/mm/aaaa HH:MM UTC`) sacada de un snowflake de Discord.
fn fecha_de_snowflake(id: &str) -> String {
    const EPOCA_DISCORD_MS: i64 = 1_420_070_400_000;
    id.parse::<u64>()
        .ok()
        .and_then(|n| chrono::DateTime::from_timestamp_millis((n >> 22) as i64 + EPOCA_DISCORD_MS))
        .map(|f| f.format("%d/%m/%Y %H:%M UTC").to_string())
        .unwrap_or_default()
}

fn interpretar_auditoria(json: &serde_json::Value) -> Vec<EntradaAuditoria> {
    let usuarios = json.get("users").and_then(|u| u.as_array());
    let nombre_de = |id: &str| -> Option<String> {
        usuarios?
            .iter()
            .find(|u| u.get("id").and_then(|v| v.as_str()) == Some(id))
            .and_then(|u| {
                u.get("global_name")
                    .and_then(|v| v.as_str())
                    .or_else(|| u.get("username").and_then(|v| v.as_str()))
                    .map(str::to_string)
            })
    };
    json.get("audit_log_entries")
        .and_then(|e| e.as_array())
        .map(|entradas| {
            entradas
                .iter()
                .take(AUDITORIA_LIMITE as usize)
                .map(|e| {
                    let texto = |k: &str| e.get(k).and_then(|v| v.as_str()).map(str::to_string);
                    let id = texto("id").unwrap_or_default();
                    let tipo = e.get("action_type").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let autor = texto("user_id")
                        .map(|u| nombre_de(&u).unwrap_or(u))
                        .unwrap_or_else(|| "Desconocido".to_string());
                    let objetivo = texto("target_id")
                        .map(|t| nombre_de(&t).unwrap_or(t))
                        .unwrap_or_else(|| "—".to_string());
                    EntradaAuditoria {
                        fecha: fecha_de_snowflake(&id),
                        id,
                        action_type: tipo,
                        accion: nombre_accion(tipo),
                        autor,
                        objetivo,
                        reason: texto("reason").filter(|r| !r.trim().is_empty()),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Últimas 50 entradas del registro de auditoría (`GET /guilds/{id}/audit-logs`).
pub async fn fetch_audit_log(
    token: &str,
    base_url: Option<&str>,
    guild_id: &str,
) -> Result<Vec<EntradaAuditoria>, String> {
    let gid = parse_guild_id(guild_id)?;
    let peticion =
        twilight_http::request::Request::builder(&twilight_http::routing::Route::GetAuditLogs {
            action_type: None,
            after: None,
            before: None,
            guild_id: gid.get(),
            limit: Some(AUDITORIA_LIMITE),
            user_id: None,
        })
        .build();
    let cuerpo = build_client(token, base_url)
        .request::<twilight_http::response::marker::EmptyBody>(peticion)
        .await
        .map_err(traducir_error)?
        .bytes()
        .await
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    let json: serde_json::Value = serde_json::from_slice(&cuerpo)
        .map_err(|e| format!("Invalid response from Discord: {e}"))?;
    Ok(interpretar_auditoria(&json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};

    fn rol(id: &str, permisos: u64) -> crate::state::Role {
        crate::state::Role {
            id: id.to_string(),
            name: format!("rol-{id}"),
            color: 0,
            position: 0,
            permissions: permisos.to_string(),
            permissions_bitfield: Some(permisos.to_string()),
            member_count: 0,
            mentionable: false,
            hoist: false,
        }
    }

    #[test]
    fn permisos_sin_roles_son_los_de_everyone() {
        let roles = vec![rol("555", (1 << 10) | (1 << 11)), rol("600", 1 << 28)];
        let bits = calcular_permisos("555", Some("1"), "2", &roles, &[]);
        assert_eq!(
            nombres_de_permisos(bits),
            vec!["Ver canales", "Enviar mensajes"]
        );
        assert_eq!(calcular_permisos("555", None, "2", &[], &[]), 0);
    }

    #[test]
    fn permisos_con_rol_que_concede() {
        let roles = vec![rol("555", 1 << 10), rol("600", 1 << 28), rol("601", 1 << 2)];
        let bits = calcular_permisos("555", Some("1"), "2", &roles, &["600".to_string()]);
        assert_eq!(
            nombres_de_permisos(bits),
            vec!["Ver canales", "Gestionar roles"]
        );
    }

    #[test]
    fn administrator_y_dueno_lo_tienen_todo() {
        let roles = vec![rol("555", 1 << 10), rol("600", BIT_ADMINISTRADOR)];
        let admin = calcular_permisos("555", Some("1"), "2", &roles, &["600".to_string()]);
        assert_eq!(admin, todos_los_permisos());
        assert_eq!(nombres_de_permisos(admin).len(), PERMISOS_DISCORD.len());
        let dueno = calcular_permisos("555", Some("2"), "2", &roles, &[]);
        assert_eq!(dueno, todos_los_permisos());
    }

    #[test]
    fn aviso_administrator_solo_si_lo_conceden_los_roles_del_bot() {
        let roles = vec![rol("555", 1 << 10), rol("600", BIT_ADMINISTRADOR)];
        // Un rol administrador ajeno no debe disparar el aviso.
        let sin_admin = calcular_permisos("555", None, "2", &roles, &[]);
        assert!(!nombres_de_permisos(sin_admin).contains(&"Administrador".to_string()));
        let con_admin = calcular_permisos("555", None, "2", &roles, &["600".to_string()]);
        assert!(nombres_de_permisos(con_admin).contains(&"Administrador".to_string()));
        // También se detecta si se concede desde @everyone.
        let everyone_admin =
            calcular_permisos("555", None, "2", &[rol("555", BIT_ADMINISTRADOR)], &[]);
        assert!(nombres_de_permisos(everyone_admin).contains(&"Administrador".to_string()));
    }
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn obtiene_usuario_actual_desde_discord_falso() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v10/users/@me"))
            .and(header("authorization", "Bot token-falso"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "123456789",
                "username": "bot-de-prueba",
                "discriminator": "0",
                "avatar": null,
                "bot": true,
                "mfa_enabled": false
            })))
            .expect(1)
            .mount(&server)
            .await;

        let addr = server.address().to_string();
        let client = build_client("token-falso", Some(&addr));
        let user = client
            .current_user()
            .await
            .expect("petición fallida")
            .model()
            .await
            .expect("respuesta inválida");

        assert_eq!(user.name, "bot-de-prueba");
        assert_eq!(user.id.get(), 123456789);
    }

    #[tokio::test]
    async fn obtiene_aplicacion_desde_discord_falso() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v10/oauth2/applications/@me"))
            .and(header("authorization", "Bot token-falso"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "987654321",
                "name": "app-de-prueba",
                "description": "",
                "bot_public": true,
                "bot_require_code_grant": false,
                "summary": "",
                "rpc_origins": [],
                "verify_key": "abc",
                "icon": null
            })))
            .expect(1)
            .mount(&server)
            .await;

        let addr = server.address().to_string();
        let app = fetch_current_application("token-falso", Some(&addr))
            .await
            .expect("aplicación");
        assert_eq!(app.id.get(), 987654321);
    }

    #[test]
    fn traduce_cada_codigo_de_error() {
        assert_eq!(traducir_respuesta(401, b"{}"), "Invalid token");
        assert_eq!(
            traducir_respuesta(
                403,
                br#"{"code":50013,"message":"Missing Permissions: MANAGE_ROLES"}"#
            ),
            "The bot is missing the permission «Gestionar roles»"
        );
        assert!(
            traducir_respuesta(403, br#"{"message":"Missing Permissions"}"#)
                .contains("missing a permission")
        );
        assert!(traducir_respuesta(404, b"").starts_with("Not found"));
        assert!(traducir_respuesta(429, br#"{"retry_after":1.5}"#).contains("in 2 s"));
        assert!(traducir_respuesta(429, b"").contains("rate limited"));
        assert!(traducir_respuesta(500, b"").contains("(500)"));
    }

    async fn error_de_estado(status: u16, cuerpo: serde_json::Value) -> String {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v10/users/@me"))
            .respond_with(ResponseTemplate::new(status).set_body_json(cuerpo))
            .mount(&server)
            .await;
        let addr = server.address().to_string();
        fetch_current_user("token-falso", Some(&addr))
            .await
            .expect_err("debía fallar")
    }

    #[tokio::test]
    async fn errores_http_del_discord_falso_salen_en_espanol() {
        assert_eq!(
            error_de_estado(
                401,
                serde_json::json!({"code":0,"message":"401: Unauthorized"})
            )
            .await,
            "Invalid token"
        );
        assert_eq!(
            error_de_estado(
                403,
                serde_json::json!({"code":50013,"message":"Missing Permissions: BAN_MEMBERS"})
            )
            .await,
            "The bot is missing the permission «Banear miembros»"
        );
        assert!(error_de_estado(
            404,
            serde_json::json!({"code":10004,"message":"Unknown Guild"})
        )
        .await
        .starts_with("Not found"));
        let limite = error_de_estado(
            429,
            serde_json::json!({"message":"You are being rate limited.","retry_after":3.0,"global":false}),
        )
        .await;
        assert!(limite.contains("rate limited"), "{limite}");
    }

    #[test]
    fn enlace_de_invitacion_tiene_cliente_scope_y_permisos() {
        use twilight_model::guild::Permissions;
        let esperado = Permissions::VIEW_CHANNEL
            | Permissions::SEND_MESSAGES
            | Permissions::READ_MESSAGE_HISTORY
            | Permissions::MANAGE_CHANNELS
            | Permissions::MANAGE_ROLES
            | Permissions::MODERATE_MEMBERS
            | Permissions::KICK_MEMBERS
            | Permissions::BAN_MEMBERS;
        assert_eq!(INVITE_PERMISSIONS, esperado.bits());
        assert_eq!(
            build_invite_url("42"),
            format!(
                "https://discord.com/oauth2/authorize?client_id=42&scope=bot%20applications.commands&permissions={}",
                esperado.bits()
            )
        );
    }
}

#[cfg(test)]
mod tests_detalle_error {
    use super::traducir_respuesta;

    #[test]
    fn invalid_form_body_incluye_el_campo_y_el_motivo() {
        let cuerpo = br#"{"code": 50035, "message": "Invalid Form Body",
            "errors": {"type": {"_errors": [{"code": "BASE_TYPE_CHOICES",
            "message": "Value must be one of {0, 2, 4}."}]}}}"#;
        assert_eq!(
            traducir_respuesta(400, cuerpo),
            "Discord responded with an error (400): Invalid Form Body (type: Value must be one of {0, 2, 4}.)"
        );
        // Sin `errors`, como antes.
        assert_eq!(
            traducir_respuesta(400, br#"{"message": "Bad"}"#),
            "Discord responded with an error (400): Bad"
        );
    }
}
