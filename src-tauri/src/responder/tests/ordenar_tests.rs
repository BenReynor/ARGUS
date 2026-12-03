use super::*;
use serde_json::{json, Value};
use twilight_model::application::interaction::Interaction;
use wiremock::matchers::path_regex;

fn interaccion(id: u64, autor: u64, tipo: u8, datos: Value) -> Interaction {
    serde_json::from_value(json!({
        "id": id.to_string(),
        "token": format!("interaccion-falsa-{id}"),
        "application_id": "900",
        "guild_id": "555",
        "channel_id": "10",
        "type": tipo,
        "member": {
            "user": {"id": autor.to_string(), "username": "test", "discriminator": "0"},
            "roles": [], "flags": 0, "deaf": false, "mute": false,
            "joined_at": "2024-01-02T03:04:05.000000+00:00"
        },
        "data": datos
    }))
    .unwrap()
}

fn orden(id: u64, autor: u64, texto: &str) -> Interaction {
    interaccion(
        id,
        autor,
        2,
        json!({
            "id": "601", "name": "ordenar", "type": 1,
            "options": [{"name": "texto", "type": 3, "value": texto}]
        }),
    )
}

fn clic(id: u64, autor: u64, boton: &Value) -> Interaction {
    interaccion(
        id,
        autor,
        3,
        json!({
            "custom_id": boton["custom_id"], "component_type": 2
        }),
    )
}

async fn discord_interacciones() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path_regex(
            r"^/api/v10/interactions/\d+/interaccion-falsa-\d+/callback$",
        ))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"^/api/v10/webhooks/900/interaccion-falsa-\d+$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    server
}

async fn guardar_ajustes(c: &Conversador, ajustes: &GuildSettings) {
    crate::db::save_guild_settings(c.pool.as_ref().unwrap(), &BOT.to_string(), "555", ajustes)
        .await
        .unwrap();
}

async fn enviar(c: &Conversador, i: &Interaction) {
    c.atender_ordenar(i, "Guild de prueba".into())
        .await
        .unwrap();
}

async fn respuestas_privadas(server: &MockServer, id: u64) -> Vec<Value> {
    let peticiones = server.received_requests().await.unwrap();
    let callback = format!("/api/v10/interactions/{id}/interaccion-falsa-{id}/callback");
    let seguimiento = format!("/api/v10/webhooks/900/interaccion-falsa-{id}");
    let mut i = peticiones
        .iter()
        .filter(|r| r.url.path() == callback || r.url.path() == seguimiento);
    let primera = i.next().expect("acuse");
    assert_eq!(primera.url.path(), callback);
    let body: Value = serde_json::from_slice(&primera.body).unwrap();
    assert_eq!(body["type"], 5);
    assert_eq!(body["data"]["flags"], 64);
    let respuestas: Vec<Value> = i
        .map(|r| {
            assert_eq!(r.url.path(), seguimiento);
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            assert_eq!(body["flags"], 64);
            body
        })
        .collect();
    assert!(!respuestas.is_empty());
    respuestas
}

async fn escrituras_guild(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| {
            r.method.as_str() != "GET"
                && (r.url.path().starts_with("/api/v10/guilds/")
                    || r.url.path().starts_with("/api/v10/channels/"))
        })
        .count()
}

#[tokio::test]
async fn registra_ordenar_con_texto_obligatorio_en_el_servidor() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v10/applications/900/guilds/555/commands"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    let cliente = build_client("token-falso", Some(&server.address().to_string()));
    ordenar::registrar(&cliente, Id::new(900), Id::new(555))
        .await
        .unwrap();
    let peticiones = server.received_requests().await.unwrap();
    let comando: Value = serde_json::from_slice(&peticiones[0].body).unwrap();
    assert_eq!(comando["name"], "ordenar");
    assert_eq!(comando["type"], 1);
    let opciones = comando["options"].as_array().unwrap();
    assert_eq!(opciones.len(), 1);
    assert_eq!(opciones[0]["name"], "texto");
    assert_eq!(opciones[0]["type"], 3);
    assert_eq!(opciones[0]["required"], true);
}

#[tokio::test]
async fn ordenar_deniega_autor_fuera_de_lista_o_interruptor_apagado() {
    let server = discord_interacciones().await;
    let (mut c, _) = conversador(
        &server,
        agente_falso("slash-denegado", "exit 1"),
        LIMITE_AGENTE,
    )
    .await;
    c.buscar_agente = Arc::new(|_| panic!("una orden denegada no usa el agente"));
    let aplicadas = aplicador_falso(&mut c);
    for (id, autor, ejecutar) in [(710, 2, true), (711, 1, false)] {
        let mut ajustes = ajustes_ordenes(true);
        ajustes.chat_ordenes = ejecutar;
        guardar_ajustes(&c, &ajustes).await;
        enviar(&c, &orden(id, autor, "crea un canal")).await;
        let respuestas = respuestas_privadas(&server, id).await;
        assert_eq!(
            respuestas[0]["content"],
            "You are not allowed to give orders from Discord"
        );
        assert!(aplicadas.lock().unwrap().is_empty());
        assert_eq!(escrituras_guild(&server).await, 0);
    }
}

#[tokio::test]
async fn ordenar_confirmacion_aplica_una_vez_y_devuelve_la_verificacion_real() {
    let server = discord_interacciones().await;
    mock_discord(&server).await;
    let (mut c, _) = conversador(
        &server,
        agente_con_orden("slash-confirmar", &propuesta_canal("crear_canal")),
        LIMITE_AGENTE,
    )
    .await;
    guardar_ajustes(&c, &ajustes_ordenes(false)).await;
    let miembro_bot = json!({
        "user":{"id":"900","username":"bot","discriminator":"0","avatar":null,"bot":true},
        "roles":[], "joined_at":"2024-01-02T03:04:05.000000+00:00",
        "deaf":false, "mute":false, "flags":0
    });
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members/900"))
        .respond_with(ResponseTemplate::new(200).set_body_json(miembro_bot))
        .mount(&server)
        .await;
    let canal = json!({"id":"811","type":0,"guild_id":"555","name":"nuevo","position":1});
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(canal.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/channels/811"))
        .respond_with(ResponseTemplate::new(200).set_body_json(canal))
        .expect(1)
        .mount(&server)
        .await;
    let config = crate::state::Config {
        active_bot_id: Some(BOT.to_string()),
        active_guild_id: Some("555".into()),
        bots: vec![crate::db::BotConfig {
            id: BOT.to_string(),
            name: "test".into(),
            token_ciphertext: crate::crypto::encrypt(&c.token).unwrap(),
            avatar: None,
            application_id: None,
            allowed_guilds: vec![],
            created_at: String::new(),
            updated_at: String::new(),
        }],
        ..Default::default()
    };
    let mcp = Arc::new(crate::mcp::ArgusMcp::con_contexto(
        c.pool.clone().unwrap(),
        c.base_url.clone(),
        config,
    ));
    c.ordenes.aplicar = Arc::new(move |p, cancelar, _| {
        let mcp = mcp.clone();
        Box::pin(async move {
            mcp.ejecutar_propuesta_con(&p, &cancelar, &mut |_, _| {})
                .await
        })
    });

    enviar(&c, &orden(710, 1, "Crea un canal llamado nuevo")).await;
    assert_eq!(escrituras_guild(&server).await, 0);
    let respuestas = respuestas_privadas(&server, 710).await;
    let vista = &respuestas[0];
    let contenido = vista["content"].as_str().unwrap();
    assert!(contenido.contains("Destination: Guild de prueba (555)"));
    assert!(contenido.contains("crear_canal") && contenido.contains("nuevo"));
    let botones = vista["components"][0]["components"].as_array().unwrap();
    assert_eq!(botones[0]["label"], "Confirm");
    assert_eq!(botones[1]["label"], "Cancel");

    let primero = clic(711, 1, &botones[0]);
    enviar(&c, &primero).await;
    assert_eq!(
        respuestas_privadas(&server, 711).await[0]["content"],
        "Verified changes: 1"
    );
    assert_eq!(escrituras_guild(&server).await, 1);
    enviar(&c, &clic(712, 1, &botones[0])).await;
    assert_eq!(
        respuestas_privadas(&server, 712).await[0]["content"],
        "This proposal is no longer pending"
    );
    assert_eq!(escrituras_guild(&server).await, 1);
}

#[tokio::test]
async fn ordenar_envia_la_respuesta_del_constructor_sin_botones() {
    let server = discord_interacciones().await;
    let agente = agente_con_orden(
        "slash-texto",
        r#"printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"There are two categories."}]}}'"#,
    );
    let entrada_agente = agente.with_file_name("stdin.txt");
    let (c, _) = conversador(&server, agente, LIMITE_AGENTE).await;
    guardar_ajustes(&c, &ajustes_ordenes(true)).await;
    enviar(&c, &orden(710, 1, "¿Qué categorías hay?")).await;
    let respuesta = &respuestas_privadas(&server, 710).await[0];
    assert_eq!(respuesta["content"], "There are two categories.");
    assert!(respuesta["components"].is_null());
    let prompt = std::fs::read_to_string(entrada_agente).unwrap();
    assert!(prompt.contains("Original message of the authorized author"));
    assert!(prompt.contains("¿Qué categorías hay?"));
    assert_eq!(escrituras_guild(&server).await, 0);
}

#[tokio::test]
async fn ordenar_confirmar_relee_permisos_y_cancelar_descarta_sin_escribir() {
    let server = discord_interacciones().await;
    mock_discord(&server).await;
    let (mut c, _) = conversador(
        &server,
        agente_con_orden("slash-permisos", &propuesta_canal("crear_canal")),
        LIMITE_AGENTE,
    )
    .await;
    let aplicadas = aplicador_falso(&mut c);
    let mut ajustes = ajustes_ordenes(true);
    ajustes.chat_ordenes_usuarios.push("2".into());
    guardar_ajustes(&c, &ajustes).await;

    enviar(&c, &orden(710, 1, "Crea un canal llamado nuevo")).await;
    let vista = respuestas_privadas(&server, 710).await;
    let botones = &vista[0]["components"][0]["components"];
    enviar(&c, &clic(711, 2, &botones[0])).await;
    assert_eq!(
        respuestas_privadas(&server, 711).await[0]["content"],
        "You are not allowed to give orders from Discord"
    );

    // El autor pierde permisos efectivos mientras la propuesta espera aprobación.
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"owner_id":"9"})))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id":"555","name":"everyone","color":0,"hoist":false,"flags":0,
             "position":0,"permissions":"0","managed":false,"mentionable":false}
        ])))
        .with_priority(1)
        .mount(&server)
        .await;
    enviar(&c, &clic(712, 1, &botones[0])).await;
    let respuesta = respuestas_privadas(&server, 712).await;
    assert!(
        respuesta[0]["content"]
            .as_str()
            .unwrap()
            .contains("Manage Channels"),
        "{respuesta:?}"
    );

    enviar(&c, &orden(720, 1, "Crea un canal llamado nuevo")).await;
    let vista = respuestas_privadas(&server, 720).await;
    let botones = &vista[0]["components"][0]["components"];
    enviar(&c, &clic(721, 1, &botones[1])).await;
    assert_eq!(
        respuestas_privadas(&server, 721).await[0]["content"],
        "Proposal discarded"
    );
    enviar(&c, &clic(722, 1, &botones[0])).await;
    assert_eq!(
        respuestas_privadas(&server, 722).await[0]["content"],
        "This proposal is no longer pending"
    );
    assert!(aplicadas.lock().unwrap().is_empty());
    assert_eq!(escrituras_guild(&server).await, 0);
}

#[tokio::test]
async fn ordenar_rechaza_cambio_de_servidor_sin_gestionar_servidor() {
    let server = discord_interacciones().await;
    mock_discord(&server).await;
    let propuesta = json!({"resumen":"Rename", "acciones":[{
        "herramienta":"editar_servidor", "args":{"nombre":"Nuevo nombre"},
        "descripcion":"Rename server"
    }]});
    let evento = json!({"type":"assistant", "message":{"content":[{
        "type":"text", "text":format!("```json\n{propuesta}\n```")
    }]}});
    let constructor = format!("cat <<'EOF'\n{evento}\nEOF");
    let (mut c, _) = conversador(
        &server,
        agente_con_orden("slash-guild", &constructor),
        LIMITE_AGENTE,
    )
    .await;
    let aplicadas = aplicador_falso(&mut c);
    guardar_ajustes(&c, &ajustes_ordenes(true)).await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"owner_id":"9"})))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id":"555","name":"everyone","color":0,"hoist":false,"flags":0,
            "position":0,"permissions":"3072","managed":false,"mentionable":false
        }])))
        .with_priority(1)
        .mount(&server)
        .await;
    enviar(&c, &orden(730, 1, "Cambia el nombre del servidor")).await;
    let vista = respuestas_privadas(&server, 730).await;
    let boton = &vista[0]["components"][0]["components"][0];
    enviar(&c, &clic(731, 1, boton)).await;
    let respuesta = respuestas_privadas(&server, 731).await;
    assert!(
        respuesta[0]["content"]
            .as_str()
            .unwrap()
            .contains("Manage Server"),
        "{respuesta:?}"
    );
    assert!(aplicadas.lock().unwrap().is_empty());
    assert_eq!(escrituras_guild(&server).await, 0);
}

async fn mock_rango_miembro(server: &MockServer, usuario: u64, rol: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v10/guilds/555/members/{usuario}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "user":{"id":usuario.to_string(),"username":"fixture","discriminator":"0"},
            "roles":[rol],"joined_at":"2024-01-02T03:04:05.000000+00:00",
            "deaf":false,"mute":false,"flags":0
        })))
        .with_priority(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn ordenar_confirma_solo_cambios_por_debajo_del_rol_del_autor() {
    for (caso, herramienta, args, esperado) in [
        (
            "rol-superior",
            "editar_rol",
            json!({"role_id":"Superior","nombre":"Nuevo"}),
            "target role is equal to or above",
        ),
        (
            "rol-igual",
            "borrar_rol",
            json!({"role_id":"700"}),
            "target role is equal to or above",
        ),
        (
            "reordenar",
            "ordenar_roles",
            json!({"posiciones":[{"id":"701","posicion":5}]}),
            "target role is equal to or above",
        ),
        (
            "permiso",
            "permiso_canal",
            json!({"channel_id":"10","target_id":"699","tipo":"role","permitir":["ViewChannel"]}),
            "target role is equal to or above",
        ),
        (
            "asignar",
            "dar_rol",
            json!({"role_id":"699","user_id":"2"}),
            "target role is equal to or above",
        ),
        (
            "expulsar",
            "expulsar",
            json!({"user_id":"2"}),
            "target member is equal to or above",
        ),
        (
            "rol-inferior",
            "editar_rol",
            json!({"role_id":"Inferior","nombre":"Nuevo"}),
            "Verified changes: 2",
        ),
    ] {
        let server = discord_interacciones().await;
        mock_discord(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"owner_id":"9"})))
            .with_priority(1)
            .mount(&server)
            .await;
        // A igualdad de posición, el ID más antiguo gana. El rol del autor es Administrador.
        let roles = [
            ("555", "everyone", 0, "0"),
            ("699", "Superior", 5, "0"),
            ("700", "Autor", 5, "8"),
            ("701", "Inferior", 5, "0"),
        ]
        .map(|(id, name, position, permissions)| {
            json!({
                "id":id, "name":name, "position":position, "permissions":permissions,
                "color":0, "hoist":false, "flags":0, "managed":false, "mentionable":false
            })
        });
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555/roles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!(roles)))
            .with_priority(1)
            .mount(&server)
            .await;
        mock_rango_miembro(&server, 1, "700").await;
        let propuesta = json!({"resumen":"Cambios", "acciones":[
            {"herramienta":"crear_canal", "args":{"nombre":"nuevo"}, "descripcion":"Crear canal"},
            {"herramienta":herramienta, "args":args, "descripcion":"Segundo cambio"}
        ]});
        let evento = json!({"type":"assistant", "message":{"content":[{
            "type":"text", "text":format!("```json\n{propuesta}\n```")
        }]}});
        let constructor = format!("cat <<'EOF'\n{evento}\nEOF");
        let (mut c, _) = conversador(
            &server,
            agente_con_orden(&format!("slash-jerarquia-{caso}"), &constructor),
            LIMITE_AGENTE,
        )
        .await;
        c.ordenes.nombres = Arc::new(|_| {
            let mut nombres = crate::propuesta::Nombres::default();
            nombres.registrar_rol("Superior", "699");
            nombres.registrar_rol("Inferior", "701");
            nombres
        });
        let aplicadas = aplicador_falso(&mut c);
        let mut ajustes = ajustes_ordenes(true);
        ajustes.ordenes_permitidas.expulsar = true;
        ajustes.ordenes_permitidas.borrar_canales_roles = true;
        guardar_ajustes(&c, &ajustes).await;

        enviar(&c, &orden(740, 1, "Aplica los dos cambios")).await;
        let vista = respuestas_privadas(&server, 740).await;
        let boton = &vista[0]["components"][0]["components"][0];
        assert_eq!(boton["label"], "Confirm", "{caso}: {vista:?}");
        assert!(aplicadas.lock().unwrap().is_empty());
        // Discord devuelve el rango vigente al confirmar, incluso si cambió desde la vista previa.
        mock_rango_miembro(&server, 2, "699").await;
        enviar(&c, &clic(741, 1, boton)).await;
        let respuesta = respuestas_privadas(&server, 741).await;
        assert!(
            respuesta[0]["content"].as_str().unwrap().contains(esperado),
            "{caso}: {respuesta:?}"
        );
        assert_eq!(
            aplicadas.lock().unwrap().len(),
            usize::from(caso == "rol-inferior")
        );
        assert_eq!(escrituras_guild(&server).await, 0);
    }
}

/// Todas las herramientas que una propuesta de Discord puede contener.
fn herramientas_de_propuestas() -> Vec<&'static str> {
    let todo = crate::db::PermisosOrdenes {
        estructura: true,
        borrar_canales_roles: true,
        silenciar: true,
        expulsar: true,
        banear: true,
        borrar_mensajes: true,
        avisos: true,
    };
    crate::mcp::HERRAMIENTAS_ESCRITURA
        .iter()
        .copied()
        .filter(|h| {
            Propuesta {
                resumen: String::new(),
                acciones: vec![crate::propuesta::Accion {
                    herramienta: h.to_string(),
                    args: json!({}),
                    descripcion: String::new(),
                }],
            }
            .validar_desde_discord(&todo)
            .is_ok()
        })
        .collect()
}

/// Argumentos mínimos de cada herramienta: todo lo que tiene canal apunta al
/// canal 10 (directamente o por su webhook, invitación, evento o post).
fn args_de_prueba(h: &str) -> Value {
    match h {
        "crear_canal" => json!({"nombre":"nuevo", "parent":"20"}),
        "ordenar_canales" => json!({"posiciones":[{"id":"10","posicion":1}]}),
        "borrar_webhook" => json!({"webhook_id":"70"}),
        "borrar_invitacion" => json!({"codigo":"abc"}),
        "etiquetar_post" => json!({"post_id":"80", "etiquetas":["a"]}),
        "crear_evento" => {
            json!({"nombre":"Evento", "inicio":"2030-01-01T00:00:00Z", "canal_id":"10"})
        }
        "editar_evento" | "cancelar_evento" => json!({"evento_id":"90"}),
        "avisar" => json!({"user_id":"2", "motivo":"spam"}),
        "enviar_dm" => json!({"user_id":"2", "contenido":"hola"}),
        "permiso_canal" | "quitar_permiso_canal" => {
            json!({"channel_id":"10", "target_id":"2", "tipo":"miembro"})
        }
        "crear_rol" => json!({"nombre":"Nuevo"}),
        "editar_rol" | "borrar_rol" => json!({"role_id":"701"}),
        "ordenar_roles" => json!({"posiciones":[{"id":"701","posicion":1}]}),
        "dar_rol" | "quitar_rol" => json!({"role_id":"701", "user_id":"2"}),
        "cambiar_apodo" | "silenciar" | "expulsar" | "banear" | "desbanear" => {
            json!({"user_id":"2"})
        }
        "editar_servidor" => json!({"nombre":"Otro"}),
        "aplicar_restauracion" => json!({"snapshot_id":"1"}),
        _ => json!({"channel_id":"10", "message_id":"500", "contenido":"hola"}),
    }
}

async fn discord_con_objetos_de_canal() -> MockServer {
    let server = MockServer::start().await;
    for (ruta, cuerpo) in [
        (
            "/api/v10/guilds/555/webhooks",
            json!([{"id":"70","type":1,"name":"w","channel_id":"10"}]),
        ),
        (
            "/api/v10/guilds/555/invites",
            json!([{"code":"abc","channel":{"id":"10","name":"general"},
                    "uses":0,"max_uses":0,"max_age":0}]),
        ),
        (
            "/api/v10/guilds/555/scheduled-events",
            json!([{"id":"90","name":"Evento","channel_id":"10","entity_type":2,
                    "status":1,"scheduled_start_time":"2030-01-01T00:00:00Z"}]),
        ),
        (
            "/api/v10/channels/80",
            json!({"id":"80","type":11,"guild_id":"555","parent_id":"10"}),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(ruta))
            .respond_with(ResponseTemplate::new(200).set_body_json(cuerpo))
            .mount(&server)
            .await;
    }
    server
}

fn canales_de_prueba(deny: u64) -> Vec<crate::state::Channel> {
    let overwrites = vec![crate::state::Overwrite {
        id: "555".into(),
        type_: 0,
        allow: "0".into(),
        deny: deny.to_string(),
    }];
    [("10", 0, "general"), ("20", 4, "grupo")]
        .map(|(id, tipo, nombre)| crate::state::Channel {
            id: id.into(),
            name: nombre.into(),
            channel_type: tipo,
            parent_id: None,
            position: 0,
            overwrites: Some(overwrites.clone()),
            permissions_bitfield: None,
            topic: None,
        })
        .to_vec()
}

fn rol_everyone(bits: u64) -> Vec<crate::state::Role> {
    let rol = |id: &str, nombre: &str, posicion: i32, bits: u64| {
        serde_json::from_value(json!({
            "id":id, "name":nombre, "color":0, "position":posicion,
            "permissions":bits.to_string(), "permissions_bitfield":null,
            "member_count":0, "mentionable":false, "hoist":false
        }))
        .unwrap()
    };
    vec![
        rol("555", "@everyone", 0, bits),
        rol("701", "Inferior", 1, 0),
    ]
}

#[tokio::test]
async fn cada_herramienta_de_las_propuestas_exige_su_permiso_en_su_ambito() {
    use permisos_autor::{requisitos_orden, Ambito};
    let herramientas = herramientas_de_propuestas();
    assert!(herramientas.contains(&"borrar_webhook") && herramientas.contains(&"editar_servidor"));
    let server = discord_con_objetos_de_canal().await;
    let (c, _) = conversador(
        &server,
        agente_falso("permisos-tabla", "exit 1"),
        LIMITE_AGENTE,
    )
    .await;
    let e = entrada(1, true);
    let miembro: crate::state::Member = serde_json::from_value(json!({
        "user_id":"1", "username":"autor", "nickname":null, "roles":[], "bot":false,
        "joined_at":null, "avatar":null, "flags":null
    }))
    .unwrap();
    // Todos los permisos conocidos salvo Administrador (que lo concede todo).
    let todos: u64 = ((1u64 << 47) - 1) & !(1 << 3);
    let comprobar = |propuesta: Propuesta, bits: u64, deny_canal: u64| {
        let roles = rol_everyone(bits);
        let canales = canales_de_prueba(deny_canal);
        let (c, e, miembro) = (&c, &e, &miembro);
        async move {
            c.comprobar_permisos_acciones(e, &propuesta, "en", Some("9"), &roles, miembro, &canales)
                .await
        }
    };
    for h in herramientas {
        let (requisitos, ambito) =
            requisitos_orden(h).unwrap_or_else(|| panic!("«{h}» no está en la tabla"));
        assert!(!requisitos.is_empty(), "«{h}» no exige ningún permiso");
        let propuesta = Propuesta {
            resumen: String::new(),
            acciones: vec![crate::propuesta::Accion {
                herramienta: h.into(),
                args: args_de_prueba(h),
                descripcion: String::new(),
            }],
        };
        let resultado = comprobar(propuesta.clone(), todos, 0).await;
        assert!(
            resultado.is_ok(),
            "«{h}» con todos los permisos: {resultado:?}"
        );
        for (bit, nombre) in requisitos {
            // Sin el permiso en el servidor: siempre se rechaza.
            let motivo = comprobar(propuesta.clone(), todos & !(1 << bit), 0)
                .await
                .expect_err(&format!("«{h}» sin «{nombre}» en el servidor"));
            assert!(motivo.contains(nombre), "«{h}»: {motivo}");
            // Con el permiso en el servidor pero denegado en el canal de la acción.
            let resultado = comprobar(propuesta.clone(), todos, 1 << bit).await;
            if ambito == Ambito::Servidor {
                assert!(resultado.is_ok(), "«{h}» es del servidor: {resultado:?}");
            } else {
                let motivo = resultado.expect_err(&format!("«{h}» sin «{nombre}» en el canal"));
                assert!(
                    motivo.contains(nombre) && motivo.contains('#'),
                    "«{h}»: {motivo}"
                );
            }
        }
    }
    // Una herramienta fuera de la tabla nunca se da por permitida.
    assert!(requisitos_orden("herramienta_nueva").is_none());
    let desconocida = Propuesta {
        resumen: String::new(),
        acciones: vec![crate::propuesta::Accion {
            herramienta: "herramienta_nueva".into(),
            args: json!({"channel_id":"10"}),
            descripcion: String::new(),
        }],
    };
    let motivo = comprobar(desconocida, todos, 0).await.unwrap_err();
    assert!(motivo.contains("herramienta_nueva"), "{motivo}");
}

#[tokio::test]
async fn ordenar_borrar_webhook_respeta_los_overwrites_del_canal_del_webhook() {
    // @everyone: Ver canal + Enviar mensajes + Gestionar webhooks en el servidor.
    const GLOBAL: u64 = (1 << 10) | (1 << 11) | (1 << 29);
    for denegado in [true, false] {
        let server = discord_interacciones().await;
        mock_discord(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"owner_id":"9"})))
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555/roles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "id":"555","name":"everyone","color":0,"hoist":false,"flags":0,
                "position":0,"permissions":GLOBAL.to_string(),"managed":false,"mentionable":false
            }])))
            .with_priority(1)
            .mount(&server)
            .await;
        let deny = if denegado { 1u64 << 29 } else { 0 };
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555/channels"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id":"10","type":0,"name":"general","position":0,"permission_overwrites":[]},
                {"id":"12","type":0,"name":"integraciones","position":1,"permission_overwrites":[
                    {"id":"555","type":0,"allow":"0","deny":deny.to_string()}
                ]}
            ])))
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v10/guilds/555/webhooks"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id":"77","type":1,"name":"w","channel_id":"12"}
            ])))
            .mount(&server)
            .await;
        let propuesta = json!({"resumen":"Webhook", "acciones":[{
            "herramienta":"borrar_webhook", "args":{"webhook_id":"77"},
            "descripcion":"Delete webhook"
        }]});
        let evento = json!({"type":"assistant", "message":{"content":[{
            "type":"text", "text":format!("```json\n{propuesta}\n```")
        }]}});
        let constructor = format!("cat <<'EOF'\n{evento}\nEOF");
        let (mut c, _) = conversador(
            &server,
            agente_con_orden(&format!("slash-webhook-{denegado}"), &constructor),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        guardar_ajustes(&c, &ajustes_ordenes(true)).await;

        enviar(&c, &orden(750, 1, "Borra el webhook w")).await;
        let vista = respuestas_privadas(&server, 750).await;
        let boton = &vista[0]["components"][0]["components"][0];
        assert_eq!(boton["label"], "Confirm", "{vista:?}");
        enviar(&c, &clic(751, 1, boton)).await;
        let respuesta = respuestas_privadas(&server, 751).await;
        let texto = respuesta[0]["content"].as_str().unwrap();
        if denegado {
            assert!(
                texto.contains("Manage Webhooks") && texto.contains("#integraciones"),
                "{texto}"
            );
            assert!(aplicadas.lock().unwrap().is_empty());
        } else {
            assert_eq!(aplicadas.lock().unwrap().len(), 1, "{texto}");
        }
        assert!(!server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.method.as_str() == "DELETE" && r.url.path() == "/api/v10/webhooks/77"));
    }
}
