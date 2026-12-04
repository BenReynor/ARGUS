    #[tokio::test]
    async fn parar_durante_preparacion_no_publica_propuesta() {
        for palabra in ["para", "detente", "stop", "cancela"] {
            let server = MockServer::start().await;
            mock_discord(&server).await;
            let (mut c, logs) = conversador(
                &server,
                agente_con_orden(&format!("parar-preparacion-{palabra}"), PROPUESTA_OK),
                LIMITE_AGENTE,
            )
            .await;
            let iniciado = Arc::new(tokio::sync::Notify::new());
            let aviso = iniciado.clone();
            c.ordenes.leer_plan = Arc::new(move |_| {
                let aviso = aviso.clone();
                Box::pin(async move {
                    aviso.notify_one();
                    std::future::pending::<String>().await
                })
            });
            let aplicadas = aplicador_falso(&mut c);
            let trabajo = {
                let c = c.clone();
                tokio::spawn(
                    async move { c.atender(entrada(1, true), &ajustes_ordenes(false)).await },
                )
            };
            tokio::time::timeout(Duration::from_secs(30), iniciado.notified())
                .await
                .unwrap();
            // Otro autor, incluso respondiendo al bot, no puede detenerla.
            assert_eq!(
                c.atender(confirmar(2, palabra), &ajustes_ordenes(false))
                    .await,
                Resultado::Ignorado
            );
            assert!(!c
                .coord
                .activas
                .lock()
                .unwrap()
                .values()
                .next()
                .unwrap()
                .cancelar
                .load(Ordering::SeqCst));
            assert_eq!(
                c.atender(confirmar(1, palabra), &ajustes_ordenes(false))
                    .await,
                Resultado::Respondido
            );
            tokio::time::timeout(Duration::from_secs(30), trabajo)
                .await
                .unwrap()
                .unwrap();
            let textos = textos(&envios(&server).await);
            assert_eq!(textos.len(), 3, "{textos:?}");
            assert!(textos.last().unwrap().contains("no changes made"));
            assert!(!textos.iter().any(|t| t.contains("Reply **yes**")));
            assert!(aplicadas.lock().unwrap().is_empty());
            assert!(matches!(
                c.coord.sacar_pendiente((555, 10, 1)),
                EstadoPendiente::Ninguna
            ));
            assert!(c.coord.activas.lock().unwrap().is_empty());
            assert!(logs
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("preparation was cancelled")));
        }
    }

    #[tokio::test]
    async fn parar_durante_publicacion_descarta_la_pendiente_y_no_aplica() {
        for confirmar_primero in [true, false] {
            let server = MockServer::start().await;
            mock_discord(&server).await;
            let publicando = Arc::new(tokio::sync::Notify::new());
            let aviso = publicando.clone();
            Mock::given(method("POST"))
                .and(path("/api/v10/channels/10/messages"))
                .respond_with(move |_: &wiremock::Request| {
                    aviso.notify_one();
                    ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({"id": "600"}))
                        .set_delay(Duration::from_millis(500))
                })
                .with_priority(1)
                .up_to_n_times(1)
                .mount(&server)
                .await;
            let (mut c, _) = conversador(
                &server,
                agente_con_orden("parar-publicacion", PROPUESTA_OK),
                LIMITE_AGENTE,
            )
            .await;
            let aplicadas = aplicador_falso(&mut c);
            let e = entrada(1, true);
            let activa = c.coord.registrar(&e);
            let propuesta: Propuesta = serde_json::from_value(serde_json::json!({
                "resumen": "Create a role",
                "acciones": [{"herramienta": "crear_rol", "args": {"nombre": "Example"},
                    "descripcion": "Create a role"}]
            }))
            .unwrap();
            // Una pendiente previa de la misma orden tampoco debe sobrevivir.
            c.coord
                .guardar_pendiente((555, 10, 1), propuesta.clone(), 599);
            let trabajo = {
                let c = c.clone();
                tokio::spawn(async move {
                    c.publicar_propuesta(
                        &e,
                        &ajustes_ordenes(confirmar_primero),
                        crate::asistente::EventoPropuesta {
                            propuesta,
                            validacion: crate::propuesta::Validacion {
                                cambios: Vec::new(),
                                errores: Vec::new(),
                            },
                        },
                        "",
                        "en",
                        Instant::now(),
                        &activa.parada,
                    )
                    .await;
                })
            };
            tokio::time::timeout(Duration::from_secs(30), publicando.notified())
                .await
                .unwrap();
            assert!(!trabajo.is_finished());
            assert_eq!(
                c.atender(confirmar(2, "stop"), &ajustes_ordenes(true))
                    .await,
                Resultado::Ignorado
            );
            assert_eq!(
                c.atender(confirmar(1, "stop"), &ajustes_ordenes(true))
                    .await,
                Resultado::Respondido
            );
            assert!(matches!(
                c.coord.sacar_pendiente((555, 10, 1)),
                EstadoPendiente::Ninguna
            ));
            tokio::time::timeout(Duration::from_secs(30), trabajo)
                .await
                .unwrap()
                .unwrap();
            assert!(matches!(
                c.coord.sacar_pendiente((555, 10, 1)),
                EstadoPendiente::Ninguna
            ));
            assert_eq!(
                c.atender(confirmar(1, "yes"), &ajustes_ordenes(true)).await,
                Resultado::Ignorado
            );
            assert!(aplicadas.lock().unwrap().is_empty());
            let mensajes = textos(&envios(&server).await);
            assert!(
                mensajes.last().unwrap().contains("no changes made"),
                "{mensajes:?}"
            );
            assert!(c.coord.activas.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn parar_mata_el_constructor_en_ejecucion() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let agente = agente_con_orden(
            "parar-proceso",
            &format!("touch \"$(dirname \"$0\")/preparando\"\nsleep 30\n{PROPUESTA_OK}"),
        );
        let marca = agente.parent().unwrap().join("preparando");
        let _ = std::fs::remove_file(&marca);
        let (c, _) = conversador(&server, agente, LIMITE_AGENTE).await;
        let trabajo = {
            let c = c.clone();
            tokio::spawn(async move { c.atender(entrada(1, true), &ajustes_ordenes(true)).await })
        };
        tokio::time::timeout(Duration::from_secs(30), async {
            while !marca.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        c.atender(confirmar(1, "detente"), &ajustes_ordenes(true))
            .await;
        tokio::time::timeout(Duration::from_secs(30), trabajo)
            .await
            .unwrap()
            .unwrap();
        let textos = textos(&envios(&server).await);
        assert_eq!(textos.len(), 3, "{textos:?}");
        assert!(textos.last().unwrap().contains("preparation was cancelled"));
        assert!(c.coord.activas.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn parar_durante_aplicacion_termina_la_actual_y_no_inicia_las_siguientes() {
        for confirmar_primero in [true, false] {
            let server = MockServer::start().await;
            mock_discord(&server).await;
            let (mut c, logs) = conversador(
                &server,
                agente_con_orden(
                    &format!("parar-aplicacion-{confirmar_primero}"),
                    PROPUESTA_OK,
                ),
                LIMITE_AGENTE,
            )
            .await;
            let iniciada = Arc::new(tokio::sync::Notify::new());
            let terminar = Arc::new(tokio::sync::Notify::new());
            let realizadas = Arc::new(AtomicUsize::new(0));
            let (i, t, r) = (iniciada.clone(), terminar.clone(), realizadas.clone());
            c.ordenes.aplicar = Arc::new(move |p, cancelar, _| {
                let (i, t, r) = (i.clone(), t.clone(), r.clone());
                Box::pin(async move {
                    let mut resultados = Vec::new();
                    for (indice, a) in p.acciones.iter().enumerate() {
                        if cancelar.load(Ordering::SeqCst) {
                            break;
                        }
                        i.notify_one();
                        t.notified().await;
                        r.fetch_add(1, Ordering::SeqCst);
                        resultados.push(ResultadoAccion {
                            indice,
                            herramienta: a.herramienta.clone(),
                            descripcion: a.descripcion.clone(),
                            estado: EstadoAccion::Ok,
                            mensaje: "ok".into(),
                        });
                    }
                    Ok(ResumenPropuesta::de(p.acciones.len(), resultados))
                })
            });
            // Dos acciones pendientes: mismo ejecutor tanto con «sí» como con aplicación directa.
            let mut p: Propuesta = serde_json::from_value(serde_json::json!({
                "resumen": "Two roles",
                "acciones": [
                    {"herramienta": "crear_rol", "args": {"nombre": "Alpha"}, "descripcion": "Alpha"},
                    {"herramienta": "crear_rol", "args": {"nombre": "Beta"}, "descripcion": "Beta"}
                ]
            })).unwrap();
            p = con_servidor(&p, "555");
            let trabajo = {
                let c = c.clone();
                tokio::spawn(async move {
                    let e = confirmar(1, "yes");
                    if confirmar_primero {
                        c.coord.guardar_pendiente((555, 10, 1), p, 600);
                        c.atender(e, &ajustes_ordenes(true)).await;
                    } else {
                        let ev = crate::asistente::EventoPropuesta {
                            propuesta: p,
                            validacion: crate::propuesta::Validacion {
                                cambios: Vec::new(),
                                errores: Vec::new(),
                            },
                        };
                        let activa = c.coord.registrar(&e);
                        c.publicar_propuesta(
                            &e,
                            &ajustes_ordenes(false),
                            ev,
                            "",
                            "en",
                            Instant::now(),
                            &activa.parada,
                        )
                        .await;
                    }
                })
            };
            tokio::time::timeout(Duration::from_secs(30), iniciada.notified())
                .await
                .unwrap();
            assert_eq!(
                c.atender(confirmar(2, "para"), &ajustes_ordenes(true))
                    .await,
                Resultado::Ignorado
            );
            let mut ajeno = confirmar(1, "stop");
            ajeno.msg.canal_id += 1;
            c.atender(ajeno, &ajustes_ordenes(true)).await;
            assert!(!c
                .coord
                .activas
                .lock()
                .unwrap()
                .values()
                .next()
                .unwrap()
                .cancelar
                .load(Ordering::SeqCst));
            c.atender(confirmar(1, "stop"), &ajustes_ordenes(true))
                .await;
            assert_eq!(realizadas.load(Ordering::SeqCst), 0);
            assert!(!trabajo.is_finished());
            terminar.notify_one();
            tokio::time::timeout(Duration::from_secs(30), trabajo)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(realizadas.load(Ordering::SeqCst), 1);
            let textos = textos(&envios(&server).await);
            assert!(
                textos
                    .last()
                    .unwrap()
                    .contains("Done: 1 change, 0 with errors"),
                "{textos:?}"
            );
            assert!(textos
                .last()
                .unwrap()
                .contains("1 actions were not attempted"));
            assert!(logs
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("1 not attempted")));
            assert!(!c.coord.esta_aplicando(555));
            assert!(c.coord.activas.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn el_si_del_autor_aplica_la_propuesta_una_sola_vez() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, logs) = conversador(
            &server,
            agente_con_orden("conf-aplica", PROPUESTA_OK),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        let antes = con_propuesta_pendiente(&c, &server).await;
        assert!(aplicadas.lock().unwrap().is_empty());

        let r = c.atender(confirmar(1, "Sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Respondido);
        {
            let a = aplicadas.lock().unwrap();
            assert_eq!(a.len(), 1);
            assert_eq!(a[0].acciones[0].herramienta, "crear_rol");
            assert_eq!(a[0].acciones[0].args["guild_id"], "555");
        }
        let env = envios(&server).await;
        let t = textos(&env);
        assert_eq!(t.len(), antes + 1, "{t:?}");
        assert_eq!(t[antes], "Done: 1 change, 0 with errors");
        assert_eq!(env[antes]["message_reference"]["message_id"], "700");

        // Ya aplicada: un segundo «sí» no hace nada.
        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert_eq!(aplicadas.lock().unwrap().len(), 1);
        assert_eq!(envios(&server).await.len(), antes + 1);
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("[ORDER] Applied the proposal of Ana")));
    }

    #[tokio::test]
    async fn el_si_de_otra_persona_no_hace_nada() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, _) = conversador(
            &server,
            agente_con_orden("conf-otro", PROPUESTA_OK),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        let antes = con_propuesta_pendiente(&c, &server).await;

        // Sin mención y con ella (respuesta al bot): se ignora igual.
        let r = c.atender(confirmar(2, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        let mut con_mencion = confirmar(2, "yes");
        con_mencion.msg.menciones = vec![BOT];
        con_mencion.msg.responde_a_autor = Some(BOT);
        let r = c.atender(con_mencion, &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert!(aplicadas.lock().unwrap().is_empty());
        assert_eq!(envios(&server).await.len(), antes);

        // La propuesta sigue esperando a su autor.
        c.atender(confirmar(1, "ok"), &ajustes_ordenes(true)).await;
        assert_eq!(aplicadas.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn una_propuesta_caducada_no_se_aplica() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, _) = conversador(
            &server,
            agente_con_orden("conf-caduca", PROPUESTA_OK),
            LIMITE_AGENTE,
        )
        .await;
        c.coord = Arc::new(Coordinador::con_caducidad(3, Duration::from_millis(300)));
        let aplicadas = aplicador_falso(&mut c);
        let antes = con_propuesta_pendiente(&c, &server).await;
        tokio::time::sleep(Duration::from_millis(400)).await;

        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert!(aplicadas.lock().unwrap().is_empty());
        assert_eq!(envios(&server).await.len(), antes);
        // Y ya no queda nada que confirmar.
        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert!(aplicadas.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn cancelar_descarta_la_propuesta() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, _) = conversador(
            &server,
            agente_con_orden("conf-cancela", PROPUESTA_OK),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        let antes = con_propuesta_pendiente(&c, &server).await;

        let r = c
            .atender(confirmar(1, "cancelar"), &ajustes_ordenes(true))
            .await;
        assert_eq!(r, Resultado::Respondido);
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), antes + 1);
        assert_eq!(t[antes], "Proposal discarded");

        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert!(aplicadas.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sin_confirmacion_se_aplica_directamente_tras_prepararla() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, _) = conversador(
            &server,
            agente_con_orden("conf-directa", PROPUESTA_OK),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        c.atender(entrada(1, true), &ajustes_ordenes(false)).await;
        assert_eq!(aplicadas.lock().unwrap().len(), 1);
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 4, "{t:?}");
        assert!(!t[2].contains("Reply **yes**"));
        assert_eq!(t[3], "Done: 1 change, 0 with errors");
        // Nada queda pendiente.
        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(false)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert_eq!(aplicadas.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn mientras_se_aplica_no_se_acepta_otra_orden_en_el_servidor() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let agente = agente_con_orden("conf-ocupado", PROPUESTA_OK);
        let dir = agente.parent().unwrap().to_path_buf();
        let (mut c, _) = conversador(&server, agente, LIMITE_AGENTE).await;
        let aplicadas = aplicador_falso(&mut c);
        let antes = con_propuesta_pendiente(&c, &server).await;
        let _ = std::fs::remove_file(dir.join("stdin.txt"));

        let guardia = c.coord.tomar_aplicacion(555).expect("libre");
        // Otra orden: se rechaza sin lanzar el constructor.
        let otra = entrada(3, true);
        let varios = GuildSettings {
            chat_ordenes_usuarios: vec!["1".into(), "3".into()],
            ..ajustes_ordenes(true)
        };
        c.atender(otra, &varios).await;
        // Un «sí» mientras tanto avisa y la propuesta sigue pendiente.
        c.atender(confirmar(1, "sí"), &varios).await;
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), antes + 3, "{t:?}");
        assert_eq!(t[antes], "Voy a prepararlo.");
        assert_eq!(
            t[antes + 1],
            "I could not prepare the proposal: A proposal is being applied in this server"
        );
        assert_eq!(t[antes + 2], "A proposal is being applied in this server");
        assert!(!dir.join("stdin.txt").exists());
        assert!(aplicadas.lock().unwrap().is_empty());

        drop(guardia);
        c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(aplicadas.lock().unwrap().len(), 1);
    }

    #[test]
    fn el_resultado_cuenta_y_lista_los_errores() {
        let r = |i: usize, estado: EstadoAccion, m: &str| ResultadoAccion {
            indice: i,
            herramienta: "crear_rol".into(),
            descripcion: format!("Create {i}"),
            estado,
            mensaje: m.into(),
        };
        let resumen = ResumenPropuesta::de(
            3,
            vec![
                r(0, EstadoAccion::Ok, "hecho"),
                r(1, EstadoAccion::Error, "Missing permission"),
                r(2, EstadoAccion::Omitida, "No role named X"),
            ],
        );
        let t = texto_resultado(&resumen, "en");
        assert_eq!(
            t,
            "Done: 1 change, 2 with errors\n• Create 1: Missing permission\n• Create 2: No role named X"
        );
        let es = texto_resultado(&resumen, "es");
        assert!(es.starts_with("Hecho: 1 cambio, 2 con error\n"), "{es}");
    }

    #[test]
    fn el_texto_de_la_propuesta_se_corta_con_y_n_cambios_mas() {
        use crate::asistente::EventoPropuesta;
        use crate::propuesta::{Propuesta, Validacion};
        let ev = EventoPropuesta {
            propuesta: Propuesta {
                resumen: "Resumen".into(),
                acciones: Vec::new(),
            },
            validacion: Validacion {
                cambios: (0..10).map(|i| format!("Cambio número {i:02}")).collect(),
                errores: Vec::new(),
            },
        };
        let t = texto_propuesta(&ev, false, "en", 80);
        assert!(t.chars().count() <= 80 + 40, "{t}");
        assert!(t.contains("• Cambio número 00"));
        assert!(t.ends_with("more changes"), "{t}");
        assert!(!t.contains("Cambio número 09"));
        let es = texto_propuesta(&ev, true, "es", 80);
        assert!(es.contains(" cambios más"), "{es}");
        assert!(es.ends_with("Responde **sí** en los próximos 5 minutos para aplicarla"));
        // Si cabe todo, no hay «más».
        let t = texto_propuesta(&ev, false, "en", 1800);
        assert!(!t.contains("more changes") && t.contains("Cambio número 09"));
    }

    #[tokio::test]
    async fn un_error_del_agente_no_responde_y_queda_en_logs() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, logs) = conversador(
            &server,
            agente_falso("sesion", "echo 'Please run /login' >&2; exit 1"),
            LIMITE_AGENTE,
        )
        .await;
        let r = c.atender(entrada(1, true), &ajustes()).await;
        assert!(
            matches!(&r, Resultado::Error(m) if m.contains("not signed in")),
            "{r:?}"
        );
        assert!(envios(&server).await.is_empty());
        let logs = logs.lock().unwrap();
        assert!(logs[0].starts_with("[WARN]") && logs[0].contains("not signed in"));
    }

    #[tokio::test]
    async fn el_tiempo_agotado_no_responde_y_queda_en_logs() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, logs) = conversador(
            &server,
            agente_falso("lento", "sleep 30"),
            Duration::from_millis(300),
        )
        .await;
        let r = c.atender(entrada(1, true), &ajustes()).await;
        assert_eq!(
            r,
            Resultado::Error(crate::asistente::ERROR_TIEMPO_IA.into())
        );
        assert!(envios(&server).await.is_empty());
        assert!(logs.lock().unwrap()[0].contains(crate::asistente::ERROR_TIEMPO_IA));
    }

    #[tokio::test]
    async fn parte_las_respuestas_largas() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, _) = conversador(
            &server,
            agente_falso("largo", "head -c 4500 /dev/zero | tr '\\0' 'a'"),
            LIMITE_AGENTE,
        )
        .await;
        assert_eq!(
            c.atender(entrada(1, true), &ajustes()).await,
            Resultado::Respondido
        );
        let enviados = envios(&server).await;
        assert_eq!(enviados.len(), 3);
        assert!(enviados
            .iter()
            .all(|m| m["content"].as_str().unwrap().chars().count() <= 2000));
        // Solo el primero avisa al autor.
        assert_eq!(enviados[0]["allowed_mentions"]["replied_user"], true);
        assert_ne!(enviados[1]["allowed_mentions"]["replied_user"], true);
    }

    #[test]
    fn partir_prefiere_saltos_de_linea_y_espacios() {
        let t = format!("{}\n{}", "a".repeat(1500), "b".repeat(1500));
        let p = partir_mensaje(&t, 2000);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], "a".repeat(1500));
        assert_eq!(p[1], "b".repeat(1500));
        assert_eq!(partir_mensaje("corto", 2000), vec!["corto"]);
        assert!(partir_mensaje("   ", 2000).is_empty());
        let emoji = "😀".repeat(2500);
        assert!(partir_mensaje(&emoji, 2000)
            .iter()
            .all(|t| t.chars().count() <= 2000));
    }

    #[test]
    fn las_menciones_permitidas_solo_incluyen_al_autor() {
        let m = menciones_permitidas(7, true);
        assert!(m.parse.is_empty() && m.roles.is_empty());
        assert_eq!(m.users.len(), 1);
        assert_eq!(m.users[0].get(), 7);
    }

    #[tokio::test]
    async fn una_respuesta_a_la_vez_por_canal_y_tres_agentes_en_total() {
        let coord = Arc::new(Coordinador::default());
        let activos = Arc::new(AtomicUsize::new(0));
        let maximo = Arc::new(AtomicUsize::new(0));
        let mut tareas = Vec::new();
        // Seis canales distintos: como mucho 3 a la vez.
        for canal in 0..6u64 {
            let (c, a, m) = (coord.clone(), activos.clone(), maximo.clone());
            tareas.push(tokio::spawn(async move {
                let _t = c.turno(canal).await;
                let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(n, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(80)).await;
                a.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for t in tareas {
            t.await.unwrap();
        }
        assert_eq!(maximo.load(Ordering::SeqCst), MAX_AGENTES);

        // Mismo canal: nunca dos a la vez.
        let maximo = Arc::new(AtomicUsize::new(0));
        let mut tareas = Vec::new();
        for _ in 0..4 {
            let (c, a, m) = (coord.clone(), activos.clone(), maximo.clone());
            tareas.push(tokio::spawn(async move {
                let _t = c.turno(1).await;
                let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(n, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(30)).await;
                a.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for t in tareas {
            t.await.unwrap();
        }
        assert_eq!(maximo.load(Ordering::SeqCst), 1);
    }

    const PLAN_VALIDO: &str =
        "## Rol: Mods | color: #ff0000\n## Categoría: Staff\n- texto: general\n- texto: reglas\n";

    /// Sirve `cuerpo` en /files/plan.md y devuelve un mensaje con ese adjunto.
    async fn con_archivo(
        server: &MockServer,
        autor: u64,
        nombre: &str,
        cuerpo: Vec<u8>,
        tamano: u64,
    ) -> Entrada {
        // Una ruta por tamaño real, para poder servir varios archivos distintos.
        let ruta = format!("/files/{}/plan.md", cuerpo.len());
        Mock::given(method("GET"))
            .and(path(ruta.clone()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(cuerpo))
            .mount(server)
            .await;
        let mut e = entrada(autor, true);
        e.texto = "construye esto".into();
        e.adjuntos = vec![Adjunto {
            nombre: nombre.into(),
            url: format!("{}{ruta}", server.uri()),
            tamano,
        }];
        e
    }

    async fn descargas(server: &MockServer) -> usize {
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path().starts_with("/files/"))
            .count()
    }

