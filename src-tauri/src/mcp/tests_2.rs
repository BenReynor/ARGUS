#[tokio::test]
async fn avisar_guarda_cuenta_y_envia_dm_con_el_numero() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    aceptar(
        &s,
        "POST",
        "/api/v10/users/@me/channels",
        200,
        Some(json!({"id": "4242", "type": 1})),
        2,
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/4242/messages"))
        .and(wiremock::matchers::body_string_contains(
            "Warnings so far: 2",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_discord("902", "4242")))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(
        &s,
        "POST",
        "/api/v10/channels/4242/messages",
        200,
        Some(mensaje_discord("901", "4242")),
        1,
    )
    .await;
    let r = v(mcp
        .avisar_json(&avisar_a("1001", "spam", None))
        .await
        .unwrap());
    assert_eq!(r["total_avisos"], 1);
    assert_eq!(r["dm"]["enviado"], true);
    let mut p = avisar_a("1001", "insultos", None);
    p.mensaje_id = Some("301".into());
    let r = v(mcp.avisar_json(&p).await.unwrap());
    assert_eq!(r["total_avisos"], 2);
    assert_eq!(r["aviso"]["mensaje_id"], "301");
    assert_eq!(r["aviso"]["autor"], "123456789");
    assert_eq!(
        crate::db::contar_avisos(&mcp.pool, "555", "1001")
            .await
            .unwrap(),
        2
    );
    assert!(mcp
        .avisar_json(&avisar_a("1001", "  ", None))
        .await
        .is_err());
}

#[tokio::test]
async fn avisar_con_dm_fallido_guarda_el_aviso_y_lo_informa() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    aceptar(&s, "POST", "/api/v10/users/@me/channels", 403, None, 1).await;
    let r = v(mcp
        .avisar_json(&avisar_a("1002", "spam", Some(true)))
        .await
        .unwrap());
    assert_eq!(r["total_avisos"], 1);
    assert_eq!(r["dm"]["enviado"], false);
    assert!(r["dm"]["error"].is_string());
    assert_eq!(
        crate::db::contar_avisos(&mcp.pool, "555", "1002")
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn avisar_sin_dm_y_por_nombre_y_listar_avisos() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, true).await;
    // Por nombre de usuario y por apodo; sin DM no se llama a Discord para ello.
    let r = v(mcp
        .avisar_json(&avisar_a("Anita", "a", Some(false)))
        .await
        .unwrap());
    assert_eq!(r["dm"]["omitido"], true);
    mcp.ejecutar_accion(
        "avisar",
        json!({"user_id": "ana", "motivo": "b", "dm": false}),
    )
    .await
    .unwrap();
    mcp.ejecutar_accion(
        "avisar",
        json!({"user_id": "beto", "motivo": "c", "dm": false}),
    )
    .await
    .unwrap();
    let e = mcp
        .avisar_json(&avisar_a("fantasma", "x", Some(false)))
        .await
        .unwrap_err();
    assert!(e.contains("fantasma"), "{e}");

    let l = v(mcp.listar_avisos_json(None, None).await.unwrap());
    assert_eq!(l["total"], 3);
    assert_eq!(l["por_usuario"][0]["user_id"], "1001");
    assert_eq!(l["por_usuario"][0]["avisos"], 2);
    assert_eq!(l["por_usuario"][1]["avisos"], 1);
    assert_eq!(l["ultimos"][0]["motivo"], "c");
    assert_eq!(l["ultimos"].as_array().unwrap().len(), 3);

    let solo = v(mcp.listar_avisos_json(None, Some("Anita")).await.unwrap());
    assert_eq!(solo["total"], 2);
    assert_eq!(solo["por_usuario"].as_array().unwrap().len(), 1);
    let nadie = v(mcp.listar_avisos_json(None, Some("1002")).await.unwrap());
    assert_eq!(nadie["total"], 1);
    let otro = v(mcp.listar_avisos_json(Some("999"), None).await.unwrap());
    assert_eq!(otro["total"], 0);
}

#[tokio::test]
async fn envia_mensaje_y_dm() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/11/messages"))
        .and(wiremock::matchers::body_partial_json(
            json!({"content": "hola"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(mensaje_discord("900", "11")))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(
        &s,
        "POST",
        "/api/v10/users/@me/channels",
        200,
        Some(json!({"id": "4242", "type": 1})),
        1,
    )
    .await;
    aceptar(
        &s,
        "POST",
        "/api/v10/channels/4242/messages",
        200,
        Some(mensaje_discord("901", "4242")),
        1,
    )
    .await;
    let r = v(mcp.enviar_mensaje_json("11", "hola", None).await.unwrap());
    assert!(r["mensaje"].as_str().unwrap().contains("900"));
    let r = v(mcp.enviar_dm_json("1001", "hola").await.unwrap());
    assert!(r["mensaje"].as_str().unwrap().contains("901"));
    // Mismos errores que la app: vacío o demasiado largo no llegan a Discord.
    let largo = "a".repeat(2001);
    let e = mcp
        .enviar_mensaje_json("11", &largo, None)
        .await
        .unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert!(mcp.enviar_dm_json("1001", "  ").await.is_err());
}

#[tokio::test]
async fn borra_y_fija_mensajes() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/channels/11/messages/301",
        204,
        None,
        1,
    )
    .await;
    aceptar(&s, "PUT", "/api/v10/channels/11/pins/301", 204, None, 1).await;
    aceptar(&s, "DELETE", "/api/v10/channels/11/pins/301", 204, None, 1).await;
    let r = mcp.borrar_mensaje_json(None, "11", "301").await.unwrap();
    assert!(r.contains("deleted"));
    let r = mcp
        .fijar_mensaje_json(None, "11", "301", true)
        .await
        .unwrap();
    assert!(r.contains("pinned"));
    let r = mcp
        .fijar_mensaje_json(None, "11", "301", false)
        .await
        .unwrap();
    assert!(r.contains("unpinned"));
}

#[tokio::test]
async fn borrado_en_masa_valida_cantidad_y_antiguedad() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    let (a, b) = (snowflake_hace_dias(1), snowflake_hace_dias(2));
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/11/messages/bulk-delete"))
        .and(wiremock::matchers::body_partial_json(
            json!({"messages": [a, b]}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    let ok = mcp.borrar_mensajes_json(None, "11", &[a.clone(), b]).await;
    assert!(ok.unwrap().contains("2 messages deleted"));
    // Con un solo mensaje se borra ese (Discord exige 2–100 para el masivo).
    Mock::given(method("DELETE"))
        .and(path(format!("/api/v10/channels/11/messages/{a}")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    mcp.borrar_mensajes_json(None, "11", &[a.clone()])
        .await
        .unwrap();
    // Uno de más de 14 días: error de la app, sin llamar a Discord.
    let e = mcp
        .borrar_mensajes_json(None, "11", &[a, snowflake_hace_dias(20)])
        .await
        .unwrap_err();
    assert!(e.contains("14 days"), "{e}");
}

#[tokio::test]
async fn mensajes_sin_permiso_no_llegan_a_discord() {
    let (_d, mcp, s) = mcp_con_servidor(1 << 10, true).await;
    prohibir_cambios(&s).await;
    // `borrar_mensaje` sí llama a Discord sin el permiso: el bot puede borrar
    // los suyos (ver tests_mensajes.rs).
    let falta = "The bot is missing the permission «Gestionar mensajes»";
    let e = mcp.fijar_mensaje_json(None, "11", "301", true).await;
    assert_eq!(e.unwrap_err(), falta);
    let ids = [snowflake_hace_dias(1), snowflake_hace_dias(2)];
    let e = mcp.borrar_mensajes_json(None, "11", &ids).await;
    assert_eq!(e.unwrap_err(), falta);
}

#[tokio::test]
async fn reintento_reconcilia_rol_por_id_y_overwrite_sin_repetir_escrituras() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    roles_con_nuevos(
        &server,
        &[rol("1200", "Repetido", 1, 0), rol("1201", "Repetido", 2, 0)],
    )
    .await;
    get_json(
        &server,
        "/api/v10/channels/11",
        json!({
            "id":"11", "type":0, "guild_id":"555", "name":"general", "position":1,
            "permission_overwrites":[{"id":"1200", "type":0, "allow":"1024", "deny":"0"}]
        }),
    )
    .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![
            accion(
                "crear_rol",
                json!({"nombre":"Repetido", "color":255, "permisos":"0"}),
            ),
            accion(
                "permiso_canal",
                json!({"channel_id":"11", "target_id":"1200", "tipo":"rol", "permitir":"1024"}),
            ),
        ],
    };
    let anteriores = vec![
            ResultadoAccion { indice:0, herramienta:"crear_rol".into(), descripcion:String::new(), estado:EstadoAccion::Ok,
                mensaje:json!({"rol":{"id":"1200", "nombre":"Repetido", "color":"#0000ff", "permisos_bits":"0", "posicion":1}}).to_string() },
            ResultadoAccion { indice:1, herramienta:"permiso_canal".into(), descripcion:String::new(), estado:EstadoAccion::Ok, mensaje:"{}".into() },
        ];
    let result = mcp
        .ejecutar_propuesta_reanudable(&p, &AtomicBool::new(false), &mut |_, _| {}, &anteriores)
        .await
        .unwrap();
    assert_eq!(result.hechas, 2);
    let bot = mcp.state.get_active_bot().unwrap();
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history[0].status, "correct");
    assert!(server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| r.method.as_str() == "GET"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cambio_de_servidor_a_mitad_verifica_rol_y_overwrite_en_el_original() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Mods"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1000", "Mods", 1, 0)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Guias"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1001", "Guias", 1, 0)))
        .expect(1)
        .mount(&server)
        .await;
    roles_con_nuevos(
        &server,
        &[rol("1000", "Mods", 1, 0), rol("1001", "Guias", 1, 0)],
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/11/permissions/700"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    get_json(
        &server,
        "/api/v10/channels/11",
        json!({
            "id":"11", "type":0, "guild_id":"555", "name":"general", "position":1,
            "permission_overwrites":[{"id":"700", "type":0, "allow":"1024", "deny":"0"}]
        }),
    )
    .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![
            accion(
                "crear_rol",
                json!({"nombre":"Mods", "color":255, "permisos":"0"}),
            ),
            // Se crea y se verifica después del cambio de servidor.
            accion(
                "crear_rol",
                json!({"nombre":"Guias", "color":255, "permisos":"0"}),
            ),
            accion(
                "permiso_canal",
                json!({"channel_id":"11", "target_id":"700", "tipo":"rol", "permitir":"1024"}),
            ),
        ],
    };
    let state = mcp.state.clone();
    let pool = mcp.pool.clone();
    let bot = state.get_active_bot().unwrap();
    let mut cambiado = false;
    let resultado = mcp
        .ejecutar_propuesta_con(&p, &AtomicBool::new(false), &mut |_, r| {
            if !cambiado {
                assert_eq!(r.indice, 0);
                cambiado = true;
                state.set_active_guild("556");
                let state = state.clone();
                let pool = pool.clone();
                std::thread::spawn(move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .unwrap()
                        .block_on(state.save_config_to_pool(&pool))
                        .unwrap();
                })
                .join()
                .unwrap();
            }
        })
        .await
        .unwrap();
    assert!(cambiado);
    assert_eq!(resultado.hechas, 3);
    // Todo se leyó y escribió en el servidor de la operación, nunca en el activo.
    assert!(server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| !r.url.path().contains("/guilds/556")));
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert!(
        history[0].steps.iter().all(|s| s.status == "correct"),
        "{:?}",
        history[0].steps
    );
    assert_eq!(history[0].status, "correct");
    assert!(crate::operaciones::listar(&mcp.pool, &bot.id, "556")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn plantilla_con_rol_fallido_no_da_permisos_al_rol_viejo_del_mismo_nombre() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    // El servidor ya tiene «Moderadores» (700); crear el de la plantilla falla.
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"code":50013,"message":"Missing Permissions"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id":"31", "type":0, "guild_id":"555", "name":"chat", "position":1
        })))
        .mount(&server)
        .await;
    let documento = crate::template_transfer::parse(r#"{"format":"argus-template","version":1,"name":"T","description":"","roles":[{"key":"mods","name":"Moderadores","color":12,"permissions":0}],"channels":[{"key":"chat","name":"chat","kind":"text","parent":null,"overwrites":[{"role":"mods","allow":1024,"deny":0}]}]}"#).unwrap();
    let p = crate::template_aplicar::propuesta_de_documento(&documento);
    mcp.ejecutar_propuesta_con(&p, &AtomicBool::new(false), &mut |_, _| {})
        .await
        .unwrap();
    let tocan_700: Vec<_> = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() != "GET")
        .filter(|r| {
            r.url.path().ends_with("/700") || String::from_utf8_lossy(&r.body).contains("\"700\"")
        })
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect();
    assert!(
        tocan_700.is_empty(),
        "the old role must not get the template's permissions: {tocan_700:?}"
    );
}

#[tokio::test]
async fn plantilla_aplicada_se_detiene_al_cancelar_sin_mas_escrituras() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1000", "Staff", 1, 8192)))
        .expect(1)
        .mount(&server)
        .await;
    roles_con_nuevos(&server, &[rol("1000", "Staff", 1, 8192)]).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id":"31", "type":4, "guild_id":"555", "name":"Grupo", "position":1
        })))
        .expect(0)
        .mount(&server)
        .await;
    let documento = crate::template_transfer::parse(r#"{"format":"argus-template","version":1,"name":"T","description":"","roles":[{"key":"staff","name":"Staff","color":12,"permissions":8192}],"channels":[{"key":"group","name":"Grupo","kind":"category","parent":null,"overwrites":[{"role":"staff","allow":1024,"deny":0}]},{"key":"chat","name":"chat","kind":"text","parent":"group","overwrites":[]}]}"#).unwrap();
    let p = crate::template_aplicar::propuesta_de_documento(&documento);
    assert_eq!(p.acciones.len(), 3);
    let cancelar = AtomicBool::new(false);
    let resumen = mcp
        .ejecutar_propuesta_con(&p, &cancelar, &mut |_, r| {
            assert_eq!(r.herramienta, "crear_rol");
            cancelar.store(true, Ordering::SeqCst);
        })
        .await
        .unwrap();
    assert_eq!(resumen.hechas, 1);
    assert_eq!(resumen.canceladas, 2, "{resumen:?}");
    let bot = mcp.state.get_active_bot().unwrap();
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_ne!(
        history[0].status, "correct",
        "a cancelled template is not a success"
    );
}

#[tokio::test]
async fn propuesta_verifica_canal_por_id_devuelto() {
    let (_d, mcp, server) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    let channel = json!({"id":"801", "type":0, "guild_id":"555", "name":"nuevo", "position":1});
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(channel.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/channels/801"))
        .respond_with(ResponseTemplate::new(200).set_body_json(channel))
        .expect(1)
        .mount(&server)
        .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![accion("crear_canal", json!({"nombre":"nuevo"}))],
    };
    mcp.ejecutar_propuesta(&p).await.unwrap();
    let bot = mcp.state.get_active_bot().unwrap();
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history[0].status, "correct");
}

#[tokio::test]
async fn propuesta_canal_no_reflejado_queda_sin_verificar() {
    let (_d, mcp, server) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    let accepted = json!({"id":"802", "type":0, "guild_id":"555", "name":"nuevo", "position":1});
    let stale = json!({"id":"802", "type":0, "guild_id":"555", "name":"anterior", "position":1});
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(accepted))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/channels/802"))
        .respond_with(ResponseTemplate::new(200).set_body_json(stale))
        .expect(1)
        .mount(&server)
        .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![accion("crear_canal", json!({"nombre":"nuevo"}))],
    };
    mcp.ejecutar_propuesta(&p).await.unwrap();
    let bot = mcp.state.get_active_bot().unwrap();
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history[0].status, "unverified");
    assert!(history[0].steps[0]
        .reason
        .as_ref()
        .unwrap()
        .contains("nombre"));
}

#[tokio::test]
async fn canal_creado_con_otro_tipo_queda_sin_verificar() {
    let (_d, mcp, server) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    // Discord answers with a text channel although a voice one was requested.
    let texto = json!({"id":"803", "type":0, "guild_id":"555", "name":"sala", "position":1});
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(texto.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/channels/803"))
        .respond_with(ResponseTemplate::new(200).set_body_json(texto))
        .mount(&server)
        .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![accion(
            "crear_canal",
            json!({"nombre":"sala", "tipo":"voz"}),
        )],
    };
    mcp.ejecutar_propuesta(&p).await.unwrap();
    let bot = mcp.state.get_active_bot().unwrap();
    let history = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(history[0].status, "unverified");
    assert!(history[0].steps[0]
        .reason
        .as_ref()
        .unwrap()
        .contains("tipo"));
}

#[tokio::test]
async fn crea_edita_borra_y_ordena_canales() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    let canal = |id: &str, nombre: &str, tipo: u8| {
        json!({"id": id, "type": tipo, "guild_id": "555", "name": nombre,
                   "position": 4, "parent_id": "10"})
    };
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "avisos", "type": 0, "parent_id": "10", "topic": "t"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(canal("20", "avisos", 0)))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/channels/20"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "noticias"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(canal("20", "noticias", 0)))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_json(json!([
            {"id": "20", "position": 1}, {"id": "11", "position": 0}
        ])))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/channels/20",
        200,
        Some(canal("20", "x", 0)),
        1,
    )
    .await;

    let mut p = canal_nuevo("avisos", Some("texto"));
    p.categoria_id = Some("10".into());
    p.tema = Some("t".into());
    let creado = v(mcp.crear_canal_json(&p).await.unwrap());
    assert_eq!(creado["canal"]["id"], "20");
    let editado = v(mcp
        .editar_canal_json(&editar_canal_nombre("20", "noticias"))
        .await
        .unwrap());
    assert_eq!(editado["canal"]["nombre"], "noticias");
    let r = mcp
        .ordenar_canales_json(None, &[pos("20", 1), pos("11", 0)])
        .await
        .unwrap();
    assert!(r.contains("2 channels reordered"));
    let r = mcp.borrar_canal_json(None, "20").await.unwrap();
    assert!(r.contains("Channel 20 deleted"));
    // Tipo desconocido: error propio, sin llamar a Discord.
    let e = mcp
        .crear_canal_json(&canal_nuevo("x", Some("holograma")))
        .await
        .unwrap_err();
    assert!(e.contains("Unsupported channel type"));
}

#[tokio::test]
async fn canales_sin_permiso_no_llegan_a_discord() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let falta = "The bot is missing the permission «Gestionar canales»";
    let e = mcp.crear_canal_json(&canal_nuevo("x", None)).await;
    assert_eq!(e.unwrap_err(), falta);
    let e = mcp.borrar_canal_json(None, "11").await;
    assert_eq!(e.unwrap_err(), falta);
    let e = mcp.ordenar_canales_json(None, &[pos("11", 0)]).await;
    assert_eq!(e.unwrap_err(), falta);
    let e = mcp.editar_canal_json(&editar_canal_nombre("11", "y")).await;
    assert_eq!(e.unwrap_err(), falta);
}

#[test]
fn permisos_como_bits_o_como_nombres() {
    let lista = PermisosParam::Nombres(vec!["ManageMessages".into(), "ViewChannel".into()]);
    let esperado = ((1u64 << 13) | (1 << 10)).to_string();
    assert_eq!(lista.a_bits().unwrap(), esperado);
    // Mayúsculas con guion bajo y nombres en español.
    let otra = PermisosParam::Nombres(vec!["MANAGE_MESSAGES".into(), "Ver canales".into()]);
    assert_eq!(otra.a_bits().unwrap(), esperado);
    assert_eq!(
        PermisosParam::Bits(" 8192 ".into()).a_bits().unwrap(),
        "8192"
    );
    assert!(PermisosParam::Bits("abc".into()).a_bits().is_err());
    let e = PermisosParam::Nombres(vec!["Volar".into()])
        .a_bits()
        .unwrap_err();
    assert!(e.contains("Volar"));
    // Se leen ambas formas desde JSON.
    let a: PermisosParam = serde_json::from_value(json!("8")).unwrap();
    let b: PermisosParam = serde_json::from_value(json!(["Administrator"])).unwrap();
    assert_eq!(a.a_bits().unwrap(), b.a_bits().unwrap());
}

#[tokio::test]
async fn crea_edita_borra_y_ordena_roles() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_ROLES, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(json!({
            "name": "Mods", "color": 255, "hoist": true, "permissions": "9216"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1000", "Mods", 1, 9216)))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555/roles/700"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Mods2", "permissions": "8192"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("700", "Mods2", 3, 8192)))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(&s, "DELETE", "/api/v10/guilds/555/roles/700", 204, None, 1).await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&s)
        .await;

    let mut p = rol_nuevo("Mods");
    p.color = Some(ColorParam::Numero(255));
    p.separado = Some(true);
    p.permisos = Some(PermisosParam::Nombres(vec![
        "ManageMessages".into(),
        "ViewChannel".into(),
    ]));
    let creado = v(mcp.crear_rol_json(&p).await.unwrap());
    assert_eq!(creado["rol"]["id"], "1000");
    assert_eq!(creado["rol"]["permisos"][0], "Ver canales");
    let mut p = editar_rol_nombre("700", "Mods2");
    p.permisos = Some(PermisosParam::Bits("8192".into()));
    let editado = v(mcp.editar_rol_json(&p).await.unwrap());
    assert_eq!(editado["rol"]["nombre"], "Mods2");
    let r = mcp
        .ordenar_roles_json(None, &[pos("700", 2)])
        .await
        .unwrap();
    assert!(r.contains("1 roles reordered"));
    let r = mcp.borrar_rol_json(None, "700").await.unwrap();
    assert!(r.contains("Role 700 deleted"));
}

#[tokio::test]
async fn roles_sin_permiso_o_sobre_la_jerarquia_no_llegan_a_discord() {
    // Sin «Gestionar roles».
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let falta = "The bot is missing the permission «Gestionar roles»";
    assert_eq!(mcp.borrar_rol_json(None, "700").await.unwrap_err(), falta);
    let e = mcp.crear_rol_json(&rol_nuevo("x")).await;
    assert_eq!(e.unwrap_err(), falta);

    // Con permiso, pero con un rol por encima del bot.
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_ROLES, true).await;
    con_rol_alto(&s, GESTIONAR_ROLES).await;
    prohibir_cambios(&s).await;
    assert_eq!(
        mcp.borrar_rol_json(None, "900").await.unwrap_err(),
        JERARQUIA
    );
    let e = mcp.editar_rol_json(&editar_rol_nombre("900", "y")).await;
    assert_eq!(e.unwrap_err(), JERARQUIA);
    let e = mcp.ordenar_roles_json(None, &[pos("700", 9)]).await;
    assert_eq!(e.unwrap_err(), JERARQUIA);
    let e = mcp.permiso_canal_json(&permiso("900", "rol")).await;
    assert_eq!(e.unwrap_err(), JERARQUIA);
    let e = mcp
        .quitar_permiso_canal_json(&quitar_permiso("900", "rol"))
        .await;
    assert_eq!(e.unwrap_err(), JERARQUIA);
}

#[tokio::test]
async fn da_y_quita_roles() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_ROLES, true).await;
    aceptar(
        &s,
        "PUT",
        "/api/v10/guilds/555/members/1001/roles/700",
        204,
        None,
        1,
    )
    .await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/guilds/555/members/1001/roles/700",
        204,
        None,
        1,
    )
    .await;
    let r = mcp
        .cambiar_rol_json(None, "1001", "700", true)
        .await
        .unwrap();
    assert!(r.contains("added"));
    let r = mcp
        .cambiar_rol_json(None, "1001", "700", false)
        .await
        .unwrap();
    assert!(r.contains("removed"));
}

#[tokio::test]
async fn fija_y_quita_permisos_de_canal() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_ROLES, true).await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/11/permissions/700"))
        .and(wiremock::matchers::body_partial_json(
            json!({"allow": "9216", "deny": "2048", "type": 0}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/11/permissions/1001"))
        .and(wiremock::matchers::body_partial_json(
            json!({"allow": "0", "deny": "2048", "type": 1}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/channels/11/permissions/700",
        204,
        None,
        1,
    )
    .await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/channels/11/permissions/1001",
        204,
        None,
        1,
    )
    .await;

    let mut p = permiso("700", "rol");
    p.permitir = Some(PermisosParam::Nombres(vec![
        "ManageMessages".into(),
        "ViewChannel".into(),
    ]));
    p.denegar = Some(PermisosParam::Bits("2048".into()));
    let r = mcp.permiso_canal_json(&p).await.unwrap();
    assert!(r.contains("updated"));
    let mut p = permiso("1001", "miembro");
    p.denegar = Some(PermisosParam::Nombres(vec!["SendMessages".into()]));
    mcp.permiso_canal_json(&p).await.unwrap();
    for (objetivo, tipo) in [("700", "rol"), ("1001", "miembro")] {
        let r = mcp
            .quitar_permiso_canal_json(&quitar_permiso(objetivo, tipo))
            .await
            .unwrap();
        assert!(r.contains("removed"));
    }
    // Tipo inválido y permiso desconocido: errores propios.
    let e = mcp
        .quitar_permiso_canal_json(&quitar_permiso("700", "cosa"))
        .await
        .unwrap_err();
    assert!(e.contains("«rol» or «miembro»"));
    let mut p = permiso("700", "rol");
    p.permitir = Some(PermisosParam::Nombres(vec!["Volar".into()]));
    let e = mcp.permiso_canal_json(&p).await.unwrap_err();
    assert!(e.contains("Volar"));
}

#[tokio::test]
async fn permisos_de_canal_sin_permiso_no_llegan_a_discord() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let falta = "The bot is missing the permission «Gestionar roles»";
    let e = mcp.permiso_canal_json(&permiso("700", "rol")).await;
    assert_eq!(e.unwrap_err(), falta);
    let e = mcp
        .quitar_permiso_canal_json(&quitar_permiso("700", "rol"))
        .await;
    assert_eq!(e.unwrap_err(), falta);
}

#[tokio::test]
async fn escritura_sin_servidor_o_sin_bot_lo_dice() {
    let (_d, mcp, _s) = mcp_con_servidor(TODO, false).await;
    let e = mcp.borrar_canal_json(None, "11").await;
    assert_eq!(e.unwrap_err(), SIN_SERVIDOR);
    let e = mcp.cambiar_rol_json(None, "1", "2", true).await;
    assert_eq!(e.unwrap_err(), SIN_SERVIDOR);
    let (_dir, pool) = bd_temporal().await;
    let discord = discord_falso().await;
    let sin_bot = servidor(pool, &discord).await;
    let e = sin_bot.enviar_mensaje_json("11", "hola", None).await;
    assert_eq!(e.unwrap_err(), SIN_BOT);
    let e = sin_bot.enviar_dm_json("1", "hola").await;
    assert_eq!(e.unwrap_err(), SIN_BOT);
    let e = sin_bot.borrar_rol_json(Some("555"), "7").await;
    assert_eq!(e.unwrap_err(), SIN_BOT);
}

#[tokio::test]
async fn agente_consulta_biblioteca_sin_modificarla() {
    let (_dir, pool) = bd_temporal().await;
    let data = r#"{"format":"argus-template","version":1,"name":"Example","description":"","roles":[],"channels":[]}"#;
    crate::template_transfer::import(&pool, data, false)
        .await
        .unwrap();
    let mcp = ArgusMcp::nuevo(pool.clone(), None).await.unwrap();
    let list: serde_json::Value =
        serde_json::from_str(&mcp.listar_plantillas().await.unwrap()).unwrap();
    let id = list[0]["id"].as_str().unwrap().to_string();
    let detail = mcp
        .consultar_plantilla(Parameters(PlantillaParams { id }))
        .await
        .unwrap();
    assert!(detail.contains("Example"));
    assert_eq!(crate::db::list_templates(&pool).await.unwrap().len(), 1);
    assert!(HERRAMIENTAS_LECTURA.contains(&"listar_plantillas"));
    assert!(HERRAMIENTAS_LECTURA.contains(&"consultar_plantilla"));
}

#[tokio::test]
async fn las_herramientas_de_escritura_estan_registradas() {
    let tools = ArgusMcp::tool_router().list_all();
    let nombres: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    for n in [
        "enviar_mensaje",
        "editar_mensaje",
        "crear_post_foro",
        "editar_etiquetas_foro",
        "etiquetar_post",
        "crear_evento",
        "editar_evento",
        "cancelar_evento",
        "crear_encuesta",
        "resultados_encuesta",
        "cerrar_encuesta",
        "reaccionar",
        "quitar_reaccion",
        "enviar_dm",
        "borrar_mensaje",
        "borrar_mensajes",
        "fijar_mensaje",
        "desfijar_mensaje",
        "crear_canal",
        "editar_canal",
        "borrar_canal",
        "ordenar_canales",
        "crear_rol",
        "editar_rol",
        "borrar_rol",
        "ordenar_roles",
        "dar_rol",
        "quitar_rol",
        "permiso_canal",
        "quitar_permiso_canal",
    ] {
        assert!(nombres.contains(&n.to_string()), "falta {n}");
    }
    let crear = tools.iter().find(|t| t.name == "crear_rol").unwrap();
    assert!(crear.input_schema["properties"]["permisos"].is_object());
}

#[test]
fn cada_herramienta_esta_en_exactamente_una_lista() {
    let registradas: Vec<String> = ArgusMcp::tool_router()
        .list_all()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    for n in &registradas {
        let veces = HERRAMIENTAS_LECTURA.iter().filter(|x| **x == n).count()
            + HERRAMIENTAS_ESCRITURA.iter().filter(|x| **x == n).count();
        assert_eq!(veces, 1, "{n} debe estar en exactamente una lista");
    }
    for n in HERRAMIENTAS_LECTURA.iter().chain(HERRAMIENTAS_ESCRITURA) {
        assert!(registradas.iter().any(|r| r == n), "{n} no está registrada");
    }
}

#[test]
fn las_herramientas_de_lectura_no_modifican_nada() {
    const PERMITIDAS: [&str; 6] = [
        "informe_permisos",
        "estado",
        "mapa_servidor",
        "permisos_bot",
        "ajustes_servidor",
        "registro_auditoria",
    ];
    for n in HERRAMIENTAS_LECTURA {
        let ok = PERMITIDAS.contains(n)
            || *n == "listar_servidores"
            || *n == "leer_mensajes"
            || *n == "buscar_mensajes"
            || *n == "etiquetas_foro"
            || *n == "resultados_encuesta"
            || *n == "comparar_snapshot"
            || *n == "consultar_plantilla"
            || *n == "proponer_plantilla"
            || *n == "proponer_correccion"
            || n.starts_with("listar_")
            || n.starts_with("info_");
        assert!(ok, "{n} no es una herramienta de lectura conocida");
        assert!(
            !HERRAMIENTAS_ESCRITURA.contains(n),
            "{n} está en ambas listas"
        );
    }
    for n in HERRAMIENTAS_ESCRITURA {
        assert!(!HERRAMIENTAS_LECTURA.contains(n));
    }
}
