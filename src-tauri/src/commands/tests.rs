use super::*;
use sqlx::sqlite::SqlitePoolOptions;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn pool_en_memoria() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("BD en memoria");
    db::run_migrations(&pool).await.expect("migraciones");
    pool
}

#[tokio::test]
async fn lista_guilds_del_bot_activo_y_actualiza_la_tabla() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me/guilds"))
        .and(header("authorization", "Bot token-guilds"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"id": "111", "name": "Uno", "icon": "abcdef0123456789abcdef0123456789",
             "owner": false, "permissions": "0", "features": []},
            {"id": "222", "name": "Dos", "icon": null,
             "owner": true, "permissions": "8", "features": []}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let pool = pool_en_memoria().await;
    // Un servidor viejo en caché debe desaparecer tras sincronizar.
    db::upsert_guild(
        &pool,
        &db::GuildCache {
            id: "999".into(),
            name: "Viejo".into(),
            icon: None,
            member_count: 0,
            joined_at: None,
        },
    )
    .await
    .unwrap();

    let state = AppState::new();
    let bot = BotConfig {
        id: "1".into(),
        name: "bot".into(),
        token_ciphertext: crypto::encrypt("token-guilds").unwrap(),
        avatar: None,
        application_id: None,
        allowed_guilds: vec![],
        created_at: String::new(),
        updated_at: String::new(),
    };
    {
        let mut c = state.config.lock().unwrap();
        c.bots.push(bot);
        c.active_bot_id = Some("1".into());
    }

    let addr = server.address().to_string();
    let guilds = sincronizar_guilds(&pool, &state, Some(&addr))
        .await
        .expect("sincronizar");

    assert_eq!(guilds.len(), 2);
    assert_eq!(guilds[0].id, "111");
    assert_eq!(guilds[0].name, "Uno");
    assert!(guilds[0].icon.is_some());
    assert_eq!(guilds[1].name, "Dos");
    assert!(guilds[1].icon.is_none());

    let en_bd = db::list_guilds_cached(&pool).await.unwrap();
    assert_eq!(en_bd.len(), 2);
    assert!(en_bd.iter().all(|g| g.id != "999"));
}

async fn mock_aplicacion(server: &MockServer, auth: &str, id: &str) {
    mock_aplicacion_flags(server, auth, id, 1 << 14).await;
}

async fn mock_aplicacion_flags(server: &MockServer, auth: &str, id: &str, flags: u64) {
    Mock::given(method("GET"))
        .and(path("/api/v10/oauth2/applications/@me"))
        .and(header("authorization", auth))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": id,
            "name": "app",
            "description": "",
            "bot_public": true,
            "bot_require_code_grant": false,
            "summary": "",
            "rpc_origins": [],
            "verify_key": "abc",
            "icon": null,
            "flags": flags
        })))
        .expect(1)
        .mount(server)
        .await;
}

#[test]
fn ruta_del_mcp_apunta_a_argus_mcp_junto_al_ejecutable() {
    let ruta = ruta_del_mcp().unwrap();
    assert!(ruta.contains("argus-mcp"), "{ruta}");
}

#[tokio::test]
async fn invite_url_usa_el_id_de_aplicacion_del_bot_activo() {
    let server = MockServer::start().await;
    mock_aplicacion(&server, "Bot token-inv", "777888999").await;

    let pool = pool_en_memoria().await;
    let state = estado_con_bot_activo("token-inv");
    let addr = server.address().to_string();
    let url = enlace_de_invitacion(&pool, &state, Some(&addr))
        .await
        .expect("enlace");

    assert!(url.starts_with(
            "https://discord.com/oauth2/authorize?client_id=777888999&scope=bot%20applications.commands&permissions="
        ));
    // Queda guardado para no volver a pedirlo.
    assert_eq!(
        state.get_active_bot().unwrap().application_id.as_deref(),
        Some("777888999")
    );
}

#[tokio::test]
async fn registra_bot_con_datos_oficiales_y_token_cifrado() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .and(header("authorization", "Bot token-valido"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "123456789",
            "username": "bot-oficial",
            "discriminator": "0",
            "avatar": "abcdef0123456789abcdef0123456789",
            "bot": true,
            "mfa_enabled": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    mock_aplicacion(&server, "Bot token-valido", "555000111").await;

    let pool = pool_en_memoria().await;
    let addr = server.address().to_string();
    let (bot, aviso) = registrar_bot(&pool, "token-valido", Some(&addr))
        .await
        .expect("registro");
    assert_eq!(aviso, None);

    assert_eq!(bot.id, "123456789");
    assert_eq!(bot.name, "bot-oficial");
    assert_eq!(bot.application_id.as_deref(), Some("555000111"));
    assert!(bot.avatar.is_some());
    assert_ne!(bot.token_ciphertext, "token-valido");

    let guardado = db::get_bot(&pool, "123456789")
        .await
        .unwrap()
        .expect("bot guardado");
    assert_eq!(guardado.name, "bot-oficial");
    assert_eq!(guardado.avatar, bot.avatar);
    assert_eq!(guardado.application_id.as_deref(), Some("555000111"));
    assert_eq!(
        crypto::decrypt(&guardado.token_ciphertext).unwrap(),
        "token-valido"
    );
}

#[tokio::test]
async fn token_rechazado_401_no_guarda_nada() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
            "message": "401: Unauthorized",
            "code": 0
        })))
        .expect(1)
        .mount(&server)
        .await;

    let pool = pool_en_memoria().await;
    let addr = server.address().to_string();
    let err = registrar_bot(&pool, "token-malo", Some(&addr))
        .await
        .expect_err("debe fallar");

    assert_eq!(err, "Invalid token");
    assert!(db::list_bots(&pool).await.unwrap().is_empty());
}

async fn mock_usuario(server: &MockServer, auth: &str) {
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .and(header("authorization", auth))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "123456789",
            "username": "bot-oficial",
            "discriminator": "0",
            "avatar": null,
            "bot": true,
            "mfa_enabled": false
        })))
        .mount(server)
        .await;
}

#[tokio::test]
async fn registrar_bot_avisa_sin_intent_de_miembros() {
    let server = MockServer::start().await;
    mock_usuario(&server, "Bot token-sin").await;
    mock_aplicacion_flags(&server, "Bot token-sin", "5", 1 << 12).await;
    let pool = pool_en_memoria().await;
    let addr = server.address().to_string();
    let (_, aviso) = registrar_bot(&pool, "token-sin", Some(&addr))
        .await
        .expect("el aviso no es un error");
    assert_eq!(
        aviso.as_deref(),
        Some("Enable «Server Members Intent» in the Developer Portal → Bot")
    );
    assert_eq!(db::list_bots(&pool).await.unwrap().len(), 1);
}

#[tokio::test]
async fn registrar_bot_no_avisa_con_intent_limitado() {
    let server = MockServer::start().await;
    mock_usuario(&server, "Bot token-lim").await;
    mock_aplicacion_flags(&server, "Bot token-lim", "5", 1 << 15).await;
    let pool = pool_en_memoria().await;
    let addr = server.address().to_string();
    let (_, aviso) = registrar_bot(&pool, "token-lim", Some(&addr))
        .await
        .unwrap();
    assert_eq!(aviso, None);
}

#[tokio::test]
async fn start_bot_avisa_sin_intent_y_no_avisa_con_intent() {
    for (flags, esperado) in [(0u64, true), (1 << 14, false)] {
        let server = MockServer::start().await;
        mock_usuario(&server, "Bot token-flags").await;
        mock_aplicacion_flags(&server, "Bot token-flags", "5", flags).await;
        let state = estado_con_bot_activo("token-flags");
        let addr = server.address().to_string();
        let status = conectar_bot(None, &state, Some(&addr))
            .await
            .expect("conexión");
        assert!(status.connected);
        assert_eq!(status.warning.is_some(), esperado, "flags {flags}");
        assert_eq!(state.bot_status.lock().unwrap().warning.is_some(), esperado);
    }
}

fn estado_con_bot_activo(token: &str) -> AppState {
    let state = AppState::new();
    let now = Utc::now().to_rfc3339();
    let bot = BotConfig {
        id: "123456789".to_string(),
        name: "nombre-viejo".to_string(),
        token_ciphertext: crypto::encrypt(token).unwrap(),
        avatar: None,
        application_id: None,
        allowed_guilds: Vec::new(),
        created_at: now.clone(),
        updated_at: now,
    };
    {
        let mut config = state.config.lock().unwrap();
        config.bots.push(bot);
    }
    state.set_active_bot("123456789");
    state
}

#[tokio::test]
async fn start_bot_sin_bot_activo_falla() {
    let state = AppState::new();
    let err = conectar_bot(None, &state, None)
        .await
        .expect_err("debe fallar");
    assert_eq!(err, "No bot selected");
}

#[tokio::test]
async fn start_bot_valida_token_y_queda_conectado() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .and(header("authorization", "Bot token-valido"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "123456789",
            "username": "bot-oficial",
            "discriminator": "0",
            "avatar": null,
            "bot": true,
            "mfa_enabled": false
        })))
        .expect(1)
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-valido");
    let addr = server.address().to_string();
    let status = conectar_bot(None, &state, Some(&addr))
        .await
        .expect("conexión");

    assert!(status.running && status.connected);
    assert_eq!(status.bot_name.as_deref(), Some("bot-oficial"));
    assert!(state.bot_status.lock().unwrap().connected);
}

#[tokio::test]
async fn start_bot_con_token_rechazado_no_conecta() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
            "message": "401: Unauthorized",
            "code": 0
        })))
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-malo");
    let addr = server.address().to_string();
    let err = conectar_bot(None, &state, Some(&addr))
        .await
        .expect_err("debe fallar");

    assert_eq!(err, "Invalid token");
    let status = state.bot_status.lock().unwrap();
    assert!(!status.connected && !status.running);
    assert_eq!(status.last_error.as_deref(), Some("Invalid token"));
}

#[tokio::test]
async fn lee_canales_y_roles_del_discord_falso() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(header("authorization", "Bot token-cr"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"id": "10", "type": 4, "name": "Categoría", "position": 0,
             "permission_overwrites": []},
            {"id": "11", "type": 0, "name": "general", "position": 2, "parent_id": "10",
             "permission_overwrites": [
                {"id": "555", "type": 0, "allow": "0", "deny": "1024"},
                {"id": "77", "type": 1, "allow": "2048", "deny": "0"}
             ]}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(header("authorization", "Bot token-cr"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"id": "555", "name": "@everyone", "color": 0, "hoist": false, "flags": 0,
             "position": 0, "permissions": "1024", "managed": false, "mentionable": false},
            {"id": "600", "name": "Admin", "color": 16711680, "hoist": true, "flags": 0,
             "position": 3, "permissions": "8", "managed": false, "mentionable": true}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-cr");
    let addr = server.address().to_string();

    let canales = leer_canales(&state, "555", Some(&addr))
        .await
        .expect("canales");
    assert_eq!(canales.len(), 2);
    assert_eq!(canales[0].channel_type, 4);
    assert_eq!(canales[0].parent_id, None);
    assert_eq!(canales[1].name, "general");
    assert_eq!(canales[1].position, 2);
    assert_eq!(canales[1].parent_id.as_deref(), Some("10"));
    let ow = canales[1].overwrites.as_ref().expect("overwrites");
    assert_eq!(ow.len(), 2);
    assert_eq!((ow[0].id.as_str(), ow[0].type_), ("555", 0));
    assert_eq!(ow[0].deny, "1024");
    assert_eq!((ow[1].id.as_str(), ow[1].type_), ("77", 1));
    assert_eq!(ow[1].allow, "2048");

    let roles = leer_roles(&state, "555", Some(&addr)).await.expect("roles");
    assert_eq!(roles.len(), 2);
    assert_eq!(roles[1].name, "Admin");
    assert_eq!(roles[1].color, 16711680);
    assert_eq!(roles[1].position, 3);
    assert_eq!(roles[1].permissions, "8");
    assert_eq!(roles[1].permissions_bitfield.as_deref(), Some("8"));
    assert!(roles[1].hoist && roles[1].mentionable);
}

fn miembro_json(id: u64, nick: Option<&str>) -> serde_json::Value {
    serde_json::json!({
        "user": {"id": id.to_string(), "username": format!("u{id}"),
                 "discriminator": "0", "avatar": null},
        "nick": nick,
        "roles": ["600"],
        "joined_at": "2024-01-02T03:04:05.000000+00:00",
        "deaf": false, "mute": false, "flags": 0
    })
}

#[tokio::test]
async fn lee_miembros_paginando_dos_paginas_del_discord_falso() {
    use wiremock::matchers::{query_param, query_param_is_missing};
    let server = MockServer::start().await;
    let pagina1: Vec<_> = (1..=1000).map(|i| miembro_json(i, None)).collect();
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members"))
        .and(header("authorization", "Bot token-mi"))
        .and(query_param("limit", "1000"))
        .and(query_param_is_missing("after"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pagina1))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members"))
        .and(query_param("limit", "1000"))
        .and(query_param("after", "1000"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![
            miembro_json(1001, Some("apodo")),
            miembro_json(1002, None),
        ]))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members/1001"))
        .and(header("authorization", "Bot token-mi"))
        .respond_with(ResponseTemplate::new(200).set_body_json(miembro_json(1001, Some("apodo"))))
        .expect(1)
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-mi");
    let addr = server.address().to_string();

    let miembros = leer_miembros(&state, "555", Some(&addr))
        .await
        .expect("miembros");
    assert_eq!(miembros.len(), 1002);
    assert_eq!(miembros[0].user_id, "1");
    assert_eq!(miembros[1001].user_id, "1002");
    assert_eq!(miembros[1000].nickname.as_deref(), Some("apodo"));
    assert_eq!(miembros[0].roles, vec!["600".to_string()]);

    let uno = leer_miembro(&state, "555", "1001", Some(&addr))
        .await
        .expect("miembro");
    assert_eq!(uno.username, "u1001");
    assert_eq!(uno.nickname.as_deref(), Some("apodo"));
    assert!(!uno.bot);
    assert!(uno.joined_at.is_some());
}

#[tokio::test]
async fn permisos_del_bot_con_el_discord_falso() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555"))
        .and(header("authorization", "Bot token-pe"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "555", "name": "Servidor", "owner_id": "9",
            "roles": [], "emojis": [], "features": [], "afk_timeout": 300,
            "default_message_notifications": 0, "explicit_content_filter": 0,
            "mfa_level": 0, "nsfw_level": 0, "premium_tier": 0,
            "system_channel_flags": 0, "verification_level": 0
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"id": "555", "name": "@everyone", "color": 0, "hoist": false, "flags": 0,
             "position": 0, "permissions": "1024", "managed": false, "mentionable": false},
            {"id": "600", "name": "Mod", "color": 0, "hoist": false, "flags": 0,
             "position": 1, "permissions": "268435456", "managed": false,
             "mentionable": false}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members/123456789"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "user": {"id": "123456789", "username": "bot", "discriminator": "0",
                     "avatar": null, "bot": true},
            "nick": null, "roles": ["600"],
            "joined_at": "2024-01-02T03:04:05.000000+00:00",
            "deaf": false, "mute": false, "flags": 0
        })))
        .expect(1)
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-pe");
    let addr = server.address().to_string();
    let permisos = permisos_del_bot(&state, "555", Some(&addr))
        .await
        .expect("permisos");
    assert_eq!(permisos, vec!["Ver canales", "Gestionar roles"]);
}

#[tokio::test]
async fn informacion_del_servidor_con_recuento_aproximado() {
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555"))
        .and(query_param("with_counts", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "555", "name": "Servidor", "icon": "abc123", "owner_id": "9",
            "approximate_member_count": 42, "approximate_presence_count": 7
        })))
        .expect(1)
        .mount(&server)
        .await;

    let state = estado_con_bot_activo("token-pe");
    let addr = server.address().to_string();
    let g = informacion_del_servidor(&state, "555", Some(&addr))
        .await
        .expect("guild");
    assert_eq!(g.name, "Servidor");
    assert_eq!(g.icon.as_deref(), Some("abc123"));
    assert_eq!(g.member_count, 42);
}

#[tokio::test]
async fn permisos_del_bot_sin_bot_activo_da_error() {
    let state = AppState::new();
    let err = permisos_del_bot(&state, "555", None).await.unwrap_err();
    assert_eq!(err, "No bot selected");
}

#[tokio::test]
async fn leer_canales_sin_bot_activo_da_error() {
    let state = AppState::new();
    let err = leer_canales(&state, "555", None).await.unwrap_err();
    assert_eq!(err, "No bot selected");
}

fn mensaje_json(id: &str, canal: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "channel_id": canal, "content": "hola", "timestamp": "2026-10-27T10:00:00.000000+00:00",
        "edited_timestamp": null, "tts": false, "mention_everyone": false, "mentions": [],
        "mention_roles": [], "attachments": [], "embeds": [], "pinned": false, "type": 0,
        "author": {"id": "1", "username": "bot", "discriminator": "0", "avatar": null}
    })
}

#[tokio::test]
async fn envia_mensaje_a_canal_con_el_discord_falso() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/messages"))
        .and(header("authorization", "Bot token-msg"))
        .and(wiremock::matchers::body_partial_json(
            serde_json::json!({"content": "hola"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("900", "42")))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-msg");
    let addr = server.address().to_string();
    let r = enviar_a_canal(&state, "42", "hola", Some(&addr))
        .await
        .expect("envío");
    assert!(r.contains("900"), "{r}");
}

#[tokio::test]
async fn responde_a_un_mensaje_con_message_reference() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/messages"))
        .and(wiremock::matchers::body_partial_json(serde_json::json!({
            "content": "de acuerdo",
            "message_reference": {"message_id": "555"}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("902", "42")))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-resp");
    let addr = server.address().to_string();
    let r = enviar_a_canal_resp(&state, "42", "de acuerdo", Some("555"), Some(&addr))
        .await
        .expect("respuesta");
    assert!(r.contains("902"), "{r}");
}

#[tokio::test]
async fn edita_un_mensaje_propio_y_explica_si_es_ajeno() {
    let server = MockServer::start().await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/channels/42/messages/555"))
        .and(wiremock::matchers::body_partial_json(
            serde_json::json!({"content": "corregido"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("555", "42")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/channels/42/messages/556"))
        .respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({
            "code": 50005, "message": "Cannot edit a message authored by another user"
        })))
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-edit");
    let addr = server.address().to_string();
    let r = editar_mensaje_de_canal(&state, "42", "555", "corregido", Some(&addr))
        .await
        .expect("edición");
    assert!(r.contains("555"), "{r}");
    let e = editar_mensaje_de_canal(&state, "42", "556", "x", Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("only edit its own"), "{e}");
}

fn embed_completo() -> crate::discord::EmbedMensaje {
    crate::discord::EmbedMensaje {
        titulo: Some("Reglas".into()),
        descripcion: Some("Sé amable".into()),
        color: Some("#5865F2".into()),
        pie: Some("ARGUS".into()),
        campos: Some(vec![crate::discord::CampoEmbed {
            nombre: "Uno".into(),
            valor: "Dos".into(),
            en_linea: true,
        }]),
        imagen_url: Some("https://ejemplo.test/a.png".into()),
    }
}

#[tokio::test]
async fn envia_y_edita_con_embed_con_el_json_esperado() {
    let server = MockServer::start().await;
    let esperado = serde_json::json!({"embeds": [{
        "title": "Reglas", "description": "Sé amable", "color": 5793266,
        "footer": {"text": "ARGUS"},
        "fields": [{"name": "Uno", "value": "Dos", "inline": true}],
        "image": {"url": "https://ejemplo.test/a.png"}
    }]});
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/messages"))
        .and(wiremock::matchers::body_partial_json(esperado.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("910", "42")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/channels/42/messages/910"))
        .and(wiremock::matchers::body_partial_json(esperado))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("910", "42")))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-embed");
    let addr = server.address().to_string();
    let e = embed_completo();
    let r = enviar_a_canal_embed(&state, "42", None, Some(&e), None, Some(&addr))
        .await
        .expect("envío");
    assert!(r.contains("910"), "{r}");
    editar_mensaje_con_embed(&state, "42", "910", None, Some(&e), Some(&addr))
        .await
        .expect("edición");
}

#[tokio::test]
async fn embed_valida_limites_color_y_exige_contenido_o_embed() {
    let state = estado_con_bot_activo("token-lim");
    // Sin servidor: todo debe fallar antes de enviar.
    let addr = "127.0.0.1:1".to_string();
    let envio = |c: Option<&'static str>, e: Option<crate::discord::EmbedMensaje>| {
        let (state, addr) = (&state, &addr);
        async move { enviar_a_canal_embed(state, "42", c, e.as_ref(), None, Some(addr)).await }
    };
    let base = crate::discord::EmbedMensaje::default();
    let e = envio(None, None).await.unwrap_err();
    assert!(e.contains("content or an embed"), "{e}");
    let e = envio(Some("  "), Some(base.clone())).await.unwrap_err();
    assert!(e.contains("content or an embed"), "{e}");

    let mut x = base.clone();
    x.titulo = Some("a".repeat(257));
    assert!(envio(None, Some(x)).await.unwrap_err().contains("title"));
    let mut x = base.clone();
    x.descripcion = Some("a".repeat(4097));
    assert!(envio(None, Some(x))
        .await
        .unwrap_err()
        .contains("description"));
    let campo = |n: &str, v: String| crate::discord::CampoEmbed {
        nombre: n.into(),
        valor: v,
        en_linea: false,
    };
    let mut x = base.clone();
    x.campos = Some((0..26).map(|_| campo("n", "v".into())).collect());
    assert!(envio(None, Some(x))
        .await
        .unwrap_err()
        .contains("too many fields"));
    let mut x = base.clone();
    x.campos = Some(vec![campo("n", "v".repeat(1025))]);
    assert!(envio(None, Some(x)).await.unwrap_err().contains("field 1"));
    // Total > 6000 con cada parte dentro de su límite.
    let mut x = base.clone();
    x.titulo = Some("a".repeat(256));
    x.descripcion = Some("a".repeat(4096));
    x.campos = Some(vec![
        campo("n", "v".repeat(1024)),
        campo("m", "v".repeat(1024)),
    ]);
    assert!(envio(None, Some(x)).await.unwrap_err().contains("6000"));
    let mut x = base.clone();
    x.titulo = Some("ok".into());
    x.color = Some("rojo".into());
    assert!(envio(None, Some(x)).await.unwrap_err().contains("color"));
}

#[tokio::test]
async fn crea_un_post_en_un_foro_con_titulo_y_mensaje() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/threads"))
        .and(wiremock::matchers::body_partial_json(serde_json::json!({
            "name": "Liga de ajedrez",
            "message": {"content": "Propongo un torneo"}
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json({
            let mut v = mensaje_json("903", "777");
            v["name"] = serde_json::json!("Liga de ajedrez");
            v["type"] = serde_json::json!(11);
            v["id"] = serde_json::json!("777");
            v["message"] = mensaje_json("903", "777");
            v
        }))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-foro");
    let addr = server.address().to_string();
    let r = crear_post_en_foro(
        &state,
        "42",
        "Liga de ajedrez",
        "Propongo un torneo",
        &[],
        Some(&addr),
    )
    .await
    .expect("post");
    assert!(r.contains("777"), "{r}");
    let vacio = crear_post_en_foro(&state, "42", "  ", "texto", &[], Some(&addr)).await;
    assert!(vacio.is_err());
}

#[tokio::test]
async fn reacciona_y_quita_la_reaccion_con_la_ruta_codificada() {
    let server = MockServer::start().await;
    for verbo in ["PUT", "DELETE"] {
        for ruta in [
            "/api/v10/channels/42/messages/555/reactions/%F0%9F%91%8D/@me",
            "/api/v10/channels/42/messages/555/reactions/party:123/@me",
        ] {
            Mock::given(method(verbo))
                .and(path(ruta))
                .and(header("authorization", "Bot token-react"))
                .respond_with(ResponseTemplate::new(204))
                .expect(1..)
                .mount(&server)
                .await;
        }
    }
    let state = estado_con_bot_activo("token-react");
    let addr = server.address().to_string();
    for emoji in ["👍", "party:123", "<:party:123>"] {
        let r = reaccionar_a_mensaje(&state, None, "42", "555", emoji, true, Some(&addr))
            .await
            .expect("reacción");
        assert!(r.contains("555"), "{r}");
    }
    for emoji in ["👍", "party:123", "<:party:123>"] {
        reaccionar_a_mensaje(&state, None, "42", "555", emoji, false, Some(&addr))
            .await
            .expect("quitar");
    }
}

#[tokio::test]
async fn emoji_invalido_no_llama_a_discord() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(204))
        .expect(0)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-react");
    let addr = server.address().to_string();
    for malo in [
        "",
        "  ",
        "hola",
        "a:b",
        "x:0",
        "party:12:3",
        ":123",
        "👍 👍",
        "1",
    ] {
        let e = reaccionar_a_mensaje(&state, Some("555"), "42", "555", malo, true, Some(&addr))
            .await
            .unwrap_err();
        assert!(e.starts_with("Invalid emoji"), "{malo}: {e}");
    }
    assert!(crate::discord::validar_emoji("1\u{FE0F}\u{20E3}").is_ok());
    assert!(crate::discord::validar_emoji("👨\u{200D}👩\u{200D}👧").is_ok());
}

#[tokio::test]
async fn emoji_desconocido_10014_se_traduce() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(404).set_body_json(serde_json::json!({
            "code": 10014, "message": "Unknown Emoji"
        })))
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-react");
    let addr = server.address().to_string();
    let e = reaccionar_a_mensaje(&state, None, "42", "555", "gone:999", true, Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("Unknown emoji"), "{e}");
    assert_eq!(
        crate::i18n::tr("es", &e),
        "Emoji desconocido: no existe o el bot no puede usarlo"
    );
}

#[tokio::test]
async fn reaccionar_avisa_si_falta_anadir_reacciones() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({
            "code": 50013, "message": "Missing Permissions"
        })))
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-react");
    let addr = server.address().to_string();
    let e = reaccionar_a_mensaje(&state, None, "42", "555", "👍", true, Some(&addr))
        .await
        .unwrap_err();
    assert_eq!(e, "The bot is missing the permission «Añadir reacciones»");
}

#[tokio::test]
async fn envia_dm_abriendo_el_canal_privado() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/users/@me/channels"))
        .and(wiremock::matchers::body_partial_json(
            serde_json::json!({"recipient_id": "77"}),
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"id": "4242", "type": 1})),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/4242/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_json("901", "4242")))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-dm");
    let addr = server.address().to_string();
    let r = enviar_dm(&state, "77", "hola", Some(&addr))
        .await
        .expect("dm");
    assert!(r.contains("901"), "{r}");
}

#[tokio::test]
async fn mensaje_demasiado_largo_no_llama_a_discord() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-largo");
    let addr = server.address().to_string();
    let largo = "a".repeat(2001);
    let e1 = enviar_a_canal(&state, "42", &largo, Some(&addr))
        .await
        .unwrap_err();
    assert!(e1.contains("too long"), "{e1}");
    let e2 = enviar_dm(&state, "77", &largo, Some(&addr))
        .await
        .unwrap_err();
    assert!(e2.contains("too long"), "{e2}");
    let e3 = enviar_a_canal(&state, "42", "  ", Some(&addr))
        .await
        .unwrap_err();
    assert!(e3.contains("empty"), "{e3}");
    // 2000 caracteres exactos sí pasan la validación.
    assert!(crate::discord::validar_contenido(&"ñ".repeat(2000)).is_ok());
}

#[tokio::test]
async fn anade_y_quita_rol_con_el_discord_falso() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/guilds/555/members/1001/roles/7"))
        .and(header("authorization", "Bot token-rol"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v10/guilds/555/members/1001/roles/7"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-rol");
    let addr = server.address().to_string();
    let r = cambiar_rol(&state, "555", "1001", "7", true, Some(&addr))
        .await
        .expect("añadir");
    assert!(r.contains("added"), "{r}");
    let r = cambiar_rol(&state, "555", "1001", "7", false, Some(&addr))
        .await
        .expect("quitar");
    assert!(r.contains("removed"), "{r}");
}

#[tokio::test]
async fn rol_sin_permiso_o_id_invalido_da_error_en_espanol() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(serde_json::json!({"code":50013,"message":"Missing Permissions"})),
        )
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-rol403");
    let addr = server.address().to_string();
    let e = cambiar_rol(&state, "555", "1001", "7", true, Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("missing a permission"), "{e}");
    let e = cambiar_rol(&state, "555", "abc", "7", true, Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("Invalid"), "{e}");
}

#[tokio::test]
async fn timeout_mayor_de_28_dias_no_llama_a_discord() {
    let server = MockServer::start().await;
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-to2");
    let addr = server.address().to_string();
    let e = silenciar_miembro(&state, "555", "1001", 28 * 24 * 60 + 1, None, Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("28 days"), "{e}");
}

#[tokio::test]
async fn enviar_sin_permiso_da_error_en_espanol() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/messages"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(serde_json::json!({"code":50013,"message":"Missing Permissions"})),
        )
        .mount(&server)
        .await;
    let state = estado_con_bot_activo("token-403");
    let addr = server.address().to_string();
    let e = enviar_a_canal(&state, "42", "hola", Some(&addr))
        .await
        .unwrap_err();
    assert!(e.contains("missing a permission"), "{e}");
}

/// Mismo error, mismo Discord falso: inglés por defecto y español con `ui_language = "es"`.
#[tokio::test]
async fn los_errores_salen_en_el_idioma_de_la_config() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/users/@me"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(serde_json::json!({"message": "401: Unauthorized", "code": 0})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/42/messages"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(
                serde_json::json!({"code": 50013, "message": "Missing Permissions"}),
            ),
        )
        .mount(&server)
        .await;
    let addr = server.address().to_string();
    let state = estado_con_bot_activo("token-malo");
    let pool = pool_en_memoria().await;

    let token = registrar_bot(&pool, "token-malo", Some(&addr))
        .await
        .unwrap_err();
    let permiso = enviar_a_canal(&state, "42", "hola", Some(&addr))
        .await
        .unwrap_err();

    // Por defecto (config sin tocar): inglés.
    assert_eq!(state.config.lock().unwrap().ui_language, "en");
    let en = |r: Result<(), String>| crate::i18n::localizar_error(&state, r).unwrap_err();
    assert_eq!(en(Err(token.clone())), "Invalid token");
    assert_eq!(en(Err(permiso.clone())), permiso);

    state.config.lock().unwrap().ui_language = "es".to_string();
    let es = |r: Result<(), String>| crate::i18n::localizar_error(&state, r).unwrap_err();
    assert_eq!(es(Err(token)), "Token inválido");
    assert_ne!(es(Err(permiso.clone())), permiso);
    assert!(es(Err(permiso)).starts_with("Al bot le falta"));

    // Los mensajes de éxito y el estado del bot también.
    let ok = crate::i18n::localizar_texto(&state, Ok("Channel 7 deleted".into()));
    assert_eq!(ok.unwrap(), "Canal 7 borrado");
    let estado = BotStatus {
        last_error: Some("Invalid token".into()),
        ..BotStatus::default()
    };
    let estado = crate::i18n::localizar_estado(&state, Ok(estado)).unwrap();
    assert_eq!(estado.last_error.as_deref(), Some("Token inválido"));
    state.config.lock().unwrap().ui_language = "en".to_string();
    let sin_catalogo = crate::i18n::localizar_texto(&state, Ok("Brand new text".into()));
    assert_eq!(sin_catalogo.unwrap(), "Brand new text");
}
