//! Conexión al Gateway de Discord (twilight-gateway) mientras el bot está activo.
//! Cada evento recibido se aplica a los mapas con `mapa::aplicar_evento`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;
use twilight_gateway::{Intents, Shard, ShardId};
use twilight_model::gateway::event::Event;

use crate::chat::MensajeEntrante;
use crate::mapa::{aplicar_evento, ResumenCambio};
use crate::responder::{ContextoOrdenes, Conversador, Coordinador, Entrada, LIMITE_AGENTE};
use crate::state::ServerMap;

/// Intents que ARGUS necesita: servidores/canales/roles, miembros y mensajes de
/// servidor (para responder a menciones).
pub fn intents() -> Intents {
    Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_MESSAGES
}

/// Nombres de los roles `ids` del autor, del más alto al más bajo (como mucho 4).
pub fn rangos_de(roles: &[crate::state::Role], ids: &[String]) -> Vec<String> {
    let mut suyos: Vec<&crate::state::Role> =
        roles.iter().filter(|r| ids.contains(&r.id)).collect();
    suyos.sort_by_key(|r| std::cmp::Reverse(r.position));
    suyos.into_iter().take(4).map(|r| r.name.clone()).collect()
}

/// Convierte un mensaje de servidor en la entrada del conversador. `None` si no
/// es de un servidor. Los nombres salen de los mapas (o un valor genérico).
pub fn entrada_de(
    m: &twilight_model::channel::Message,
    mapas: &Mutex<HashMap<String, ServerMap>>,
) -> Option<Entrada> {
    let guild = m.guild_id?;
    let roles_autor: Vec<String> = m
        .member
        .as_ref()
        .map(|mb| mb.roles.iter().map(|r| r.to_string()).collect())
        .unwrap_or_default();
    let (servidor, canal, autor_rangos) = {
        let mapas = mapas.lock().unwrap();
        let mapa = mapas.get(&guild.to_string());
        let rangos = mapa
            .map(|x| rangos_de(&x.roles, &roles_autor))
            .unwrap_or_default();
        (
            mapa.map(|x| x.guild.name.clone())
                .unwrap_or_else(|| guild.to_string()),
            mapa.and_then(|x| {
                x.channels
                    .iter()
                    .find(|c| c.id == m.channel_id.to_string())
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| m.channel_id.to_string()),
            rangos,
        )
    };
    Some(Entrada {
        cupo: None,
        msg: MensajeEntrante {
            autor_id: m.author.id.get(),
            autor_es_bot: m.author.bot,
            autor_roles: roles_autor,
            canal_id: m.channel_id.get(),
            menciones: m.mentions.iter().map(|u| u.id.get()).collect(),
            responde_a_autor: m.referenced_message.as_ref().map(|r| r.author.id.get()),
            responde_a_mensaje: m
                .reference
                .as_ref()
                .and_then(|r| r.message_id)
                .map(|i| i.get()),
        },
        adjuntos: m
            .attachments
            .iter()
            .map(|a| crate::responder::Adjunto {
                nombre: a.filename.clone(),
                url: a.url.clone(),
                tamano: a.size,
            })
            .collect(),
        mensaje_id: m.id.get(),
        guild_id: guild.get(),
        texto: m.content.clone(),
        autor_nombre: m
            .author
            .global_name
            .clone()
            .unwrap_or_else(|| m.author.name.clone()),
        autor_rangos,
        servidor,
        canal,
    })
}

/// Crea el conversador de un bot: sus avisos van a Logs (evento `bot-log`).
fn conversador(
    app: &AppHandle,
    token: &str,
    bot_id: u64,
    pool: Option<sqlx::SqlitePool>,
    mapas: Arc<Mutex<HashMap<String, ServerMap>>>,
) -> Conversador {
    let app_limite = app.clone();
    let app_idioma = app.clone();
    let app_aplicar = app.clone();
    let app = app.clone();
    let pool_chat = pool.clone();
    let pool_aplicar = pool.clone();
    let pool_contexto = pool.clone();
    let mapas_existentes = mapas.clone();
    let ordenes = ContextoOrdenes {
        ruta_mcp: Arc::new(crate::commands::ruta_del_mcp),
        leer_plan: Arc::new(move |guild| {
            let pool = pool.clone();
            Box::pin(async move {
                match pool {
                    Some(p) => crate::db::leer_plan(&p, &bot_id.to_string(), &guild.to_string())
                        .await
                        .unwrap_or_default(),
                    None => String::new(),
                }
            })
        }),
        leer_contexto: Arc::new(move |guild| {
            let pool = pool_contexto.clone();
            Box::pin(async move {
                match pool {
                    Some(p) => {
                        crate::db::leer_contexto(&p, &bot_id.to_string(), &guild.to_string())
                            .await
                            .unwrap_or_default()
                    }
                    None => String::new(),
                }
            })
        }),
        existentes: Arc::new(move |guild| {
            let mapas = mapas_existentes.lock().unwrap();
            mapas
                .get(&guild.to_string())
                .map(|m| (m.roles.clone(), m.channels.clone()))
                .unwrap_or_default()
        }),
        nombres: Arc::new(move |guild| {
            let mapas = mapas.lock().unwrap();
            mapas
                .get(&guild.to_string())
                .map(|m| {
                    let mut nombres = crate::propuesta::Nombres::desde(&m.roles, &m.channels);
                    nombres.registrar_miembros(&m.members);
                    nombres
                })
                .unwrap_or_default()
        }),
        aplicar: Arc::new(move |propuesta, cancelar, guild| {
            let pool = pool_aplicar.clone();
            let config = app_aplicar
                .try_state::<crate::state::AppState>()
                .map(|state| {
                    let mut config = state.config.lock().unwrap().clone();
                    config.active_bot_id = Some(bot_id.to_string());
                    config.active_guild_id = Some(guild.to_string());
                    config
                });
            Box::pin(async move {
                let pool = pool.ok_or_else(|| "The database is not available".to_string())?;
                let config =
                    config.ok_or_else(|| "Application state is unavailable".to_string())?;
                let mcp = crate::mcp::ArgusMcp::con_contexto(pool, None, config);
                mcp.ejecutar_propuesta_con(&propuesta, &cancelar, &mut |_, _| {})
                    .await
            })
        }),
        idioma: Arc::new(move || {
            app_idioma
                .try_state::<crate::state::AppState>()
                .map(|s| crate::i18n::idioma(&s))
                .unwrap_or_else(|| crate::i18n::IDIOMA_DEFECTO.to_string())
        }),
    };
    Conversador {
        pool: pool_chat,
        limite_constructor: Arc::new(move || {
            app_limite
                .try_state::<crate::state::AppState>()
                .map(|s| s.config.lock().unwrap().ai_order_time_limit())
                .unwrap_or_else(|| crate::state::Config::default().ai_order_time_limit())
        }),
        ordenes,
        token: token.to_string(),
        base_url: None,
        bot_id,
        coord: Arc::new(Coordinador::default()),
        limite: LIMITE_AGENTE,
        registro: Arc::new(move |texto| {
            let lang = app
                .try_state::<crate::state::AppState>()
                .map(|s| crate::i18n::idioma(&s))
                .unwrap_or_else(|| crate::i18n::IDIOMA_DEFECTO.to_string());
            let texto = crate::i18n::tr(&lang, &texto);
            if let Err(e) = app.emit("bot-log", texto) {
                tracing::warn!("No se pudo emitir bot-log: {e}");
            }
        }),
        buscar_agente: Arc::new(|nombre| {
            crate::asistente::buscar_binario(nombre, &crate::asistente::carpetas_busqueda())
        }),
    }
}

/// Aplica un evento a todos los mapas (cada uno ignora los de otros servidores).
/// Devuelve cada cambio con el id de su servidor.
/// El lock se toma y se suelta aquí, sin `.await` de por medio.
pub fn aplicar_a_mapas(
    mapas: &Mutex<HashMap<String, ServerMap>>,
    evento: &Event,
) -> Vec<(String, ResumenCambio)> {
    let mut mapas = mapas.lock().unwrap();
    mapas
        .values_mut()
        .filter_map(|m| aplicar_evento(m, evento).map(|c| (m.guild.id.clone(), c)))
        .collect()
}

/// Nombre del evento Tauri que avisa a la UI de que el mapa cambió.
pub const EVENTO_MAPA: &str = "map-updated";

/// Espera de agrupación: varios eventos seguidos producen un solo aviso.
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// Nombre del evento Tauri que avisa a la UI de un cambio del estado del bot.
pub const EVENTO_ESTADO: &str = "bot-status-change";

/// Emite `bot-status-change` con el estado actual.
/// El último error va en el idioma de la config.
pub fn emitir_estado(app: &AppHandle, status: &crate::state::BotStatus) {
    let lang = app
        .try_state::<crate::state::AppState>()
        .map(|s| crate::i18n::idioma(&s))
        .unwrap_or_else(|| crate::i18n::IDIOMA_DEFECTO.to_string());
    let status = crate::i18n::estado_traducido(&lang, status.clone());
    if let Err(e) = app.emit(EVENTO_ESTADO, status) {
        tracing::warn!("No se pudo emitir bot-status-change: {e}");
    }
}

/// Aborta la tarea de avisos cuando se descarta (p. ej. al abortar el Gateway).
struct AbortAlSoltar(tokio::task::JoinHandle<()>);

impl Drop for AbortAlSoltar {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Espera cada `notify`, deja pasar `DEBOUNCE` y llama a `emitir` una sola vez.
async fn avisar_con_debounce(notify: Arc<Notify>, emitir: impl Fn()) {
    loop {
        notify.notified().await;
        tokio::time::sleep(DEBOUNCE).await;
        emitir();
    }
}

/// Lanza la tarea del Gateway. Twilight gestiona heartbeats y reconexión.
/// Tras aplicar eventos emite `map-updated` (agrupado con debounce).
pub fn lanzar(
    app: AppHandle,
    token: String,
    mapas: Arc<Mutex<HashMap<String, ServerMap>>>,
    estado: Arc<Mutex<crate::state::BotStatus>>,
    pool: Option<sqlx::SqlitePool>,
    bot_id: String,
    health: Arc<Mutex<Option<(String, bool)>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let conversador = bot_id
            .parse::<u64>()
            .ok()
            .map(|id| conversador(&app, &token, id, pool.clone(), mapas.clone()));
        let notify = Arc::new(Notify::new());
        let app_estado = app.clone();
        let _avisos = AbortAlSoltar(tokio::spawn(avisar_con_debounce(
            notify.clone(),
            move || {
                if let Err(e) = app.emit(EVENTO_MAPA, ()) {
                    tracing::warn!("No se pudo emitir map-updated: {e}");
                }
            },
        )));
        let mut detector = crate::destruction::Detector::default();
        let protection_token = token.clone();
        let mut shard = Shard::new(ShardId::ONE, token.clone(), intents());
        let mut aplicacion = None;
        loop {
            match shard.next_event().await {
                Ok(evento) => {
                    if let Event::Ready(ready) = &evento {
                        aplicacion = Some(ready.application.id);
                    }
                    if let (Event::GuildCreate(guild), Some(aplicacion), Some(conv), Some(pool)) =
                        (&evento, aplicacion, &conversador, &pool)
                    {
                        let (guild, pool, conv) = (guild.id, pool.clone(), conv.clone());
                        tokio::spawn(async move {
                            let ajustes = crate::db::get_guild_settings(
                                &pool,
                                &conv.bot_id.to_string(),
                                &guild.to_string(),
                            )
                            .await;
                            match ajustes {
                                Ok(ajustes) if ajustes.personality_enabled => {
                                    let cliente = crate::discord::build_client(&conv.token, None);
                                    if let Err(e) = crate::responder::ordenar::registrar(
                                        &cliente, aplicacion, guild,
                                    )
                                    .await
                                    {
                                        tracing::warn!(
                                            "Could not register /ordenar in {guild}: {e}"
                                        );
                                    }
                                }
                                Ok(_) => {}
                                Err(e) => {
                                    tracing::warn!("Could not read settings for {guild}: {e}")
                                }
                            }
                        });
                    }
                    if let (Event::InteractionCreate(interaccion), Some(conv)) =
                        (&evento, &conversador)
                    {
                        let interaccion = interaccion.0.clone();
                        let servidor = interaccion
                            .guild_id
                            .map(|id| {
                                let id = id.to_string();
                                mapas
                                    .lock()
                                    .unwrap()
                                    .get(&id)
                                    .map(|m| m.guild.name.clone())
                                    .unwrap_or(id)
                            })
                            .unwrap_or_default();
                        let conv = conv.clone();
                        tokio::spawn(async move {
                            if let Err(e) = conv.atender_ordenar(&interaccion, servidor).await {
                                tracing::warn!("{e}");
                            }
                        });
                    }
                    if matches!(&evento, Event::Ready(_) | Event::Resumed) {
                        if let Some((id, connected)) = health.lock().unwrap().as_mut() {
                            if id == &bot_id {
                                *connected = true;
                            }
                        }
                    }
                    if matches!(
                        &evento,
                        Event::GatewayClose(_)
                            | Event::GatewayInvalidateSession(_)
                            | Event::GatewayReconnect
                    ) {
                        if let Some((id, connected)) = health.lock().unwrap().as_mut() {
                            if id == &bot_id {
                                *connected = false;
                            }
                        }
                    }
                    if let (Event::MessageCreate(m), Some(conv), Some(pool)) =
                        (&evento, &conversador, &pool)
                    {
                        if let Some(entrada) = entrada_de(m, &mapas) {
                            let (conv, pool, bot_id) = (conv.clone(), pool.clone(), bot_id.clone());
                            tokio::spawn(async move {
                                let guild = entrada.guild_id.to_string();
                                match crate::db::get_guild_settings(&pool, &bot_id, &guild).await {
                                    Ok(ajustes) => {
                                        conv.atender(entrada, &ajustes).await;
                                    }
                                    Err(e) => {
                                        tracing::warn!("No se pudieron leer los ajustes: {e}")
                                    }
                                }
                            });
                        }
                    }
                    // Observar antes de aplicar: el primer borrado aún existe en el mapa.
                    if let (Some((guild, _, _)), Some(pool)) =
                        (crate::destruction::target(&evento), &pool)
                    {
                        match crate::db::get_guild_settings(pool, &bot_id, &guild).await {
                            Ok(settings) => {
                                let burst = {
                                    let maps = mapas.lock().unwrap();
                                    maps.get(&guild).and_then(|map| {
                                        detector.observe(
                                            map,
                                            &evento,
                                            &settings.destruction,
                                            chrono::Utc::now().timestamp_millis(),
                                        )
                                    })
                                };
                                if let Some(burst) = burst {
                                    let (app, pool, bot, token) = (
                                        app_estado.clone(),
                                        pool.clone(),
                                        bot_id.clone(),
                                        protection_token.clone(),
                                    );
                                    tokio::spawn(async move {
                                        match crate::destruction::protect(
                                            &pool,
                                            &bot,
                                            &token,
                                            None,
                                            burst,
                                            |alert| crate::destruction::notify(&app, alert),
                                        )
                                        .await
                                        {
                                            Ok(alert) => {
                                                let _ = app.emit("destruction-alert", &alert);
                                            }
                                            Err(e) => {
                                                let lang = app
                                                    .try_state::<crate::state::AppState>()
                                                    .map(|s| crate::i18n::idioma(&s))
                                                    .unwrap_or_else(|| "en".into());
                                                let text = crate::i18n::tr(
                                                    &lang,
                                                    &format!("Emergency protection failed: {e}"),
                                                );
                                                tracing::error!("{text}");
                                                let _ =
                                                    app.emit("bot-log", format!("[ERROR] {text}"));
                                                let _ = app
                                                    .notification()
                                                    .builder()
                                                    .title(crate::i18n::tr(
                                                        &lang,
                                                        "Mass deletion detected",
                                                    ))
                                                    .body(text)
                                                    .show();
                                            }
                                        }
                                    });
                                }
                            }
                            Err(e) => tracing::error!("No se pudo leer la protección: {e}"),
                        }
                    }
                    if let Some(pool) = &pool {
                        match crate::snapshots::departed::on_event(
                            pool, &bot_id, &token, None, &evento,
                        )
                        .await
                        {
                            Ok(logs) => {
                                let lang = app_estado
                                    .try_state::<crate::state::AppState>()
                                    .map(|s| crate::i18n::idioma(&s))
                                    .unwrap_or_else(|| "en".into());
                                for text in logs {
                                    let _ =
                                        app_estado.emit("bot-log", crate::i18n::tr(&lang, &text));
                                }
                            }
                            Err(e) => {
                                let lang = app_estado
                                    .try_state::<crate::state::AppState>()
                                    .map(|s| crate::i18n::idioma(&s))
                                    .unwrap_or_else(|| "en".into());
                                let _ = app_estado.emit(
                                    "bot-log",
                                    crate::i18n::tr(
                                        &lang,
                                        &format!("Returning member roles failed: {e}"),
                                    ),
                                );
                            }
                        }
                    }
                    let cambios = aplicar_a_mapas(&mapas, &evento);
                    for (guild_id, cambio) in &cambios {
                        tracing::info!("Mapa actualizado: {}", cambio.tipo);
                        if let Some(pool) = &pool {
                            if let Err(e) =
                                crate::persistencia::registrar_cambio(pool, guild_id, cambio).await
                            {
                                tracing::warn!("No se pudo registrar el cambio: {e}");
                            }
                        }
                    }
                    if !cambios.is_empty() {
                        notify.notify_one();
                    }
                }
                Err(e) => {
                    if let Some((id, connected)) = health.lock().unwrap().as_mut() {
                        if id == &bot_id {
                            *connected = false;
                        }
                    }
                    tracing::warn!("Gateway error: {e}");
                    if e.is_fatal() {
                        let nuevo = {
                            let mut st = estado.lock().unwrap();
                            st.running = false;
                            st.connected = false;
                            st.last_error = Some(format!("Gateway error: {e}"));
                            st.clone()
                        };
                        emitir_estado(&app_estado, &nuevo);
                        break;
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents_son_guilds_miembros_y_mensajes() {
        assert_eq!(
            intents(),
            Intents::GUILDS | Intents::GUILD_MEMBERS | Intents::GUILD_MESSAGES
        );
        assert!(!intents().contains(Intents::MESSAGE_CONTENT));
    }

    // Paused clock: the debounce is measured in virtual time, not wall time.
    #[tokio::test(start_paused = true)]
    async fn los_avisos_seguidos_se_agrupan_en_uno() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let notify = Arc::new(Notify::new());
        let cuenta = Arc::new(AtomicU32::new(0));
        let c = cuenta.clone();
        let tarea = tokio::spawn(avisar_con_debounce(notify.clone(), move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        notify.notify_one();
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            notify.notify_one();
        }
        tokio::time::sleep(DEBOUNCE * 2).await;
        assert!(cuenta.load(Ordering::SeqCst) <= 2);
        assert!(cuenta.load(Ordering::SeqCst) >= 1);
        tarea.abort();
    }

    #[test]
    fn evento_sin_mapas_no_cambia_nada() {
        let mapas = Mutex::new(HashMap::new());
        assert!(aplicar_a_mapas(&mapas, &Event::GatewayHeartbeatAck).is_empty());
    }

    #[test]
    fn rangos_del_autor_del_mas_alto_al_mas_bajo() {
        let rol = |id: &str, nombre: &str, pos: i32| crate::state::Role {
            id: id.into(),
            name: nombre.into(),
            color: 0,
            position: pos,
            permissions: String::new(),
            permissions_bitfield: None,
            member_count: 0,
            mentionable: false,
            hoist: false,
        };
        let roles = vec![
            rol("1", "Soldado", 3),
            rol("2", "Kaiser", 40),
            rol("3", "Ciudadano", 1),
            rol("4", "Otro", 9),
        ];
        let ids = vec!["1".to_string(), "2".to_string(), "3".to_string()];
        assert_eq!(
            rangos_de(&roles, &ids),
            vec!["Kaiser", "Soldado", "Ciudadano"]
        );
        assert!(rangos_de(&roles, &[]).is_empty());
    }
}
