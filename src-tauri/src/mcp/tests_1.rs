use super::*;
use crate::crypto;
use crate::db::{self, BotConfig};
use chrono::Utc;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "token-secreto-de-prueba.XYZ";

async fn snapshot_mcp() -> (tempfile_dir::Dir, ArgusMcp, MockServer) {
    let (dir, pool) = bd_temporal().await;
    guardar_bot(&pool).await;
    let server = discord_falso().await;
    for (suffix, data) in [
        ("", json!({"id":"555","name":"Fixture guild"})),
        (
            "/roles",
            json!([{"id":"555","name":"@everyone","permissions":"1024","position":0}]),
        ),
        ("/channels", json!([])),
        ("/members", json!([])),
        ("/emojis", json!([])),
        ("/stickers", json!([])),
        ("/webhooks", json!([])),
        ("/bans", json!([])),
    ] {
        get_json(&server, &format!("/api/v10/guilds/555{suffix}"), data).await;
    }
    let mcp = servidor(pool, &server).await;
    mcp.elegir_servidor_json("555").await.unwrap();
    (dir, mcp, server)
}

async fn assert_no_discord_writes(server: &MockServer) {
    assert!(server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| r.method.as_str() == "GET"));
}

#[tokio::test]
async fn snapshot_tool_lists_only_active_scope() {
    let (_dir, mcp, server) = snapshot_mcp().await;
    assert_eq!(
        v(mcp.listar_snapshots().await.unwrap())["snapshots"],
        json!([])
    );
    mcp.crear_snapshot().await.unwrap();
    assert_eq!(
        v(mcp.listar_snapshots().await.unwrap())["snapshots"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    mcp.state.config.lock().unwrap().active_guild_id = Some("556".into());
    mcp.state.save_config_to_pool(&mcp.pool).await.unwrap();
    assert_eq!(
        v(mcp.listar_snapshots().await.unwrap())["snapshots"],
        json!([])
    );
    assert_no_discord_writes(&server).await;
}

#[tokio::test]
async fn snapshot_tool_creates_local_capture_without_changing_discord() {
    let (_dir, mcp, server) = snapshot_mcp().await;
    let created = v(mcp.crear_snapshot().await.unwrap());
    let saved = crate::snapshots::load(
        &mcp.pool,
        "123456789",
        "555",
        created["snapshot_id"].as_str().unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(saved.guild_id, "555");
    assert_no_discord_writes(&server).await;
}

#[tokio::test]
async fn snapshot_tool_compares_without_applying_and_rejects_other_scope() {
    let (_dir, mcp, server) = snapshot_mcp().await;
    let created = v(mcp.crear_snapshot().await.unwrap());
    let id = created["snapshot_id"].as_str().unwrap().to_string();
    let comparison = v(mcp
        .comparar_snapshot(Parameters(SnapshotParams {
            snapshot_id: id.clone(),
        }))
        .await
        .unwrap());
    assert_eq!(comparison["counts"]["missing"], 0);
    mcp.state.config.lock().unwrap().active_guild_id = Some("556".into());
    mcp.state.save_config_to_pool(&mcp.pool).await.unwrap();
    assert!(mcp.comparar_snapshot_json(&id).await.is_err());
    assert_no_discord_writes(&server).await;
}

#[tokio::test]
async fn snapshot_tool_proposes_conflicts_and_direct_apply_cannot_execute() {
    let (_dir, mcp, server) = snapshot_mcp().await;
    let created = v(mcp.crear_snapshot().await.unwrap());
    let id = created["snapshot_id"].as_str().unwrap();
    let mut saved = crate::snapshots::load(&mcp.pool, "123456789", "555", id)
        .await
        .unwrap();
    saved
        .roles
        .push(json!({"id":"7","name":"Missing integration","managed":true,"permissions":"0"}));
    let id = crate::snapshots::store(&mcp.pool, "123456789", "555", &saved, false)
        .await
        .unwrap();
    let preview = v(mcp
        .info_restauracion(Parameters(RestoreParams {
            snapshot_id: Some(id),
            undo: false,
            delete_extra: false,
        }))
        .await
        .unwrap());
    assert_eq!(preview["requires_confirmation"], true);
    assert!(preview["unavailable"]
        .to_string()
        .contains("Managed role cannot be recreated"));
    let proposal: Propuesta = serde_json::from_value(preview["propuesta"].clone()).unwrap();
    assert_eq!(proposal.acciones[0].herramienta, "aplicar_restauracion");
    assert!(mcp
        .aplicar_restauracion(Parameters(ApplyRestoreParams {
            id: preview["id"].as_str().unwrap().into(),
            confirmation: "yes".into(),
        }))
        .await
        .unwrap_err()
        .contains("Allow the MCP to apply restores"));
    assert_no_discord_writes(&server).await;
    // Con el ajuste activado para este bot y servidor, la llamada directa aplica.
    crate::db::set_setting(
        &mcp.pool,
        &crate::snapshots::restore::mcp_restore_key("123456789", "555"),
        "true",
    )
    .await
    .unwrap();
    let applied = v(mcp
        .aplicar_restauracion(Parameters(ApplyRestoreParams {
            id: preview["id"].as_str().unwrap().into(),
            confirmation: String::new(),
        }))
        .await
        .unwrap());
    assert!(applied["total"].is_number(), "{applied}");
    // Simula el límite de procesos: importar la propuesta persistida sin reconstruirla.
    crate::snapshots::restore::forget_for_test(preview["id"].as_str().unwrap());
    crate::snapshots::restore::load_reviewed(
        &mcp.pool,
        &mcp.state,
        preview["id"].as_str().unwrap(),
    )
    .await
    .unwrap();
    assert_no_discord_writes(&server).await;
}

#[test]
fn color_acepta_hex_como_lo_devuelve_listar_roles_y_numero() {
    let de = |v: serde_json::Value| serde_json::from_value::<ColorParam>(v).unwrap();
    assert_eq!(de(json!("#5865F2")).a_u32().unwrap(), 0x5865F2);
    assert_eq!(de(json!("5865f2")).a_u32().unwrap(), 0x5865F2);
    assert_eq!(de(json!(255)).a_u32().unwrap(), 255);
    assert!(de(json!("azul")).a_u32().is_err());
    assert!(de(json!(0x0100_0000)).a_u32().is_err());
}

async fn bd_temporal() -> (tempfile_dir::Dir, SqlitePool) {
    let dir = tempfile_dir::Dir::nuevo();
    let pool = db::abrir_bd(&dir.0.join("argus.db")).await.unwrap();
    (dir, pool)
}

/// Carpeta temporal que se borra al soltarla (sin dependencias nuevas).
mod tempfile_dir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn nuevo() -> Self {
            let p = std::env::temp_dir().join(format!("argus-mcp-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

async fn guardar_bot(pool: &SqlitePool) {
    let now = Utc::now().to_rfc3339();
    db::upsert_bot(
        pool,
        &BotConfig {
            id: "123456789".into(),
            name: "Centinela".into(),
            token_ciphertext: crypto::encrypt(TOKEN).unwrap(),
            avatar: None,
            application_id: None,
            allowed_guilds: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        },
    )
    .await
    .unwrap();
}

async fn discord_falso() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me/guilds"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": "555", "name": "Taller", "icon": null, "owner": false,
             "permissions": "8", "features": []},
            {"id": "556", "name": "Casa", "icon": null, "owner": false,
             "permissions": "8", "features": []}
        ])))
        .mount(&server)
        .await;
    server
}

async fn servidor(pool: SqlitePool, discord: &MockServer) -> ArgusMcp {
    ArgusMcp::nuevo(pool, Some(discord.address().to_string()))
        .await
        .unwrap()
}

#[tokio::test]
async fn sin_bot_activo_todas_las_herramientas_lo_dicen() {
    let (_dir, pool) = bd_temporal().await;
    let discord = discord_falso().await;
    let mcp = servidor(pool, &discord).await;
    assert_eq!(mcp.estado_json().await.unwrap_err(), SIN_BOT);
    assert_eq!(mcp.listar_servidores_json().await.unwrap_err(), SIN_BOT);
    assert_eq!(mcp.elegir_servidor_json("555").await.unwrap_err(), SIN_BOT);
}

#[tokio::test]
async fn los_mensajes_salen_en_el_idioma_de_la_config() {
    let (_dir, pool) = bd_temporal().await;
    let discord = discord_falso().await;
    let mcp = servidor(pool.clone(), &discord).await;

    // Inglés por defecto.
    assert_eq!(
        mcp.estado().await.unwrap_err(),
        "No active bot in ARGUS: add or choose one in the app"
    );

    // Español con `ui_language = "es"` guardado en la base.
    mcp.state.config.lock().unwrap().ui_language = "es".to_string();
    mcp.state.save_config_to_pool(&pool).await.unwrap();
    assert_eq!(
        mcp.estado().await.unwrap_err(),
        "No hay bot activo en ARGUS: añade o elige uno en la app"
    );
    let err = mcp
        .elegir_servidor(Parameters(ElegirServidorParams {
            guild_id: "555".into(),
        }))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        "No hay bot activo en ARGUS: añade o elige uno en la app"
    );

    // Con bot activo: el servidor activo falta y el mensaje también se traduce.
    guardar_bot(&pool).await;
    assert_eq!(
        mcp.listar_canales(Parameters(ServidorParams::default()))
            .await
            .unwrap_err(),
        "No hay servidor activo en ARGUS: indica `guild_id` o elige uno con `elegir_servidor`"
    );
    mcp.state.config.lock().unwrap().ui_language = "en".to_string();
    mcp.state.save_config_to_pool(&pool).await.unwrap();
    assert_eq!(
        mcp.listar_canales(Parameters(ServidorParams::default()))
            .await
            .unwrap_err(),
        "No active server in ARGUS: pass `guild_id` or choose one with `elegir_servidor`"
    );
}

#[test]
fn las_descripciones_de_las_herramientas_estan_en_ingles() {
    for t in ArgusMcp::tool_router().list_all() {
        let d = t.description.as_deref().unwrap_or_default();
        assert!(
            !d.contains("Requiere") && !d.contains("opcional."),
            "{}",
            t.name
        );
        assert!(!d.contains("Solo lectura"), "{}", t.name);
    }
}

#[tokio::test]
async fn estado_muestra_bot_y_servidor_sin_token() {
    let (_dir, pool) = bd_temporal().await;
    guardar_bot(&pool).await;
    let discord = discord_falso().await;
    let mcp = servidor(pool, &discord).await;
    let v: serde_json::Value = serde_json::from_str(&mcp.estado_json().await.unwrap()).unwrap();
    assert_eq!(v["bot_activo"]["nombre"], "Centinela");
    assert!(v["servidor_activo"].is_null());
    assert!(!v.to_string().contains(TOKEN));
    assert!(!v.to_string().contains("token"));
}

#[tokio::test]
async fn listar_y_elegir_servidor_persiste_en_la_bd() {
    let (_dir, pool) = bd_temporal().await;
    guardar_bot(&pool).await;
    let discord = discord_falso().await;
    let mcp = servidor(pool.clone(), &discord).await;

    let lista: serde_json::Value =
        serde_json::from_str(&mcp.listar_servidores_json().await.unwrap()).unwrap();
    assert_eq!(lista["servidores"].as_array().unwrap().len(), 2);
    assert_eq!(lista["servidores"][0]["nombre"], "Taller");
    assert_eq!(lista["servidores"][0]["activo"], false);

    let elegido = mcp.elegir_servidor_json("556").await.unwrap();
    assert!(elegido.contains("Casa"));

    // Otra instancia (otro proceso) ve el cambio: está en la base.
    let otra = ArgusMcp::nuevo(pool, Some(discord.address().to_string()))
        .await
        .unwrap();
    let est: serde_json::Value = serde_json::from_str(&otra.estado_json().await.unwrap()).unwrap();
    assert_eq!(est["servidor_activo"]["id"], "556");
    assert_eq!(est["servidor_activo"]["nombre"], "Casa");
    let lista: serde_json::Value =
        serde_json::from_str(&otra.listar_servidores_json().await.unwrap()).unwrap();
    assert_eq!(lista["servidores"][1]["activo"], true);
}

#[tokio::test]
async fn elegir_servidor_desconocido_falla_y_no_cambia_nada() {
    let (_dir, pool) = bd_temporal().await;
    guardar_bot(&pool).await;
    let discord = discord_falso().await;
    let mcp = servidor(pool, &discord).await;
    let err = mcp.elegir_servidor_json("999").await.unwrap_err();
    assert!(err.contains("999"));
    let v: serde_json::Value = serde_json::from_str(&mcp.estado_json().await.unwrap()).unwrap();
    assert!(v["servidor_activo"].is_null());
}

#[tokio::test]
async fn las_herramientas_tienen_descripcion_y_esquema() {
    let tools = ArgusMcp::tool_router().list_all();
    let nombres: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    for n in [
        "estado",
        "listar_servidores",
        "elegir_servidor",
        "mapa_servidor",
        "listar_canales",
        "listar_roles",
        "listar_miembros",
        "info_miembro",
        "permisos_bot",
        "info_servidor",
        "ajustes_servidor",
        "registro_auditoria",
        "leer_mensajes",
        "buscar_mensajes",
        "listar_baneos",
        "listar_invitaciones",
        "listar_webhooks",
    ] {
        assert!(nombres.contains(&n.to_string()), "falta {n}");
    }
    for t in &tools {
        assert!(t.description.as_deref().is_some_and(|d| !d.is_empty()));
        assert_eq!(t.input_schema["type"], "object");
    }
    let elegir = tools.iter().find(|t| t.name == "elegir_servidor").unwrap();
    assert!(elegir.input_schema["properties"]["guild_id"].is_object());
    // `guild_id` es opcional en las herramientas de lectura.
    let canales = tools.iter().find(|t| t.name == "listar_canales").unwrap();
    assert!(canales.input_schema["properties"]["guild_id"].is_object());
    let requeridos = canales.input_schema.get("required");
    assert!(requeridos.is_none_or(|r| !r.to_string().contains("guild_id")));
}

// ---------------------------------------------------- herramientas de lectura

const WEBHOOK_TOKEN: &str = "wh-token-secreto";

fn rol(id: &str, nombre: &str, pos: u32, bits: u64) -> serde_json::Value {
    json!({"id": id, "name": nombre, "color": 255, "hoist": false, "flags": 0,
               "position": pos, "permissions": bits.to_string(), "managed": false,
               "mentionable": false})
}

fn miembro(id: &str, nombre: &str, nick: Option<&str>, roles: &[&str]) -> serde_json::Value {
    json!({"user": {"id": id, "username": nombre, "discriminator": "0",
                        "avatar": null, "bot": id == "123456789"},
               "nick": nick, "roles": roles,
               "joined_at": "2024-01-02T03:04:05.000000+00:00",
               "deaf": false, "mute": false, "flags": 0})
}

async fn get_json(server: &MockServer, ruta: &str, cuerpo: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(ruta))
        .respond_with(ResponseTemplate::new(200).set_body_json(cuerpo))
        .mount(server)
        .await;
}

/// Servidor 555 completo; el bot (rol 600) tiene `bits` de permisos.
async fn servidor_555(server: &MockServer, bits: u64) {
    get_json(
        server,
        "/api/v10/guilds/555",
        json!({
            "id": "555", "name": "Taller", "owner_id": "9", "description": "Una comunidad",
            "icon": null, "approximate_member_count": 3,
            "roles": [], "emojis": [], "features": [], "afk_timeout": 300,
            "afk_channel_id": "12", "system_channel_id": "11",
            "default_message_notifications": 1, "explicit_content_filter": 2,
            "verification_level": 3, "mfa_level": 0, "nsfw_level": 0,
            "premium_tier": 0, "system_channel_flags": 0
        }),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/roles",
        json!([
            rol("555", "@everyone", 0, 0),
            rol("600", "Bot", 5, bits),
            rol("700", "Moderadores", 3, 8192)
        ]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/channels",
        json!([
            {"id": "10", "type": 4, "name": "Texto", "position": 0,
             "permission_overwrites": []},
            {"id": "11", "type": 0, "name": "general", "position": 1, "parent_id": "10",
             "topic": "Charla del taller",
             "permission_overwrites": [{"id": "700", "type": 0, "allow": "1024", "deny": "0"}]},
            {"id": "12", "type": 2, "name": "Voz", "position": 2, "parent_id": "10",
             "permission_overwrites": []},
            {"id": "13", "type": 0, "name": "suelto", "position": 3,
             "permission_overwrites": []}
        ]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/members",
        json!([
            miembro("123456789", "centinela", None, &["600"]),
            miembro("1001", "ana", Some("Anita"), &["700"]),
            miembro("1002", "beto", None, &[])
        ]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/members/123456789",
        miembro("123456789", "centinela", None, &["600"]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/members/1001",
        miembro("1001", "ana", Some("Anita"), &["700"]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/bans",
        json!([{"reason": "spam", "user": {"id": "1004", "username": "malo",
                    "discriminator": "0", "avatar": null}}]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/audit-logs",
        json!({
            "audit_log_entries": [{"id": "1", "user_id": "7", "target_id": "88",
                                   "action_type": 12, "changes": []}],
            "users": [{"id": "7", "username": "mod", "discriminator": "0", "avatar": null}],
            "webhooks": [], "integrations": [], "threads": [],
            "application_commands": [], "auto_moderation_rules": [],
            "guild_scheduled_events": []
        }),
    )
    .await;
    get_json(
        server,
        "/api/v10/channels/11/messages",
        json!([
            {"id": "302", "channel_id": "11", "content": "segundo", "pinned": false,
             "timestamp": "2026-10-27T10:00:00.000000+00:00",
             "author": {"id": "1001", "username": "ana", "discriminator": "0",
                        "avatar": null}},
            {"id": "301", "channel_id": "11", "content": "primero", "pinned": false,
             "timestamp": "2026-10-27T09:00:00.000000+00:00",
             "author": {"id": "1002", "username": "beto", "discriminator": "0",
                        "avatar": null}}
        ]),
    )
    .await;
    get_json(
        server,
        "/api/v10/channels/13/messages",
        json!([
            {"id": "402", "channel_id": "13", "content": "nada de nada", "pinned": false,
             "timestamp": "2026-10-27T12:00:00.000000+00:00",
             "author": {"id": "1002", "username": "beto", "discriminator": "0",
                        "avatar": null}},
            {"id": "401", "channel_id": "13", "content": "Reunión mañana a las 10",
             "pinned": false, "timestamp": "2026-10-27T11:00:00.000000+00:00",
             "author": {"id": "1001", "username": "ana", "discriminator": "0",
                        "avatar": null}}
        ]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/invites",
        json!([{"code": "abc123", "uses": 2, "max_uses": 0, "max_age": 0,
                    "channel": {"id": "11", "name": "general"},
                    "inviter": {"id": "1001", "username": "ana"}}]),
    )
    .await;
    get_json(
        server,
        "/api/v10/guilds/555/webhooks",
        json!([{"id": "900", "name": "Avisos", "channel_id": "11",
                    "token": WEBHOOK_TOKEN}]),
    )
    .await;
}

const TODO: u64 = 8; // Administrator

async fn mcp_con_servidor(bits: u64, activo: bool) -> (tempfile_dir::Dir, ArgusMcp, MockServer) {
    let (dir, pool) = bd_temporal().await;
    guardar_bot(&pool).await;
    let discord = discord_falso().await;
    servidor_555(&discord, bits).await;
    // Crear un canal dentro de una categoría lee antes sus permisos para
    // copiarlos: respuesta genérica (sin permisos propios) de baja prioridad.
    Mock::given(method("GET"))
        .and(wiremock::matchers::path_regex(r"^/api/v10/channels/\d+$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "10", "type": 4, "guild_id": "555", "name": "Categoría",
            "position": 0, "permission_overwrites": []
        })))
        .with_priority(10)
        .mount(&discord)
        .await;
    let mcp = servidor(pool, &discord).await;
    if activo {
        mcp.elegir_servidor_json("555").await.unwrap();
    }
    (dir, mcp, discord)
}

fn v(texto: String) -> serde_json::Value {
    serde_json::from_str(&texto).unwrap()
}

#[tokio::test]
async fn mapa_y_listas_usan_el_servidor_activo_con_nombres() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;

    let mapa = v(mcp.mapa_servidor_json(None).await.unwrap());
    assert_eq!(mapa["servidor"]["nombre"], "Taller");
    assert_eq!(mapa["categorias"][0]["nombre"], "Texto");
    assert_eq!(mapa["categorias"][0]["canales"][0]["nombre"], "general");
    assert_eq!(mapa["categorias"][0]["canales"][1]["tipo"], "voz");
    assert_eq!(mapa["sin_categoria"][0]["nombre"], "suelto");
    assert_eq!(mapa["miembros_cargados"], 3);
    let mods = mapa["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "700")
        .unwrap();
    assert_eq!(mods["miembros"], 1);

    let canales = v(mcp.listar_canales_json(None).await.unwrap());
    let general = &canales["canales"][1];
    assert_eq!(general["categoria"], "Texto");
    assert_eq!(general["overwrites"][0]["tipo"], "rol");
    // Legibles: nombre del rol y nombres de la API, como los que acepta permiso_canal.
    assert_eq!(general["overwrites"][0]["nombre"], "Moderadores");
    assert_eq!(general["overwrites"][0]["permitir"], json!(["ViewChannel"]));
    assert_eq!(general["overwrites"][0]["denegar"], json!([]));
    // La descripción del canal también se ve (para reescribirla o revisarla).
    assert_eq!(general["tema"], "Charla del taller");

    let roles = v(mcp.listar_roles_json(None).await.unwrap());
    assert_eq!(roles["roles"][0]["nombre"], "Bot");
    assert_eq!(roles["roles"][0]["color"], "#0000ff");
    assert_eq!(roles["roles"][1]["permisos"][0], "Gestionar mensajes");

    let info = v(mcp.info_servidor_json(None).await.unwrap());
    assert_eq!(
        (info["nombre"].as_str(), info["miembros_aprox"].as_u64()),
        (Some("Taller"), Some(3))
    );
}

#[tokio::test]
async fn miembros_con_busqueda_y_limite_e_info_miembro() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;

    let todos = v(mcp.listar_miembros_json(None, None, None).await.unwrap());
    assert_eq!(todos["total_servidor"], 3);
    assert_eq!(todos["devueltos"], 3);

    let limitado = v(mcp.listar_miembros_json(None, None, Some(1)).await.unwrap());
    assert_eq!(
        (
            limitado["devueltos"].as_u64(),
            limitado["coincidencias"].as_u64()
        ),
        (Some(1), Some(3))
    );

    let por_apodo = v(mcp
        .listar_miembros_json(None, Some("ANIT"), None)
        .await
        .unwrap());
    assert_eq!(por_apodo["coincidencias"], 1);
    assert_eq!(por_apodo["miembros"][0]["usuario"], "ana");
    assert_eq!(
        por_apodo["miembros"][0]["roles"][0]["nombre"],
        "Moderadores"
    );

    let por_id = v(mcp
        .listar_miembros_json(None, Some("1002"), None)
        .await
        .unwrap());
    assert_eq!(por_id["miembros"][0]["usuario"], "beto");

    let uno = v(mcp.info_miembro_json(None, "1001").await.unwrap());
    assert_eq!(uno["apodo"], "Anita");
    assert_eq!(uno["roles"][0]["id"], "700");
    assert_eq!(uno["roles"][0]["nombre"], "Moderadores");
    assert!(mcp.info_miembro_json(None, "abc").await.is_err());
}

#[tokio::test]
async fn permisos_ajustes_y_auditoria() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;

    let permisos = v(mcp.permisos_bot_json(None).await.unwrap());
    assert_eq!(permisos["bot"]["nombre"], "Centinela");
    assert!(permisos["permisos"].to_string().contains("Banear miembros"));

    let ajustes = v(mcp.ajustes_servidor_json(None).await.unwrap());
    assert_eq!(ajustes["nombre"], "Taller");
    assert_eq!(ajustes["canal_del_sistema"]["nombre"], "general");
    assert_eq!(ajustes["canal_afk"]["nombre"], "Voz");
    assert_eq!(ajustes["afk_segundos"], 300);

    let auditoria = v(mcp.registro_auditoria_json(None).await.unwrap());
    assert_eq!(auditoria["entradas"][0]["accion"], "Canal eliminado");
    assert_eq!(auditoria["entradas"][0]["autor"], "mod");
}

#[tokio::test]
async fn mensajes_baneos_invitaciones_y_webhooks_sin_token() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;

    let todos = v(mcp.leer_mensajes_json(None, "11", None).await.unwrap());
    assert_eq!(todos["mensajes"].as_array().unwrap().len(), 2);
    assert_eq!(todos["mensajes"][0]["author_name"], "ana");
    let uno = v(mcp.leer_mensajes_json(None, "11", Some(1)).await.unwrap());
    assert_eq!(uno["mensajes"].as_array().unwrap().len(), 1);
    assert_eq!(uno["mensajes"][0]["content"], "segundo");
    // Más de 50 se recorta a 50 (Discord entrega 2 aquí) y 0 sube a 1.
    let cero = v(mcp.leer_mensajes_json(None, "11", Some(0)).await.unwrap());
    assert_eq!(cero["mensajes"].as_array().unwrap().len(), 1);
    assert_eq!(
        v(mcp.leer_mensajes_json(None, "11", Some(500)).await.unwrap())["mensajes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let bans = v(mcp.listar_baneos_json(None).await.unwrap());
    assert_eq!(bans["baneos"][0]["username"], "malo");
    assert_eq!(bans["baneos"][0]["reason"], "spam");

    let inv = v(mcp.listar_invitaciones_json(None).await.unwrap());
    assert_eq!(inv["invitaciones"][0]["code"], "abc123");
    assert_eq!(inv["invitaciones"][0]["channel_name"], "general");

    let whs = mcp.listar_webhooks_json(None).await.unwrap();
    assert!(!whs.contains(WEBHOOK_TOKEN));
    assert!(!whs.contains("discord.com/api/webhooks"));
    let whs = v(whs);
    assert_eq!(whs["webhooks"][0]["nombre"], "Avisos");
    assert_eq!(whs["webhooks"][0]["canal"], "general");
}

#[tokio::test]
async fn buscar_mensajes_en_varios_canales_sin_tildes_ni_mayusculas() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;

    // «REUNION» (sin tilde, en mayúsculas) encuentra «Reunión» en #suelto.
    let r = v(mcp
        .buscar_mensajes_json(None, "REUNION", None, None, None)
        .await
        .unwrap());
    assert_eq!(r["total"], 1);
    let m = &r["coincidencias"][0];
    assert_eq!(m["canal"], "suelto");
    assert_eq!(m["canal_id"], "13");
    assert_eq!(m["autor"]["id"], "1001");
    assert_eq!(m["autor"]["nombre"], "ana");
    assert_eq!(m["mensaje_id"], "401");
    assert_eq!(m["enlace"], "https://discord.com/channels/555/13/401");
    assert_eq!(m["fecha"], "2026-10-27T11:00:00.000000+00:00");
    assert_eq!(m["fragmento"], "Reunión mañana a las 10");
    // Solo los canales de texto (el de voz no se lee) y cuántos se revisaron.
    let rev = r["revisados_por_canal"].as_array().unwrap();
    assert_eq!(rev.len(), 2);
    assert_eq!(rev[0]["canal"], "general");
    assert_eq!(rev[0]["revisados"], 2);
    assert_eq!(rev[1]["canal"], "suelto");
    assert_eq!(rev[1]["revisados"], 2);

    // Coincidencias en dos canales a la vez.
    let r = v(mcp
        .buscar_mensajes_json(None, "r", None, None, None)
        .await
        .unwrap());
    let canales: Vec<_> = r["coincidencias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["canal"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(canales, ["general", "suelto"]);

    // Canales por nombre (con #) o por ID.
    let pedidos = ["#General".to_string(), "13".to_string()];
    let r = v(mcp
        .buscar_mensajes_json(None, "r", Some(&pedidos), None, None)
        .await
        .unwrap());
    assert_eq!(r["total"], 2);
    let solo = ["suelto".to_string()];
    let r = v(mcp
        .buscar_mensajes_json(None, "r", Some(&solo), None, None)
        .await
        .unwrap());
    assert_eq!(r["total"], 1);
    assert_eq!(r["revisados_por_canal"].as_array().unwrap().len(), 1);
    let mal = ["no-existe".to_string()];
    assert!(mcp
        .buscar_mensajes_json(None, "r", Some(&mal), None, None)
        .await
        .is_err());
}

#[tokio::test]
async fn buscar_mensajes_filtra_por_autor() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;
    // «e» aparece en mensajes de ana y de beto; con autor solo salen los suyos.
    let todos = v(mcp
        .buscar_mensajes_json(None, "e", None, None, None)
        .await
        .unwrap());
    assert_eq!(todos["total"], 4);
    let ana = v(mcp
        .buscar_mensajes_json(None, "e", None, Some("ANA"), None)
        .await
        .unwrap());
    assert_eq!(ana["total"], 2);
    for c in ana["coincidencias"].as_array().unwrap() {
        assert_eq!(c["autor"]["nombre"], "ana");
    }
    let por_id = v(mcp
        .buscar_mensajes_json(None, "e", None, Some("1002"), None)
        .await
        .unwrap());
    assert_eq!(por_id["total"], 2);
    assert_eq!(por_id["coincidencias"][0]["autor"]["id"], "1002");
}

#[tokio::test]
async fn buscar_mensajes_sin_resultados_y_con_limite() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;
    let r = v(mcp
        .buscar_mensajes_json(None, "zzzz", None, None, None)
        .await
        .unwrap());
    assert_eq!(r["total"], 0);
    assert!(r["coincidencias"].as_array().unwrap().is_empty());
    // Aun sin resultados se informa de lo revisado.
    assert_eq!(r["revisados_por_canal"][0]["revisados"], 2);

    // Con límite 1 solo se revisa el mensaje más reciente de cada canal.
    let r = v(mcp
        .buscar_mensajes_json(None, "r", None, None, Some(1))
        .await
        .unwrap());
    assert_eq!(r["revisados_por_canal"][0]["revisados"], 1);
    assert_eq!(r["revisados_por_canal"][1]["revisados"], 1);
    // Lo más nuevo de #general es «segundo» (sin «r») y de #suelto «nada de nada».
    assert_eq!(r["total"], 0);
    // 0 sube a 1 y un límite enorme se recorta (aquí solo hay 2 por canal).
    let r = v(mcp
        .buscar_mensajes_json(None, "r", None, None, Some(0))
        .await
        .unwrap());
    assert_eq!(r["revisados_por_canal"][0]["revisados"], 1);
    let r = v(mcp
        .buscar_mensajes_json(None, "r", None, None, Some(9999))
        .await
        .unwrap());
    assert_eq!(r["revisados_por_canal"][0]["revisados"], 2);

    // Texto vacío y sin servidor activo.
    assert!(mcp
        .buscar_mensajes_json(None, "  ", None, None, None)
        .await
        .is_err());
}

#[test]
fn plegar_y_fragmento() {
    assert_eq!(plegar("  CanciÓn Ñu "), "cancion ñu");
    let largo = format!("{} Árbol {}", "x".repeat(300), "y".repeat(300));
    let f = fragmento_de(&largo, "arbol").unwrap();
    assert!(f.starts_with('…') && f.ends_with('…'));
    assert!(f.contains("Árbol"));
    assert!(f.chars().count() <= FRAGMENTO_MAX + 2);
    assert!(fragmento_de("nada", "zzz").is_none());
}

#[tokio::test]
async fn guild_id_explicito_funciona_sin_servidor_activo() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, false).await;
    let roles = v(mcp.listar_roles_json(Some("555")).await.unwrap());
    assert_eq!(roles["roles"].as_array().unwrap().len(), 3);
    let info = v(mcp.info_servidor_json(Some(" 555 ")).await.unwrap());
    assert_eq!(info["nombre"], "Taller");
}

#[tokio::test]
async fn sin_servidor_activo_las_herramientas_lo_dicen() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, false).await;
    let resultados = [
        mcp.mapa_servidor_json(None).await,
        mcp.listar_canales_json(None).await,
        mcp.listar_roles_json(None).await,
        mcp.listar_miembros_json(None, None, None).await,
        mcp.info_miembro_json(None, "1001").await,
        mcp.permisos_bot_json(None).await,
        mcp.info_servidor_json(None).await,
        mcp.ajustes_servidor_json(None).await,
        mcp.registro_auditoria_json(None).await,
        mcp.leer_mensajes_json(None, "11", None).await,
        mcp.buscar_mensajes_json(None, "hola", None, None, None)
            .await,
        mcp.listar_baneos_json(None).await,
        mcp.listar_invitaciones_json(None).await,
        mcp.listar_webhooks_json(None).await,
    ];
    for r in resultados {
        assert_eq!(r.unwrap_err(), SIN_SERVIDOR);
    }
}

#[tokio::test]
async fn sin_bot_activo_las_herramientas_de_lectura_lo_dicen() {
    let (_dir, pool) = bd_temporal().await;
    let discord = discord_falso().await;
    let mcp = servidor(pool, &discord).await;
    assert_eq!(
        mcp.mapa_servidor_json(Some("555")).await.unwrap_err(),
        SIN_BOT
    );
    assert_eq!(mcp.listar_canales_json(None).await.unwrap_err(), SIN_BOT);
    assert_eq!(
        mcp.leer_mensajes_json(None, "11", None).await.unwrap_err(),
        SIN_BOT
    );
    assert_eq!(mcp.listar_webhooks_json(None).await.unwrap_err(), SIN_BOT);
}

#[tokio::test]
async fn falta_de_permiso_se_informa_como_en_la_app() {
    let (_d, mcp, _s) = mcp_con_servidor(0, true).await;
    assert_eq!(
        mcp.listar_baneos_json(None).await.unwrap_err(),
        "The bot is missing the permission «Banear miembros»"
    );
    assert_eq!(
        mcp.registro_auditoria_json(None).await.unwrap_err(),
        "The bot is missing the permission «Ver registro de auditoría»"
    );
    assert_eq!(
        mcp.listar_webhooks_json(None).await.unwrap_err(),
        "The bot is missing the permission «Gestionar webhooks»"
    );
    assert_eq!(
        mcp.leer_mensajes_json(None, "11", None).await.unwrap_err(),
        "The bot is missing the permission «Leer el historial de mensajes»"
    );
}

// ------------------------------------------- escritura: mensajes, canales, roles

const GESTIONAR_MENSAJES: u64 = 1 << 13;
const GESTIONAR_CANALES: u64 = 1 << 4;
const GESTIONAR_ROLES: u64 = 1 << 28;
const JERARQUIA: &str = "That role is above the bot's role: move it up in Server settings → Roles";

fn mensaje_discord(id: &str, canal: &str) -> serde_json::Value {
    json!({
        "id": id, "channel_id": canal, "content": "hola",
        "timestamp": "2026-10-27T10:00:00.000000+00:00",
        "edited_timestamp": null, "tts": false, "mention_everyone": false,
        "mentions": [], "mention_roles": [], "attachments": [], "embeds": [],
        "pinned": false, "type": 0,
        "author": {"id": "1", "username": "bot", "discriminator": "0", "avatar": null}
    })
}

/// Acepta una petición de cambio exactamente `veces` veces.
async fn aceptar(
    server: &MockServer,
    metodo: &str,
    ruta: &str,
    estado: u16,
    cuerpo: Option<serde_json::Value>,
    veces: u64,
) {
    let mut r = ResponseTemplate::new(estado);
    if let Some(c) = cuerpo {
        r = r.set_body_json(c);
    }
    Mock::given(method(metodo))
        .and(path(ruta))
        .respond_with(r)
        .expect(veces)
        .mount(server)
        .await;
}

/// Ninguna petición de cambio debe llegar al Discord falso.
async fn prohibir_cambios(server: &MockServer) {
    for metodo in ["POST", "PATCH", "PUT", "DELETE"] {
        Mock::given(method(metodo))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(server)
            .await;
    }
}

/// Añade al servidor falso un rol «Alto» por encima del rol del bot.
async fn con_rol_alto(server: &MockServer, bits: u64) {
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            rol("555", "@everyone", 0, 0),
            rol("600", "Bot", 5, bits),
            rol("700", "Moderadores", 3, 8192),
            rol("900", "Alto", 9, 0)
        ])))
        .with_priority(1)
        .mount(server)
        .await;
}

fn canal_nuevo(nombre: &str, tipo: Option<&str>) -> CrearCanalParams {
    CrearCanalParams {
        permisos: None,
        guild_id: None,
        nombre: nombre.into(),
        tipo: tipo.map(str::to_string),
        categoria_id: None,
        tema: None,
        nsfw: None,
        slowmode_segundos: None,
    }
}

fn editar_canal_nombre(id: &str, nombre: &str) -> EditarCanalParams {
    EditarCanalParams {
        guild_id: None,
        channel_id: id.into(),
        nombre: Some(nombre.into()),
        categoria_id: None,
        tema: None,
        nsfw: None,
        slowmode_segundos: None,
    }
}

fn rol_nuevo(nombre: &str) -> CrearRolParams {
    CrearRolParams {
        guild_id: None,
        nombre: nombre.into(),
        color: None,
        separado: None,
        mencionable: None,
        permisos: None,
    }
}

fn editar_rol_nombre(id: &str, nombre: &str) -> EditarRolParams {
    EditarRolParams {
        guild_id: None,
        role_id: id.into(),
        nombre: Some(nombre.into()),
        color: None,
        separado: None,
        mencionable: None,
        permisos: None,
    }
}

fn pos(id: &str, p: u64) -> Posicion {
    Posicion {
        id: id.into(),
        posicion: p,
    }
}

fn permiso(target: &str, tipo: &str) -> PermisoCanalParams {
    PermisoCanalParams {
        guild_id: None,
        channel_id: "11".into(),
        target_id: target.into(),
        tipo: tipo.into(),
        permitir: None,
        denegar: None,
    }
}

fn quitar_permiso(target: &str, tipo: &str) -> QuitarPermisoCanalParams {
    QuitarPermisoCanalParams {
        guild_id: None,
        channel_id: "11".into(),
        target_id: target.into(),
        tipo: tipo.into(),
    }
}

fn snowflake_hace_dias(dias: i64) -> String {
    let ms = chrono::Utc::now().timestamp_millis() - dias * 86_400_000;
    (((ms - 1_420_070_400_000) as u64) << 22).to_string()
}

fn avisar_a(user: &str, motivo: &str, dm: Option<bool>) -> AvisarParams {
    AvisarParams {
        guild_id: None,
        user_id: user.into(),
        motivo: motivo.into(),
        mensaje_id: None,
        dm,
    }
}
