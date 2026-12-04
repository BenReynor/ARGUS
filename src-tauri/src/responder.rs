//! Responder en Discord: para cada mensaje dirigido al bot, escribe «escribiendo…»,
//! lee el contexto del canal, lanza el agente (sin herramientas, con límite de
//! tiempo) y contesta como respuesta al mensaje original. Las respuestas se
//! encolan por canal y como mucho `MAX_AGENTES` agentes corren a la vez.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};
use twilight_model::channel::message::AllowedMentions;
use twilight_model::id::Id;

use crate::asistente::{clasificar_error, OrdenAgente};
use crate::chat::{
    confirmacion_de, debe_responder, orden_chat, prompt_chat, separar_orden_tipo, Confirmacion,
    MensajeContexto, MensajeEntrante, TipoOrden,
};
use crate::db::GuildSettings;
use crate::discord::{build_client, traducir_error, MAX_LONGITUD_MENSAJE};
use crate::propuesta::{con_servidor, EstadoAccion, Propuesta, ResultadoAccion, ResumenPropuesta};

mod constructor;
mod conversacion;
mod jerarquia_autor;
mod mensajes;
pub(crate) mod ordenar;
mod permisos_autor;
mod propuestas;

/// Agentes simultáneos en total.
pub const MAX_AGENTES: usize = 3;
/// Tiempo máximo de un agente.
pub const LIMITE_AGENTE: Duration = Duration::from_secs(60);

/// Colas por canal (una respuesta a la vez) y tope global de agentes.
pub struct Coordinador {
    canales: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>,
    /// Una conversación continua por servidor: sus turnos van de uno en uno,
    /// aunque lleguen de canales distintos.
    sesiones: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>,
    agentes: Arc<Semaphore>,
    /// Última respuesta (segundos) por (servidor, usuario).
    ultimas: Mutex<HashMap<(u64, u64), u64>>,
    /// Servidores con un constructor de propuestas en marcha.
    constructores: Mutex<HashSet<u64>>,
    /// Propuestas esperando el «sí» de su autor, por (servidor, canal, autor).
    pendientes: Mutex<HashMap<(u64, u64, u64), Pendiente>>,
    pendientes_slash: Mutex<HashMap<u64, ordenar::PendienteSlash>>,
    /// Servidores donde se está aplicando una propuesta.
    aplicando: Mutex<HashSet<u64>>,
    /// Cuánto vive una propuesta pendiente.
    caducidad: Duration,
    costes: Mutex<HashMap<(u64, u64, u64), tokio::sync::oneshot::Sender<bool>>>,
    activas: Mutex<HashMap<(u64, u64, u64), Arc<Parada>>>,
    /// Última respuesta espontánea (segundos) por (servidor, canal).
    espontaneas: Mutex<HashMap<(u64, u64), u64>>,
    /// Reloj (segundos) y azar (0–99) inyectables para las respuestas espontáneas.
    reloj: Arc<dyn Fn() -> u64 + Send + Sync>,
    azar: Arc<dyn Fn() -> u32 + Send + Sync>,
}

fn azar_0_99() -> u32 {
    let mut b = [0u8; 4];
    if getrandom::getrandom(&mut b).is_err() {
        return 100; // sin azar: nunca responde por probabilidad
    }
    u32::from_le_bytes(b) % 100
}

/// Cancelación privada de una orden, compartida con su ejecutor.
#[derive(Default)]
struct Parada {
    cancelar: Arc<AtomicBool>,
    aviso: tokio::sync::Notify,
}

struct GuardiaOrden {
    coord: Arc<Coordinador>,
    clave: (u64, u64, u64),
    parada: Arc<Parada>,
}

impl Drop for GuardiaOrden {
    fn drop(&mut self) {
        self.coord.activas.lock().unwrap().remove(&self.clave);
        self.coord.costes.lock().unwrap().remove(&self.clave);
    }
}

/// Tiempo que una propuesta espera el «sí».
pub const CADUCIDAD_PROPUESTA: Duration = Duration::from_secs(300);

/// Una propuesta publicada que espera confirmación.
pub struct Pendiente {
    propuesta: Propuesta,
    /// Mensaje del bot que la publicó.
    mensaje_id: u64,
    creada: Instant,
}

/// Qué hay pendiente para una clave (se retira al consultarlo).
pub enum EstadoPendiente {
    Ninguna,
    Caducada,
    Vigente(Pendiente),
}

/// Reserva de «aplicando» de un servidor: se libera al soltarla.
pub struct GuardiaAplicacion {
    coord: Arc<Coordinador>,
    guild: u64,
}

impl Drop for GuardiaAplicacion {
    fn drop(&mut self) {
        self.coord.aplicando.lock().unwrap().remove(&self.guild);
    }
}

/// Reserva del constructor de un servidor: se libera al soltarla.
pub struct GuardiaConstructor {
    coord: Arc<Coordinador>,
    guild: u64,
}

impl Drop for GuardiaConstructor {
    fn drop(&mut self) {
        self.coord.constructores.lock().unwrap().remove(&self.guild);
    }
}

impl Default for Coordinador {
    fn default() -> Self {
        Self::nuevo(MAX_AGENTES)
    }
}

impl Coordinador {
    pub fn nuevo(max_agentes: usize) -> Self {
        Self::con_caducidad(max_agentes, CADUCIDAD_PROPUESTA)
    }

    pub fn con_caducidad(max_agentes: usize, caducidad: Duration) -> Self {
        Self {
            canales: Mutex::new(HashMap::new()),
            sesiones: Mutex::new(HashMap::new()),
            agentes: Arc::new(Semaphore::new(max_agentes)),
            ultimas: Mutex::new(HashMap::new()),
            constructores: Mutex::new(HashSet::new()),
            pendientes: Mutex::new(HashMap::new()),
            pendientes_slash: Mutex::new(HashMap::new()),
            aplicando: Mutex::new(HashSet::new()),
            caducidad,
            costes: Mutex::new(HashMap::new()),
            activas: Mutex::new(HashMap::new()),
            espontaneas: Mutex::new(HashMap::new()),
            reloj: Arc::new(ahora_s),
            azar: Arc::new(azar_0_99),
        }
    }

    /// Sustituye el reloj y el azar (pruebas).
    pub fn con_reloj_y_azar(
        mut self,
        reloj: Arc<dyn Fn() -> u64 + Send + Sync>,
        azar: Arc<dyn Fn() -> u32 + Send + Sync>,
    ) -> Self {
        self.reloj = reloj;
        self.azar = azar;
        self
    }

    fn registrar(self: &Arc<Self>, e: &Entrada) -> GuardiaOrden {
        let clave = (e.guild_id, e.msg.canal_id, e.msg.autor_id);
        let parada = Arc::new(Parada::default());
        self.activas.lock().unwrap().insert(clave, parada.clone());
        GuardiaOrden {
            coord: self.clone(),
            clave,
            parada,
        }
    }

    /// Guarda una propuesta pendiente (sustituye la anterior de la misma clave)
    /// y olvida las caducadas.
    pub fn guardar_pendiente(&self, clave: (u64, u64, u64), propuesta: Propuesta, mensaje_id: u64) {
        let mut p = self.pendientes.lock().unwrap();
        p.retain(|_, v| v.creada.elapsed() < self.caducidad);
        p.insert(
            clave,
            Pendiente {
                propuesta,
                mensaje_id,
                creada: Instant::now(),
            },
        );
    }

    /// Retira la propuesta pendiente de la clave.
    pub fn sacar_pendiente(&self, clave: (u64, u64, u64)) -> EstadoPendiente {
        match self.pendientes.lock().unwrap().remove(&clave) {
            None => EstadoPendiente::Ninguna,
            Some(p) if p.creada.elapsed() >= self.caducidad => EstadoPendiente::Caducada,
            Some(p) => EstadoPendiente::Vigente(p),
        }
    }

    /// ¿Hay en ese canal una propuesta vigente de otro autor publicada en `mensaje`?
    fn es_de_otro(&self, guild: u64, canal: u64, autor: u64, mensaje: Option<u64>) -> bool {
        let Some(mensaje) = mensaje else {
            return false;
        };
        self.pendientes.lock().unwrap().iter().any(|(k, v)| {
            k.0 == guild
                && k.1 == canal
                && k.2 != autor
                && v.mensaje_id == mensaje
                && v.creada.elapsed() < self.caducidad
        })
    }

    /// Marca el servidor como «aplicando»; `None` si ya se está aplicando algo.
    pub fn tomar_aplicacion(self: &Arc<Self>, guild: u64) -> Option<GuardiaAplicacion> {
        self.aplicando
            .lock()
            .unwrap()
            .insert(guild)
            .then(|| GuardiaAplicacion {
                coord: self.clone(),
                guild,
            })
    }

    pub fn esta_aplicando(&self, guild: u64) -> bool {
        self.aplicando.lock().unwrap().contains(&guild)
    }

    /// Reserva el constructor del servidor; `None` si ya hay uno en marcha.
    pub fn tomar_constructor(self: &Arc<Self>, guild: u64) -> Option<GuardiaConstructor> {
        self.constructores
            .lock()
            .unwrap()
            .insert(guild)
            .then(|| GuardiaConstructor {
                coord: self.clone(),
                guild,
            })
    }

    /// Un hueco del tope global de agentes.
    pub async fn permiso_agente(&self) -> OwnedSemaphorePermit {
        self.agentes
            .clone()
            .acquire_owned()
            .await
            .expect("el semáforo nunca se cierra")
    }

    /// Espera el turno del canal y después un hueco global. Se suelta al soltar
    /// el resultado. Los locks std se toman en bloques sin `.await`.
    /// Turno de la conversación continua del servidor `guild`.
    pub async fn turno_sesion(&self, guild: u64) -> OwnedMutexGuard<()> {
        let cola = {
            let mut s = self.sesiones.lock().unwrap();
            s.entry(guild).or_default().clone()
        };
        cola.lock_owned().await
    }

    pub async fn turno(&self, canal: u64) -> (OwnedMutexGuard<()>, OwnedSemaphorePermit) {
        let cola = {
            let mut c = self.canales.lock().unwrap();
            c.entry(canal).or_default().clone()
        };
        let guardia = cola.lock_owned().await;
        let permiso = self
            .agentes
            .clone()
            .acquire_owned()
            .await
            .expect("el semáforo nunca se cierra");
        (guardia, permiso)
    }
}

fn ahora_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Archivo adjunto de un mensaje.
#[derive(Debug, Clone, Default)]
pub struct Adjunto {
    pub nombre: String,
    pub url: String,
    /// Tamaño declarado por Discord (bytes).
    pub tamano: u64,
}

/// Tamaño máximo de un plan enviado como archivo.
pub const MAX_ARCHIVO: usize = 200 * 1024;
/// Dónde se explica la sintaxis del plan.
pub const ENLACE_MANUAL: &str =
    "https://github.com/BenReynor/ARGUS/blob/main/docs/PLAN_SERVIDOR.md";
/// Líneas de aviso del análisis que se publican como máximo.
const MAX_AVISOS: usize = 10;

fn es_archivo_de_plan(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    n.ends_with(".md") || n.ends_with(".txt")
}

/// Descarga `url` (http/https) con tope de tamaño y de tiempo.
pub async fn descargar_archivo(url: &str, max: usize) -> Result<Vec<u8>, String> {
    use hyper::body::HttpBody;
    let uri: hyper::Uri = url
        .parse()
        .map_err(|_| "Invalid file address".to_string())?;
    if !matches!(uri.scheme_str(), Some("http") | Some("https")) {
        return Err("Invalid file address".into());
    }
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let cliente = hyper::Client::builder().build::<_, hyper::Body>(https);
    let leer = async {
        let resp = cliente
            .get(uri)
            .await
            .map_err(|e| format!("Download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Download failed: HTTP {}", resp.status().as_u16()));
        }
        let mut cuerpo = resp.into_body();
        let mut datos = Vec::new();
        while let Some(trozo) = cuerpo.data().await {
            let trozo = trozo.map_err(|e| format!("Download failed: {e}"))?;
            datos.extend_from_slice(&trozo);
            if datos.len() > max {
                return Err("The file is too large".to_string());
            }
        }
        Ok(datos)
    };
    tokio::time::timeout(Duration::from_secs(30), leer)
        .await
        .map_err(|_| "Download failed: timed out".to_string())?
}

/// Un mensaje de servidor ya traducido a lo que necesita el conversador.
#[derive(Debug, Clone, Default)]
pub struct Entrada {
    pub cupo: Option<Arc<CupoRespuesta>>,
    pub adjuntos: Vec<Adjunto>,
    pub msg: MensajeEntrante,
    pub mensaje_id: u64,
    pub guild_id: u64,
    pub texto: String,
    pub autor_nombre: String,
    /// Nombres de los roles del autor en Discord, del más alto al más bajo
    /// (modo personaje: el rango sale de Discord, no de lo que diga el mensaje).
    pub autor_rangos: Vec<String>,
    pub servidor: String,
    pub canal: String,
}

#[derive(Debug)]
pub struct CupoRespuesta {
    dia: Mutex<String>,
    max: u32,
    reservada: AtomicBool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Resultado {
    /// No había que responder (o el agente no está disponible, ya anotado).
    Ignorado,
    Respondido,
    /// El agente o Discord fallaron: no se respondió nada en Discord.
    Error(String),
}

type Registro = Arc<dyn Fn(String) + Send + Sync>;
type BuscarAgente = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;
type FuturoPlan = Pin<Box<dyn Future<Output = String> + Send>>;
type FuturoAplicar = Pin<Box<dyn Future<Output = Result<ResumenPropuesta, String>> + Send>>;

/// Tamaño máximo (caracteres) del resumen y la lista de cambios en Discord.
pub const MAX_PROPUESTA: usize = 1800;

/// Lo que el constructor de propuestas necesita de la app.
#[derive(Clone)]
pub struct ContextoOrdenes {
    /// Ruta del binario `argus-mcp`.
    pub ruta_mcp: Arc<dyn Fn() -> Result<String, String> + Send + Sync>,
    /// Plan guardado del servidor (vacío si no hay).
    pub leer_plan: Arc<dyn Fn(u64) -> FuturoPlan + Send + Sync>,
    /// Contexto guardado del servidor (vacío si no hay).
    pub leer_contexto: Arc<dyn Fn(u64) -> FuturoPlan + Send + Sync>,
    /// Roles y canales conocidos del servidor, para validar.
    pub nombres: Arc<dyn Fn(u64) -> crate::propuesta::Nombres + Send + Sync>,
    /// Roles y canales del servidor, para compilar un plan.
    pub existentes:
        Arc<dyn Fn(u64) -> (Vec<crate::state::Role>, Vec<crate::state::Channel>) + Send + Sync>,
    /// Aplica la propuesta (ya con el servidor puesto): `ejecutar_propuesta`.
    pub aplicar: Arc<dyn Fn(Propuesta, Arc<AtomicBool>, u64) -> FuturoAplicar + Send + Sync>,
    /// Idioma de la interfaz.
    pub idioma: Arc<dyn Fn() -> String + Send + Sync>,
}

/// Todo lo necesario para responder con un bot concreto.
#[derive(Clone)]
pub struct Conversador {
    pub pool: Option<sqlx::SqlitePool>,
    pub token: String,
    pub base_url: Option<String>,
    pub bot_id: u64,
    pub coord: Arc<Coordinador>,
    pub limite: Duration,
    pub registro: Registro,
    pub buscar_agente: BuscarAgente,
    pub limite_constructor: Arc<dyn Fn() -> Duration + Send + Sync>,
    pub ordenes: ContextoOrdenes,
}

/// Parte un texto en trozos de como mucho `max` caracteres, cortando en saltos
/// de línea o espacios cuando se puede.
pub fn partir_mensaje(texto: &str, max: usize) -> Vec<String> {
    let mut trozos = Vec::new();
    let mut resto: Vec<char> = texto.trim().chars().collect();
    while resto.len() > max {
        let ventana = &resto[..max];
        let corte = ventana
            .iter()
            .rposition(|c| *c == '\n')
            .or_else(|| ventana.iter().rposition(|c| c.is_whitespace()))
            .filter(|p| *p > max / 2)
            .unwrap_or(max);
        let trozo: String = resto[..corte].iter().collect();
        let trozo = trozo.trim().to_string();
        if !trozo.is_empty() {
            trozos.push(trozo);
        }
        resto.drain(..corte);
        while resto.first().is_some_and(|c| c.is_whitespace()) {
            resto.remove(0);
        }
    }
    let ultimo: String = resto.iter().collect();
    if !ultimo.trim().is_empty() {
        trozos.push(ultimo.trim().to_string());
    }
    trozos
}

/// Solo se puede mencionar al autor; nunca @everyone, @here ni roles.
pub fn menciones_permitidas(autor_id: u64, avisar_autor: bool) -> AllowedMentions {
    AllowedMentions {
        parse: Vec::new(),
        replied_user: avisar_autor,
        roles: Vec::new(),
        users: Id::new_checked(autor_id).into_iter().collect(),
    }
}

async fn leer_agente(
    out: Option<tokio::process::ChildStdout>,
    err: Option<tokio::process::ChildStderr>,
) -> (String, String) {
    use tokio::io::AsyncReadExt;
    let o = async {
        let mut s = String::new();
        if let Some(mut o) = out {
            let _ = o.read_to_string(&mut s).await;
        }
        s
    };
    let e = async {
        let mut s = String::new();
        if let Some(mut e) = err {
            let _ = e.read_to_string(&mut s).await;
        }
        s
    };
    tokio::join!(o, e)
}

/// Ejecuta la orden y devuelve su salida de texto. Al pasar `limite` mata el
/// proceso y su grupo.
pub async fn ejecutar_texto(orden: &OrdenAgente, limite: Duration) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    crate::asistente::preparar_directorio(orden)?;
    let mut cmd = tokio::process::Command::new(&orden.programa);
    cmd.args(&orden.args)
        .envs(orden.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&orden.directorio)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut hijo = crate::asistente::lanzar_agente(&mut cmd)
        .await
        .map_err(|e| format!("Could not start the AI agent: {e}"))?;
    let pid = hijo.id();
    if let Some(mut stdin) = hijo.stdin.take() {
        let texto = orden.stdin.clone();
        tokio::spawn(async move {
            let _ = stdin.write_all(texto.as_bytes()).await;
        });
    }
    let lectura = leer_agente(hijo.stdout.take(), hijo.stderr.take());
    let resultado = tokio::time::timeout(limite, async {
        let ((o, e), estado) = tokio::join!(lectura, hijo.wait());
        (o, e, estado)
    })
    .await;
    let (salida, errores, estado) = match resultado {
        Ok(r) => r,
        Err(_) => {
            if let Some(p) = pid {
                crate::asistente::matar_grupo(p);
            }
            let _ = hijo.start_kill();
            return Err(crate::asistente::ERROR_TIEMPO_IA.into());
        }
    };
    if !matches!(&estado, Ok(s) if s.success()) {
        let crudo = if errores.trim().is_empty() {
            &salida
        } else {
            &errores
        };
        return Err(if crudo.trim().is_empty() {
            "The AI agent stopped unexpectedly".into()
        } else {
            clasificar_error(crudo)
        });
    }
    if salida.trim().is_empty() {
        return Err("The AI agent returned an empty reply".into());
    }
    Ok(salida.trim().to_string())
}

/// Motivo cuando ya se está aplicando una propuesta en el servidor.
const MOTIVO_APLICANDO: &str = "A proposal is being applied in this server";
/// Errores que se listan al publicar el resultado.
const MAX_ERRORES: usize = 10;

/// Lo que devuelve el constructor: una propuesta o, si no la incluyó, su texto
/// (una pregunta o el motivo), que se publica en el canal.
enum Construido {
    Propuesta(crate::asistente::EventoPropuesta),
    Respuesta(String),
}

fn validar_orden_discord(p: &Propuesta, ajustes: &GuildSettings) -> Result<(), String> {
    p.validar_desde_discord(&ajustes.ordenes_permitidas)?;
    let n = p.acciones.len();
    let max = ajustes.ordenes_max_acciones.clamp(1, 500);
    if n > max as usize {
        return Err(format!(
            "The proposal has {n} actions, exceeding the Discord order limit of {max}"
        ));
    }
    Ok(())
}

/// Máximo de caracteres de la respuesta del constructor que se publica.
const MAX_RESPUESTA_CONSTRUCTOR: usize = 1500;

/// Resultado de aplicar: «Hecho: N cambios, M con error» y los errores.
pub fn texto_resultado(r: &ResumenPropuesta, idioma: &str) -> String {
    let fallos = r.fallidas + r.omitidas;
    let resumen = if r.hechas == 1 {
        format!("Done: 1 change, {fallos} with errors")
    } else {
        format!("Done: {} changes, {} with errors", r.hechas, fallos)
    };
    texto_resultado_con_encabezado(r, idioma, &resumen)
}

fn texto_resultado_con_encabezado(r: &ResumenPropuesta, idioma: &str, encabezado: &str) -> String {
    let mut texto = crate::i18n::tr(idioma, encabezado);
    let con_error: Vec<&ResultadoAccion> = r
        .resultados
        .iter()
        .filter(|x| x.estado != EstadoAccion::Ok)
        .collect();
    for x in con_error.iter().take(MAX_ERRORES) {
        let mensaje: String = x.mensaje.chars().take(200).collect();
        texto.push_str(&format!("\n• {}: {}", x.descripcion, mensaje));
    }
    if con_error.len() > MAX_ERRORES {
        texto.push('\n');
        texto.push_str(&crate::i18n::tr(
            idioma,
            &format!("…and {} more errors", con_error.len() - MAX_ERRORES),
        ));
    }
    if r.canceladas > 0 {
        texto.push('\n');
        texto.push_str(&crate::i18n::tr(
            idioma,
            &format!("{} actions were not attempted", r.canceladas),
        ));
    }
    texto
}

/// Texto que se publica: resumen y cambios agrupados (como mucho `max` caracteres;
/// el resto se cuenta en «…y N cambios más») y, si hace falta, el aviso de confirmar.
pub fn texto_propuesta(
    ev: &crate::asistente::EventoPropuesta,
    confirmar: bool,
    idioma: &str,
    max: usize,
) -> String {
    let mut texto: String = ev.propuesta.resumen.trim().chars().take(max / 3).collect();
    for (i, c) in ev.validacion.cambios.iter().enumerate() {
        let linea = format!("\n• {c}");
        if texto.chars().count() + linea.chars().count() > max {
            let resto = ev.validacion.cambios.len() - i;
            texto.push('\n');
            texto.push_str(&crate::i18n::tr(
                idioma,
                &format!("…and {resto} more changes"),
            ));
            break;
        }
        texto.push_str(&linea);
    }
    if confirmar {
        texto.push_str("\n\n");
        texto.push_str(&crate::i18n::tr(
            idioma,
            "Reply **yes** within the next 5 minutes to apply it",
        ));
    }
    texto
}

const VER_CANAL: u64 = 1 << 10;
const ADMINISTRADOR: u64 = 1 << 3;

/// Al unir overwrites de roles, permitir tiene prioridad sobre denegar.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum CambioVista {
    #[default]
    SinCambio,
    Denegar,
    Permitir,
}

impl CambioVista {
    fn aplicar(self, visible: bool) -> bool {
        match self {
            Self::SinCambio => visible,
            Self::Denegar => false,
            Self::Permitir => true,
        }
    }
}

#[derive(Default)]
struct VistaCanal<'a> {
    todos: CambioVista,
    roles: HashMap<&'a str, CambioVista>,
    miembros: HashMap<&'a str, CambioVista>,
}

impl<'a> VistaCanal<'a> {
    fn nueva(
        canal: &'a crate::state::Channel,
        canales: &'a [crate::state::Channel],
        guild: &str,
    ) -> Option<Self> {
        // Discord copia los overwrites de la categoría a los hijos sincronizados.
        // Una lista explícita del hijo (incluso vacía) es su propia ACL.
        let overwrites = match (&canal.overwrites, &canal.parent_id) {
            (Some(overwrites), _) => Some(overwrites),
            (None, Some(id)) => canales.iter().find(|p| p.id == *id)?.overwrites.as_ref(),
            (None, None) => None,
        };
        let mut vista = Self::default();
        for o in overwrites.into_iter().flatten() {
            let (allow, deny) = (o.allow.parse::<u64>().ok()?, o.deny.parse::<u64>().ok()?);
            let cambio = if allow & VER_CANAL != 0 {
                CambioVista::Permitir
            } else if deny & VER_CANAL != 0 {
                CambioVista::Denegar
            } else {
                continue;
            };
            match o.type_ {
                0 if o.id == guild => vista.todos = cambio,
                0 => {
                    vista.roles.insert(&o.id, cambio);
                }
                1 => {
                    vista.miembros.insert(&o.id, cambio);
                }
                _ => return None,
            }
        }
        Some(vista)
    }

    fn rol(&self, id: &str) -> CambioVista {
        self.roles.get(id).copied().unwrap_or_default()
    }

    fn visible(&self, base: bool, roles: CambioVista, miembro: Option<&str>) -> bool {
        let visible = roles.aplicar(self.todos.aplicar(base));
        miembro
            .and_then(|id| self.miembros.get(id))
            .map_or(visible, |cambio| cambio.aplicar(visible))
    }

    fn visible_para_autor(
        &self,
        base: u64,
        roles: &HashMap<&str, u64>,
        autor: &crate::state::Member,
        propietario: bool,
    ) -> bool {
        if propietario {
            return true;
        }
        let mut permisos = base;
        let mut cambio = CambioVista::SinCambio;
        for id in &autor.roles {
            let Some(bits) = roles.get(id.as_str()) else {
                return false;
            };
            permisos |= bits;
            cambio = cambio.max(self.rol(id));
        }
        permisos & ADMINISTRADOR != 0
            || self.visible(permisos & VER_CANAL != 0, cambio, Some(&autor.user_id))
    }
}

fn audiencia_incluida(
    origen: &VistaCanal<'_>,
    destino: &VistaCanal<'_>,
    base: u64,
    roles: &HashMap<&str, u64>,
) -> bool {
    if base & ADMINISTRADOR != 0 {
        return true;
    }
    let base = base & VER_CANAL != 0;
    if origen.todos.aplicar(base) && !destino.todos.aplicar(base) {
        return false;
    }

    // Un conjunto de roles se reduce a (VIEW_CHANNEL de base, cambio en el
    // origen, cambio en el destino). Hay como máximo 2 × 3 × 3 estados.
    // Los conjuntos con Administrador ven ambos canales y no pueden refutar la inclusión.
    let mut estados = HashSet::from([(base, CambioVista::SinCambio, CambioVista::SinCambio)]);
    for (&id, &bits) in roles {
        if bits & ADMINISTRADOR != 0 {
            continue;
        }
        let (en_origen, en_destino) = (origen.rol(id), destino.rol(id));
        let con_rol: Vec<_> = estados
            .iter()
            .map(|&(ver, a, b)| {
                (
                    ver || bits & VER_CANAL != 0,
                    a.max(en_origen),
                    b.max(en_destino),
                )
            })
            .collect();
        estados.extend(con_rol);
    }

    let miembros: HashSet<_> = origen
        .miembros
        .keys()
        .chain(destino.miembros.keys())
        .copied()
        .collect();
    estados.into_iter().all(|(ver, a, b)| {
        std::iter::once(None)
            .chain(miembros.iter().copied().map(Some))
            .all(|id| !origen.visible(ver, a, id) || destino.visible(ver, b, id))
    })
}

fn canales_consulta(
    canales: &[crate::state::Channel],
    roles: &[crate::state::Role],
    guild: &str,
    origen: &str,
    autor: &crate::state::Member,
    propietario: bool,
) -> Result<(String, bool), String> {
    let roles: HashMap<_, _> = roles
        .iter()
        .map(|r| {
            Ok((
                r.id.as_str(),
                r.permissions
                    .parse::<u64>()
                    .map_err(|_| "Could not determine channel permissions")?,
            ))
        })
        .collect::<Result<_, &str>>()?;
    let base = *roles
        .get(guild)
        .ok_or("Could not determine channel permissions")?;
    let canal_origen = canales
        .iter()
        .find(|c| c.id == origen)
        .ok_or("Response channel not found")?;
    let vista_origen = VistaCanal::nueva(canal_origen, canales, guild)
        .ok_or("Could not determine channel permissions")?;
    let visibles: Vec<_> = canales
        .iter()
        .filter(|c| {
            VistaCanal::nueva(c, canales, guild).is_some_and(|vista| {
                vista.visible_para_autor(base, &roles, autor, propietario)
                    && audiencia_incluida(&vista_origen, &vista, base, &roles)
            })
        })
        .collect();
    let parcial = visibles.len() != canales.len();
    let datos: Vec<_> = visibles.iter().map(|c| {
        let categoria = c.parent_id.as_ref().and_then(|id| visibles.iter().find(|p| &p.id == id)).map(|p| p.name.as_str());
        serde_json::json!({"name": c.name, "category": categoria, "is_category": c.channel_type == 4})
    }).collect();
    Ok((serde_json::to_string(&datos).unwrap_or_default(), parcial))
}

/// Modelo para el log: el elegido o, si está vacío, el del agente.
fn modelo_visible(a: &GuildSettings) -> String {
    if a.chat_modelo.trim().is_empty() {
        format!("{} (default)", a.chat_agente)
    } else {
        format!("{} {}", a.chat_agente, a.chat_modelo)
    }
}

#[cfg(all(test, unix))]
mod tests {
    include!("responder/tests/parte_1.rs");
    include!("responder/tests/parte_2.rs");
    include!("responder/tests/parte_3.rs");
    include!("responder/tests/parte_4.rs");
}
