use super::*;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct PlantillaParams {
    /// Identifier returned by listar_plantillas.
    pub id: String,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ServidorParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
}

/// Explicit privacy expectation for one member and channel, supplied by the caller.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ExpectativaPrivacidad {
    pub channel_id: String,
    pub member_id: String,
    /// Whether this member is expected to be able to view the channel.
    pub can_view: bool,
    /// Source of the expectation: user, plan, or snapshot.
    pub source: FuenteExpectativa,
    /// Identifies the statement, plan passage, or snapshot used as evidence.
    pub evidence: String,
}

#[derive(Debug, Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(crate = "rmcp::schemars")]
pub enum FuenteExpectativa {
    User,
    Plan,
    Snapshot,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct InformePermisosParams {
    pub guild_id: Option<String>,
    /// Only explicit expectations; channel names do not imply privacy.
    pub expectations: Option<Vec<ExpectativaPrivacidad>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ListarMiembrosParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Texto a buscar en el usuario, el apodo o el ID (sin distinguir mayúsculas).
    pub buscar: Option<String>,
    /// Máximo de miembros a devolver (por defecto 25, máximo 100).
    pub limite: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct InfoMiembroParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID (snowflake) del usuario.
    pub user_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct LeerMensajesParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// Cuántos de los últimos mensajes devolver (por defecto 50, máximo 500).
    pub limite: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BuscarMensajesParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Texto a buscar en el contenido (sin distinguir mayúsculas ni tildes).
    pub texto: String,
    /// IDs o nombres de canales donde buscar. Si se omite, todos los de texto.
    pub canales: Option<Vec<String>>,
    /// Solo mensajes de este autor (ID o parte del nombre).
    pub autor: Option<String>,
    /// Mensajes recientes que se revisan por canal (por defecto 100, máximo 5000).
    pub limite_por_canal: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ElegirServidorParams {
    /// ID (snowflake) del servidor que pasa a ser el servidor activo. Debe ser
    /// uno de los que devuelve `listar_servidores`.
    pub guild_id: String,
}

/// Permisos como texto de bits (`"8192"`) o como lista de nombres legibles
/// (`["ManageMessages","ViewChannel"]` o `["Gestionar mensajes"]`).
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(untagged)]
pub enum PermisosParam {
    Bits(String),
    Nombres(Vec<String>),
}

impl PermisosParam {
    /// Texto de bits que espera Discord.
    pub fn a_bits(&self) -> Result<String, String> {
        match self {
            Self::Bits(t) => t
                .trim()
                .parse::<u64>()
                .map(|b| b.to_string())
                .map_err(|_| "Permissions must be a bits number or a list of names".to_string()),
            Self::Nombres(n) => crate::discord::bits_desde_nombres(n),
        }
    }
}

pub(super) fn bits_opcionales(p: &Option<PermisosParam>) -> Result<Option<String>, String> {
    p.as_ref().map(PermisosParam::a_bits).transpose()
}

/// Color de un rol: número RGB (`5793266`) o texto hexadecimal (`"#5865F2"`),
/// el mismo formato que devuelve `listar_roles`.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(untagged)]
pub enum ColorParam {
    Numero(u32),
    Hex(String),
}

impl ColorParam {
    pub fn a_u32(&self) -> Result<u32, String> {
        let valor = match self {
            ColorParam::Numero(n) => *n,
            ColorParam::Hex(t) => {
                let hex = t.trim().trim_start_matches('#');
                u32::from_str_radix(hex, 16)
                    .map_err(|_| format!("Invalid color: «{t}» (use #RRGGBB or an RGB number)"))?
            }
        };
        if valor > 0xFF_FFFF {
            return Err(format!("Color out of range: {valor} (maximum #FFFFFF)"));
        }
        Ok(valor)
    }
}

pub(super) fn color_opcional(c: &Option<ColorParam>) -> Result<Option<u32>, String> {
    c.as_ref().map(ColorParam::a_u32).transpose()
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EnviarMensajeParams {
    /// ID del canal de texto.
    pub channel_id: String,
    /// Texto del mensaje (hasta 2000 caracteres). Opcional si hay `embed`.
    pub contenido: Option<String>,
    /// Embed opcional (título, descripción, color hex, pie, campos, imagen).
    pub embed: Option<crate::discord::EmbedMensaje>,
    /// ID de un mensaje de ese canal al que se responde (opcional).
    pub responder_a: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarMensajeParams {
    /// ID del canal del mensaje.
    pub channel_id: String,
    /// ID del mensaje del bot que se edita.
    pub message_id: String,
    /// Texto nuevo (hasta 2000 caracteres); reemplaza al anterior. Opcional si hay `embed`.
    pub contenido: Option<String>,
    /// Embed nuevo opcional (título, descripción, color hex, pie, campos, imagen).
    pub embed: Option<crate::discord::EmbedMensaje>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ReaccionParams {
    /// ID del servidor (opcional; con él se comprueba el permiso antes).
    pub guild_id: Option<String>,
    /// ID del canal del mensaje.
    pub channel_id: String,
    /// ID del mensaje.
    pub message_id: String,
    /// Emoji unicode (👍) o personalizado `nombre:id`.
    pub emoji: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RespuestaEncuestaParams {
    /// Texto de la respuesta (≤ 55 caracteres).
    pub texto: String,
    /// Emoji opcional: unicode (🍕) o personalizado `nombre:id`.
    pub emoji: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearEncuestaParams {
    /// ID del servidor (opcional; con él se comprueba el permiso antes).
    pub guild_id: Option<String>,
    /// ID del canal donde se publica.
    pub channel_id: String,
    /// Pregunta (≤ 300 caracteres).
    pub pregunta: String,
    /// De 2 a 10 respuestas.
    pub respuestas: Vec<RespuestaEncuestaParams>,
    /// Duración en horas, de 1 a 768 (por defecto 24).
    pub duracion_horas: Option<u32>,
    /// Permite votar varias respuestas (por defecto no).
    pub voto_multiple: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EncuestaMensajeParams {
    /// ID del canal del mensaje con la encuesta.
    pub channel_id: String,
    /// ID del mensaje con la encuesta.
    pub message_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearPostForoParams {
    /// ID del canal de foro.
    pub channel_id: String,
    /// Título del post (1–100 caracteres).
    pub titulo: String,
    /// Texto del primer mensaje del post (hasta 2000 caracteres).
    pub contenido: String,
    /// Etiquetas del foro (nombre o id, hasta 5; deben existir).
    #[serde(default)]
    pub etiquetas: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EtiquetasForoParams {
    /// ID del canal de foro.
    pub channel_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CambioEtiquetaParams {
    /// Nombre (o id) de la etiqueta: si existe se modifica, si no se crea (≤ 20).
    pub nombre: String,
    /// Nuevo nombre para renombrarla (≤ 20 caracteres).
    pub nuevo_nombre: Option<String>,
    /// Emoji opcional: unicode o `nombre:id`.
    pub emoji: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarEtiquetasForoParams {
    /// ID del canal de foro.
    pub channel_id: String,
    /// Etiquetas a crear o renombrar (el foro admite como máximo 20).
    pub etiquetas: Vec<CambioEtiquetaParams>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EtiquetarPostParams {
    /// ID del post (el hilo del foro).
    pub post_id: String,
    /// Etiquetas existentes del foro (nombre o id, hasta 5); sustituyen las actuales.
    pub etiquetas: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EnviarDmParams {
    /// ID del usuario que recibe el mensaje directo.
    pub user_id: String,
    /// Texto del mensaje (hasta 2000 caracteres).
    pub contenido: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct AvisarParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario o su nombre (usuario o apodo) en el servidor.
    pub user_id: String,
    /// Motivo del aviso.
    pub motivo: String,
    /// ID del mensaje que motiva el aviso (opcional).
    pub mensaje_id: Option<String>,
    /// Si es true (por defecto) se envía un DM al usuario con el motivo y sus avisos.
    pub dm: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ListarAvisosParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID o nombre de un usuario para ver solo sus avisos (opcional).
    pub user_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct MensajeParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// ID del mensaje.
    pub message_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BorrarMensajesParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// IDs de los mensajes: entre 2 y 100, todos de menos de 14 días.
    pub message_ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(rename_all = "lowercase")]
pub enum TipoObjetivoCanal {
    Rol,
    Miembro,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct PermisosCrearCanal {
    pub objetivo: String,
    pub tipo: TipoObjetivoCanal,
    #[serde(default)]
    pub permitir: Vec<String>,
    #[serde(default)]
    pub denegar: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearCanalParams {
    /// Permisos opcionales: [{objetivo: nombre o id, tipo: "rol"|"miembro", permitir: ["ViewChannel"], denegar: ["SendMessages"]}]. @everyone usa el id del servidor; admite roles creados antes en la propuesta. Se unen con los de la categoría; para el mismo objetivo gana el canal.
    pub permisos: Option<Vec<PermisosCrearCanal>>,
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Nombre del canal (1–100 caracteres).
    pub nombre: String,
    /// «texto» (por defecto), «voz», «categoria», «anuncios» o «foro».
    pub tipo: Option<String>,
    /// ID de la categoría donde se crea.
    pub categoria_id: Option<String>,
    /// Tema del canal.
    pub tema: Option<String>,
    /// Marcar el canal como NSFW.
    pub nsfw: Option<bool>,
    /// Modo lento en segundos (0–21600).
    pub slowmode_segundos: Option<u16>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarCanalParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// Nombre nuevo.
    pub nombre: Option<String>,
    /// ID de la categoría nueva; texto vacío para sacarlo de su categoría.
    pub categoria_id: Option<String>,
    /// Tema nuevo.
    pub tema: Option<String>,
    /// Marcar o desmarcar NSFW.
    pub nsfw: Option<bool>,
    /// Modo lento en segundos (0–21600).
    pub slowmode_segundos: Option<u16>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CanalParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Posicion {
    /// ID del canal o del rol.
    pub id: String,
    /// Posición nueva.
    pub posicion: u64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct OrdenarParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Pares (id, posición) a aplicar.
    pub posiciones: Vec<Posicion>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearRolParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Nombre del rol (1–100 caracteres).
    pub nombre: String,
    /// Color: "#RRGGBB" o número RGB (p. ej. 255 = azul).
    pub color: Option<ColorParam>,
    /// Mostrar a los miembros del rol por separado.
    pub separado: Option<bool>,
    /// Permitir que cualquiera mencione el rol.
    pub mencionable: Option<bool>,
    /// Permisos: texto de bits o lista de nombres (p. ej. ["ManageMessages","ViewChannel"]).
    pub permisos: Option<PermisosParam>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarRolParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del rol.
    pub role_id: String,
    /// Nombre nuevo.
    pub nombre: Option<String>,
    /// Color nuevo: "#RRGGBB" o número RGB.
    pub color: Option<ColorParam>,
    /// Mostrar por separado.
    pub separado: Option<bool>,
    /// Mencionable.
    pub mencionable: Option<bool>,
    /// Permisos nuevos (sustituyen a los actuales): bits o lista de nombres.
    pub permisos: Option<PermisosParam>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RolParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del rol.
    pub role_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RolMiembroParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario.
    pub user_id: String,
    /// ID del rol.
    pub role_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct PermisoCanalParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// ID del rol o del miembro al que se aplica.
    pub target_id: String,
    /// «rol» o «miembro».
    pub tipo: String,
    /// Permisos que se conceden (bits o lista de nombres).
    pub permitir: Option<PermisosParam>,
    /// Permisos que se deniegan (bits o lista de nombres).
    pub denegar: Option<PermisosParam>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct QuitarPermisoCanalParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal.
    pub channel_id: String,
    /// ID del rol o del miembro.
    pub target_id: String,
    /// «rol» o «miembro».
    pub tipo: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ExpulsarParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario.
    pub user_id: String,
    /// Motivo; queda en el registro de auditoría.
    pub motivo: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BanearParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario (puede no estar en el servidor).
    pub user_id: String,
    /// Motivo; queda en el registro de auditoría.
    pub motivo: Option<String>,
    /// Días de mensajes a borrar, de 0 a 7 (por defecto 0).
    pub dias_mensajes: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SilenciarParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario.
    pub user_id: String,
    /// Duración en minutos (máximo 40320 = 28 días); 0 quita el silencio.
    pub minutos: u32,
    /// Motivo; queda en el registro de auditoría.
    pub motivo: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CambiarApodoParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del usuario.
    pub user_id: String,
    /// Apodo nuevo (hasta 32 caracteres); vacío u omitido lo borra.
    pub apodo: Option<String>,
    /// Motivo; queda en el registro de auditoría.
    pub motivo: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarServidorParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Nombre nuevo (2–100 caracteres).
    pub nombre: Option<String>,
    /// Descripción nueva (hasta 120 caracteres); texto vacío la borra.
    pub descripcion: Option<String>,
    /// Nivel de verificación (0–4).
    pub nivel_verificacion: Option<u8>,
    /// Filtro de contenido explícito (0–2).
    pub filtro_contenido_explicito: Option<u8>,
    /// Notificaciones por defecto (0 = todos los mensajes, 1 = solo menciones).
    pub notificaciones_por_defecto: Option<u8>,
    /// ID del canal de sistema; texto vacío lo quita.
    pub canal_del_sistema_id: Option<String>,
    /// ID del canal AFK; texto vacío lo quita.
    pub canal_afk_id: Option<String>,
    /// Inactividad AFK en segundos (60, 300, 900, 1800 o 3600).
    pub afk_segundos: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearInvitacionParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal al que lleva la invitación.
    pub channel_id: String,
    /// Caducidad en segundos (0 = no caduca; máximo 604800; por defecto 86400).
    pub caducidad_segundos: Option<u32>,
    /// Usos máximos (0 = ilimitados; máximo 100; por defecto 0).
    pub usos_maximos: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BorrarInvitacionParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Código de la invitación (la parte final del enlace).
    pub codigo: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearWebhookParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del canal donde publicará el webhook.
    pub channel_id: String,
    /// Nombre del webhook (1–80 caracteres).
    pub nombre: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BorrarWebhookParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del webhook.
    pub webhook_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CrearEventoParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// Nombre del evento (≤ 100 caracteres).
    pub nombre: String,
    /// Descripción (≤ 1000 caracteres).
    pub descripcion: Option<String>,
    /// Inicio en ISO 8601 con zona (2030-05-01T20:00:00+02:00); debe ser futuro.
    pub inicio: String,
    /// Fin en ISO 8601 con zona; posterior al inicio. Obligatorio con lugar externo.
    pub fin: Option<String>,
    /// Lugar externo (≤ 100 caracteres). Excluyente con `canal_id`.
    pub lugar: Option<String>,
    /// Canal de voz o escenario donde se celebra. Excluyente con `lugar`.
    pub canal_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct EditarEventoParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del evento.
    pub evento_id: String,
    pub nombre: Option<String>,
    pub descripcion: Option<String>,
    /// Nuevo inicio (ISO 8601 con zona, futuro).
    pub inicio: Option<String>,
    /// Nuevo fin (ISO 8601 con zona, posterior al inicio).
    pub fin: Option<String>,
    /// Nuevo lugar externo (convierte el evento en externo).
    pub lugar: Option<String>,
    /// Nuevo canal de voz o escenario.
    pub canal_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct CancelarEventoParams {
    /// ID del servidor. Si se omite se usa el servidor activo.
    pub guild_id: Option<String>,
    /// ID del evento.
    pub evento_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RestoreParams {
    /// Omit snapshot_id to list saved snapshots. Otherwise generate a read-only proposal.
    pub snapshot_id: Option<String>,
    #[serde(default)]
    pub undo: bool,
    #[serde(default)]
    pub delete_extra: bool,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SnapshotParams {
    pub snapshot_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ApplyRestoreParams {
    /// Identifier of the exact reviewed proposal, generated by info_restauracion.
    pub id: String,
    /// Server name required when deleting extras. Never infer user confirmation.
    #[serde(default)]
    pub confirmation: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GuardarPlantillaPlanParams {
    /// Markdown plan of the server. It must describe at least one role or category.
    pub plan: String,
    /// Name of the new template.
    pub nombre: String,
    #[serde(default)]
    pub descripcion: String,
    /// Comma-separated tags.
    #[serde(default)]
    pub etiquetas: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GuardarPlantillaSnapshotParams {
    /// Identifier returned by listar_snapshots (active bot and server only).
    pub snapshot_id: String,
    /// Name of the new template.
    pub nombre: String,
    #[serde(default)]
    pub descripcion: String,
    /// Comma-separated tags.
    #[serde(default)]
    pub etiquetas: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ProponerCorreccionParams {
    pub guild_id: Option<String>,
    /// A finding exactly as returned by informe_permisos.
    pub finding: serde_json::Value,
}
