#[tokio::test]
async fn crear_canal_permisos_sin_categoria_resuelve_miembro_y_rol() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_json(
            json!({"name": "privado", "type": 0,
            "permission_overwrites": [
                {"id": "1001", "type": 1, "allow": "1024", "deny": "2048"},
                {"id": "700", "type": 0, "allow": "1024", "deny": "0"}
            ]}),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "id": "50", "type": 0, "guild_id": "555", "name": "privado"
        })))
        .expect(2)
        .mount(&s)
        .await;
    for objetivo in ["Anita", "1001"] {
        let p = Propuesta {
            resumen: String::new(),
            acciones: vec![accion(
                "crear_canal",
                json!({
                    "nombre": "privado", "permisos": [
                        {"objetivo": objetivo, "tipo": "miembro", "permitir": ["ViewChannel"], "denegar": ["SendMessages"]},
                        {"objetivo": "700", "tipo": "rol", "permitir": ["ViewChannel"]}
                    ]
                }),
            )],
        };
        let r = mcp.ejecutar_propuesta(&p).await.unwrap();
        assert_eq!(r[0].estado, EstadoAccion::Ok, "{r:?}");
    }
}

#[tokio::test]
async fn crear_canal_rechaza_objetivo_inexistente_y_permiso_desconocido() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&s)
        .await;
    for objetivo in ["Fantasma", "999999"] {
        let args = json!({"nombre": "privado", "permisos": [
            {"objetivo": objetivo, "tipo": "rol", "permitir": ["ViewChannel"]}
        ]});
        let p = Propuesta {
            resumen: String::new(),
            acciones: vec![accion("crear_canal", args.clone())],
        };
        let v = crate::propuesta::validar_acciones(&p, &Nombres::default());
        assert!(v.errores[0].mensaje.contains(objetivo));
        let e = mcp
            .crear_canal_json(&serde_json::from_value(args).unwrap())
            .await
            .unwrap_err();
        assert!(e.contains(objetivo) && e.contains("does not exist"), "{e}");
    }
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![accion(
            "crear_canal",
            json!({
                "nombre": "privado", "permisos": [{"objetivo": "@everyone", "tipo": "rol", "denegar": ["ImaginaryPermission"]}]
            }),
        )],
    };
    let v = crate::propuesta::validar_acciones(&p, &Nombres::default());
    assert!(v.errores[0]
        .mensaje
        .contains("Unknown permission: «ImaginaryPermission»"));
    assert!(firmas_escritura().contains("objetivo: nombre o id"));
}

/// El Discord falso responde a `GET roles` con los roles de siempre más estos
/// (los que la propuesta acaba de crear).
async fn roles_con_nuevos(s: &MockServer, nuevos: &[serde_json::Value]) {
    let mut roles = vec![
        rol("555", "@everyone", 0, 0),
        rol("600", "Bot", 5, TODO),
        rol("700", "Moderadores", 3, 8192),
    ];
    roles.extend(nuevos.iter().cloned());
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(roles))
        .with_priority(1)
        .mount(s)
        .await;
}

fn accion(h: &str, args: serde_json::Value) -> crate::propuesta::Accion {
    crate::propuesta::Accion {
        herramienta: h.to_string(),
        descripcion: format!("{h} {args}"),
        args,
    }
}

#[tokio::test]
async fn archivo_de_sitio_19_aplica_con_siete_peticiones_de_escritura_antes_25() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    let creado = std::sync::Arc::new(AtomicBool::new(false));
    let para_roles = creado.clone();
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(move |_: &wiremock::Request| {
            let mut roles = vec![
                rol("555", "@everyone", 0, 0),
                rol("600", "Bot", 5, TODO),
                rol("700", "Muteado", 1, 0),
            ];
            if para_roles.load(Ordering::SeqCst) {
                roles.push(rol("1200", "Archivista", 2, 0));
            }
            ResponseTemplate::new(200).set_body_json(roles)
        })
        .with_priority(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Archivista"}),
        ))
        .respond_with(move |_: &wiremock::Request| {
            creado.store(true, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(rol("1200", "Archivista", 2, 0))
        })
        .expect(1)
        .mount(&s)
        .await;
    let overwrites = json!([
        {"id": "555", "type": 0, "allow": "0", "deny": "1024"},
        {"id": "1200", "type": 0, "allow": "3072", "deny": "0"},
        {"id": "700", "type": 0, "allow": "0", "deny": "1024"}
    ]);
    for i in 0..=5 {
        let nombre = if i == 0 {
            "Archivo".to_string()
        } else {
            format!("expediente-{i}")
        };
        let tipo = if i == 0 { 4 } else { 0 };
        let mut cuerpo = json!({"name": nombre, "type": tipo,
                "permission_overwrites": overwrites});
        if i > 0 {
            cuerpo["parent_id"] = json!("40");
        }
        let mut respuesta = cuerpo.clone();
        respuesta["id"] = json!((40 + i).to_string());
        respuesta["guild_id"] = json!("555");
        Mock::given(method("POST"))
            .and(path("/api/v10/guilds/555/channels"))
            .and(wiremock::matchers::body_partial_json(cuerpo))
            .respond_with(ResponseTemplate::new(201).set_body_json(respuesta))
            .expect(1)
            .mount(&s)
            .await;
    }
    let roles = commands::leer_roles(&mcp.state, "555", mcp.url())
        .await
        .unwrap();
    let canales = commands::leer_canales(&mcp.state, "555", mcp.url())
        .await
        .unwrap();
    // Mismo contrato que el test del compilador: 1 rol, 1 categoría,
    // 5 canales, con 3 overwrites por categoría/canal (18 en total).
    let plan = crate::plan_estructurado::analizar(
        "# Archivo de Sitio-19\n\
            ## Rol: Archivista\n\
            ## Categoría: Archivo | ver: Archivista | escribir: Archivista | ocultar a: Muteado\n\
            - texto: expediente-{1..5}",
    );
    let compilado = crate::plan_compilar::compilar(
        &plan,
        &crate::plan_compilar::Existentes {
            roles: &roles,
            canales: &canales,
        },
    );
    assert!(compilado.avisos.is_empty(), "{:?}", compilado.avisos);
    let inicio = s.received_requests().await.unwrap().len();
    let resultados = mcp.ejecutar_propuesta(&compilado.propuesta).await.unwrap();
    assert_eq!(resultados.len(), 7);
    assert!(
        resultados.iter().all(|r| r.estado == EstadoAccion::Ok),
        "{resultados:?}"
    );
    let recibidas = s.received_requests().await.unwrap();
    let aplicacion = &recibidas[inicio..];
    let escrituras: Vec<_> = aplicacion
        .iter()
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect();
    // Antes: 7 creaciones + 18 PUT de permisos = 25 escrituras.
    // Contar HTTP real detecta también peticiones extra dentro de una acción.
    // Las lecturas de validación/categoría siguen existiendo, fuera de este presupuesto.
    let lecturas = aplicacion.len() - escrituras.len();
    eprintln!(
        "Archivo de Sitio-19: {} escrituras (antes 25), {lecturas} lecturas",
        escrituras.len()
    );
    assert_eq!(
        escrituras.len(),
        7,
        "Regresión del presupuesto HTTP: {escrituras:?}"
    );
    assert_eq!(escrituras[0], "POST /api/v10/guilds/555/roles");
    assert!(escrituras[1..]
        .iter()
        .all(|r| r == "POST /api/v10/guilds/555/channels"));
}

#[tokio::test]
async fn aplicar_propuesta_crea_en_orden_con_avance() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES | GESTIONAR_ROLES, true).await;
    for (id, nombre) in [("1100", "Staff"), ("1101", "Miembro")] {
        Mock::given(method("POST"))
            .and(path("/api/v10/guilds/555/roles"))
            .and(wiremock::matchers::body_partial_json(
                json!({"name": nombre}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(rol(id, nombre, 1, 0)))
            .expect(1)
            .mount(&s)
            .await;
    }
    let canal = |id: &str, tipo: u8, nombre: &str, padre: Option<&str>| {
        let mut c = json!({"id": id, "type": tipo, "guild_id": "555", "name": nombre,
                               "position": 9});
        if let Some(p) = padre {
            c["parent_id"] = json!(p);
        }
        c
    };
    let creados = [
        canal("40", 4, "Comunidad", None),
        canal("41", 0, "bienvenida", Some("40")),
        canal("42", 0, "normas", Some("40")),
        canal("43", 0, "charla", Some("40")),
    ];
    for c in creados {
        let mut cuerpo = json!({"name": c["name"], "type": c["type"]});
        if c["type"] == 0 {
            cuerpo["parent_id"] = json!("40");
        }
        Mock::given(method("POST"))
            .and(path("/api/v10/guilds/555/channels"))
            .and(wiremock::matchers::body_partial_json(cuerpo))
            .respond_with(ResponseTemplate::new(200).set_body_json(c))
            .expect(1)
            .mount(&s)
            .await;
    }
    roles_con_nuevos(
        &s,
        &[rol("1100", "Staff", 1, 0), rol("1101", "Miembro", 1, 0)],
    )
    .await;
    for (canal, rol) in [("41", "1100"), ("42", "1101")] {
        Mock::given(method("PUT"))
            .and(path(format!("/api/v10/channels/{canal}/permissions/{rol}")))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&s)
            .await;
    }

    // Desordenada a propósito: permisos y canales antes que sus roles/categoría.
    let p = Propuesta {
        resumen: "x".to_string(),
        acciones: vec![
            accion(
                "permiso_canal",
                json!({"channel_id": "bienvenida", "target_id": "Staff", "tipo": "rol",
                           "permitir": "1024"}),
            ),
            accion(
                "permiso_canal",
                json!({"channel_id": "normas", "target_id": "Miembro", "tipo": "rol",
                           "denegar": "2048"}),
            ),
            accion(
                "crear_canal",
                json!({"nombre": "bienvenida", "parent": "Comunidad"}),
            ),
            accion(
                "crear_canal",
                json!({"nombre": "normas", "parent": "Comunidad"}),
            ),
            accion(
                "crear_canal",
                json!({"nombre": "charla", "parent": "Comunidad"}),
            ),
            accion(
                "crear_canal",
                json!({"nombre": "Comunidad", "tipo": "categoria"}),
            ),
            accion("crear_rol", json!({"nombre": "Staff"})),
            accion("crear_rol", json!({"nombre": "Miembro"})),
        ],
    };
    let cancelar = AtomicBool::new(false);
    let mut avisos = Vec::new();
    let resumen = mcp
        .ejecutar_propuesta_con(&p, &cancelar, &mut |total, r| {
            avisos.push((total, r.indice, r.estado.clone()))
        })
        .await
        .unwrap();
    assert_eq!(
        (
            resumen.total,
            resumen.hechas,
            resumen.fallidas,
            resumen.omitidas
        ),
        (8, 8, 0, 0),
        "{resumen:?}"
    );
    assert_eq!(avisos.len(), 8);
    assert!(avisos
        .iter()
        .all(|(t, _, e)| *t == 8 && *e == EstadoAccion::Ok));
    // Cada avance lleva la posición ORIGINAL de su acción (la interfaz
    // empareja así cada fila), en el orden en que se ejecutan.
    let indices: Vec<usize> = avisos.iter().map(|(_, i, _)| *i).collect();
    assert_eq!(indices, crate::propuesta::orden_de_ejecucion(&p));
    assert_eq!(p.acciones[indices[0]].herramienta, "crear_rol");
    assert_eq!(p.acciones[indices[2]].args["nombre"], "Comunidad");
    // Orden en Discord: roles, categoría, canales, permisos (los `expect`
    // de los mocks comprueban parent_id y los IDs de los roles creados).
    let orden: Vec<String> = s
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect();
    let dest = |i: usize| orden[i].as_str();
    assert_eq!(dest(0), "POST /api/v10/guilds/555/roles");
    assert_eq!(dest(1), "POST /api/v10/guilds/555/roles");
    assert!(orden[2..6]
        .iter()
        .all(|o| o == "POST /api/v10/guilds/555/channels"));
    assert_eq!(dest(6), "PUT /api/v10/channels/41/permissions/1100");
    assert_eq!(dest(7), "PUT /api/v10/channels/42/permissions/1101");
}

#[tokio::test]
async fn aplicar_propuesta_sigue_tras_un_fallo_omite_dependientes_y_cancela() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES | GESTIONAR_ROLES, true).await;
    // Crear el rol «Roto» falla; «Bueno» y el canal se crean.
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Roto"}),
        ))
        .respond_with(ResponseTemplate::new(500))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Bueno"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1200", "Bueno", 1, 0)))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"id": "50", "type": 0, "guild_id": "555", "name": "sala", "position": 9}),
        ))
        .mount(&s)
        .await;
    roles_con_nuevos(&s, &[rol("1200", "Bueno", 1, 0)]).await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/50/permissions/1200"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&s)
        .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![
            accion("crear_rol", json!({"nombre": "Roto"})),
            accion("crear_rol", json!({"nombre": "Bueno"})),
            accion("crear_canal", json!({"nombre": "sala"})),
            accion(
                "permiso_canal",
                json!({"channel_id": "sala", "target_id": "Roto", "tipo": "rol",
                           "permitir": "1024"}),
            ),
            accion(
                "permiso_canal",
                json!({"channel_id": "sala", "target_id": "Bueno", "tipo": "rol",
                           "permitir": "1024"}),
            ),
        ],
    };
    let cancelar = AtomicBool::new(false);
    let r = mcp
        .ejecutar_propuesta_con(&p, &cancelar, &mut |_, _| {})
        .await
        .unwrap();
    let e: Vec<_> = r.resultados.iter().map(|x| x.estado.clone()).collect();
    assert_eq!(
        e,
        [
            EstadoAccion::Error,
            EstadoAccion::Ok,
            EstadoAccion::Ok,
            EstadoAccion::Omitida,
            EstadoAccion::Ok
        ]
    );
    assert_eq!(
        (r.hechas, r.fallidas, r.omitidas, r.canceladas),
        (3, 1, 1, 0)
    );
    let bot = mcp.state.get_active_bot().unwrap();
    let historial = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert_eq!(historial[0].status, "partial");
    assert_eq!(r.operation_id.as_deref(), Some(historial[0].id.as_str()));
    assert_eq!(r.operation_status.as_deref(), Some("partial"));

    let fallida = Propuesta {
        resumen: String::new(),
        acciones: vec![accion("crear_rol", json!({"nombre":"Roto"}))],
    };
    let resultado = mcp
        .ejecutar_propuesta_con(&fallida, &AtomicBool::new(false), &mut |_, _| {})
        .await
        .unwrap();
    assert_eq!((resultado.hechas, resultado.fallidas), (0, 1));
    let historial = crate::operaciones::listar(&mcp.pool, &bot.id, "555")
        .await
        .unwrap();
    assert!(historial.iter().any(|op| op.status == "failed"
        && op.steps.len() == 1
        && op.steps[0].status == "failed"
        && op.steps[0].reason.as_deref()
            == Some("Discord returned an unreadable response; the outcome may be unknown")));

    // Cancelar tras la primera acción: el resto no se intenta.
    let cancelar = AtomicBool::new(false);
    let r = mcp
        .ejecutar_propuesta_con(&p, &cancelar, &mut |_, _| {
            cancelar.store(true, Ordering::SeqCst)
        })
        .await
        .unwrap();
    assert_eq!((r.resultados.len(), r.canceladas, r.total), (1, 4, 5));
}

#[tokio::test]
async fn parar_en_peticion_termina_la_actual_y_reanudar_no_repite_hechas() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    let cancelar = std::sync::Arc::new(AtomicBool::new(false));
    for (i, nombre) in ["primero", "segundo", "tercero"].iter().enumerate() {
        let parada = cancelar.clone();
        let nombre = nombre.to_string();
        Mock::given(method("POST"))
            .and(path("/api/v10/guilds/555/channels"))
            .and(wiremock::matchers::body_partial_json(
                json!({"name": nombre}),
            ))
            .respond_with(move |_: &wiremock::Request| {
                // Stop llega con la petición ya en vuelo, antes de responder.
                if i == 0 {
                    parada.store(true, Ordering::SeqCst);
                }
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_millis(20))
                    .set_body_json(json!({"id": (80 + i).to_string(), "type": 0,
                            "guild_id": "555", "name": nombre, "position": i}))
            })
            .expect(1)
            .mount(&s)
            .await;
    }
    let p = Propuesta {
        resumen: String::new(),
        acciones: ["primero", "segundo", "tercero"]
            .iter()
            .map(|nombre| accion("crear_canal", json!({"nombre": nombre})))
            .collect(),
    };
    let mut avances = Vec::new();
    let r = mcp
        .ejecutar_propuesta_con(&p, &cancelar, &mut |_, r| avances.push(r.indice))
        .await
        .unwrap();
    assert_eq!(
        (r.hechas, r.fallidas, r.omitidas, r.canceladas),
        (1, 0, 0, 2)
    );
    assert_eq!(avances, [0]);
    assert_eq!(r.resultados[0].indice, 0);
    assert_eq!(r.resultados[0].estado, EstadoAccion::Ok);
    let peticiones = s.received_requests().await.unwrap();
    let escrituras: Vec<_> = peticiones
        .iter()
        .filter(|r| r.method.as_str() == "POST")
        .collect();
    assert_eq!(escrituras.len(), 1, "Las restantes no se intentaron");
    assert_eq!(
        escrituras[0].body_json::<serde_json::Value>().unwrap()["name"],
        "primero"
    );

    cancelar.store(false, Ordering::SeqCst);
    avances.clear();
    let finalizado = mcp
        .ejecutar_propuesta_reanudable(
            &p,
            &cancelar,
            &mut |_, r| avances.push(r.indice),
            &r.resultados,
        )
        .await
        .unwrap();
    assert_eq!(avances, [1, 2]);
    assert_eq!((finalizado.hechas, finalizado.canceladas), (3, 0));
    s.verify().await; // Una sola petición por acción, incluso al reanudar.
}

#[tokio::test]
async fn ejecutar_accion_respeta_los_permisos() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let e = mcp
        .ejecutar_accion("crear_canal", json!({"nombre": "x"}))
        .await;
    assert_eq!(
        e.unwrap_err(),
        "The bot is missing the permission «Manage Channels»"
    );
}
