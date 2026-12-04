    #[tokio::test]
    async fn discord_coste_umbral_y_si_solo_del_autor_antes_de_ia() {
        for n in [29usize, 30, 31, 40, 41] {
            let server = MockServer::start().await;
            mock_discord(&server).await;
            let ruta = agente_falso(
                &format!("coste-{n}"),
                r#"echo x >> "$(dirname "$0")/llamadas"
echo '{}'"#,
            );
            let marca = ruta.with_file_name("llamadas");
            let _ = std::fs::remove_file(&marca);
            let (c, _) = conversador(&server, ruta, LIMITE_AGENTE).await;
            let c = Arc::new(c);
            let a = GuildSettings {
                ordenes_max_acciones: 100,
                ..ajustes_ordenes(true)
            };
            let plan = format!("## Category: Rooms\n- text: room-{{1..{n}}} | description: generate: short description\n");
            let e = con_archivo(&server, 1, "plan.md", plan.into_bytes(), 100).await;
            let tarea = {
                let c = c.clone();
                let a = a.clone();
                tokio::spawn(async move { c.atender(e, &a).await })
            };
            if n > 30 {
                tokio::time::timeout(Duration::from_secs(30), async {
                    while envios(&server).await.is_empty() {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap();
                let mensajes = textos(&envios(&server).await);
                assert_eq!(mensajes.len(), 1);
                assert!(
                    mensajes[0].contains(&format!("Generate {n} descriptions")),
                    "{mensajes:?}"
                );
                assert!(mensajes[0].contains(&format!("approximately {} AI calls", n.div_ceil(40))));
                assert!(!marca.exists(), "ninguna IA antes del sí");
                assert_eq!(c.atender(confirmar(2, "sí"), &a).await, Resultado::Ignorado);
                let mut otro_canal = confirmar(1, "sí");
                otro_canal.msg.canal_id = 11;
                assert!(c.confirmacion(&otro_canal, &a).await.is_none());
                assert!(!marca.exists());
                assert!(!tarea.is_finished());
                c.atender(confirmar(1, "sí"), &a).await;
            }
            tokio::time::timeout(Duration::from_secs(30), tarea)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                std::fs::read_to_string(&marca).unwrap().lines().count(),
                n.div_ceil(40)
            );
            let mensajes = textos(&envios(&server).await);
            assert_eq!(mensajes.len(), if n > 30 { 2 } else { 1 });
            // Confirmar el coste genera la propuesta; aplicar sigue requiriendo otro «sí».
            assert!(matches!(
                c.coord.sacar_pendiente((555, 10, 1)),
                EstadoPendiente::Vigente(_)
            ));
            assert!(c.coord.costes.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn discord_coste_no_parada_y_caducidad_no_llaman_ia() {
        for respuesta in ["no", "stop", "caduca"] {
            let server = MockServer::start().await;
            mock_discord(&server).await;
            let ruta = agente_falso(
                &format!("coste-{respuesta}"),
                r#"echo x >> "$(dirname "$0")/llamadas"
echo '{}'"#,
            );
            let marca = ruta.with_file_name("llamadas");
            let _ = std::fs::remove_file(&marca);
            let (mut c, _) = conversador(&server, ruta, LIMITE_AGENTE).await;
            if respuesta == "caduca" {
                c.coord = Arc::new(Coordinador::con_caducidad(3, Duration::from_millis(100)));
            }
            let c = Arc::new(c);
            let a = ajustes_ordenes(true);
            let plan = b"## Category: Rooms\n- text: room-{1..31} | description: generate: short\n";
            let e = con_archivo(&server, 1, "plan.md", plan.to_vec(), 100).await;
            let tarea = {
                let c = c.clone();
                let a = a.clone();
                tokio::spawn(async move { c.atender(e, &a).await })
            };
            tokio::time::timeout(Duration::from_secs(30), async {
                while envios(&server).await.is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            if respuesta != "caduca" {
                c.atender(confirmar(1, respuesta), &a).await;
            }
            tokio::time::timeout(Duration::from_secs(30), tarea)
                .await
                .unwrap()
                .unwrap();
            assert!(!marca.exists());
            assert!(c.coord.costes.lock().unwrap().is_empty());
            assert!(matches!(
                c.coord.sacar_pendiente((555, 10, 1)),
                EstadoPendiente::Ninguna
            ));
        }
    }

    #[tokio::test]
    async fn un_archivo_valido_se_compila_sin_ia_y_el_si_lo_aplica() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        // El agente fallaría si se lanzara: no debe usarse.
        let (mut c, logs) = conversador(
            &server,
            agente_falso("archivo-ok", "echo no-debe-usarse >&2; exit 1"),
            LIMITE_AGENTE,
        )
        .await;
        let aplicadas = aplicador_falso(&mut c);
        let e = con_archivo(
            &server,
            1,
            "Plan.MD",
            PLAN_VALIDO.as_bytes().to_vec(),
            PLAN_VALIDO.len() as u64,
        )
        .await;
        let r = c.atender(e, &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Respondido);
        let env = envios(&server).await;
        let t = textos(&env);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("• Roles to create: 1"), "{}", t[0]);
        assert!(t[0].contains("Reply **yes** within the next 5 minutes"));
        assert!(!t[0].contains("Warnings:"), "{}", t[0]);
        assert_eq!(env[0]["message_reference"]["message_id"], "500");
        assert!(aplicadas.lock().unwrap().is_empty());
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("[ORDER] File Plan.MD from Ana")));

        // El «sí» del mismo autor la aplica.
        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Respondido);
        {
            let a = aplicadas.lock().unwrap();
            assert_eq!(a.len(), 1);
            assert_eq!(a[0].acciones[0].herramienta, "crear_rol");
            assert_eq!(a[0].acciones[0].args["guild_id"], "555");
        }
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 2);
        assert!(t[1].starts_with("Done: "), "{}", t[1]);
    }

    #[tokio::test]
    async fn un_archivo_con_avisos_los_publica_con_su_linea() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, _) =
            conversador(&server, agente_falso("archivo-av", "exit 1"), LIMITE_AGENTE).await;
        let plan = "## Categoría: Staff | rareza: alta\n- texto: general\n";
        let e = con_archivo(&server, 1, "plan.txt", plan.as_bytes().to_vec(), 50).await;
        c.atender(e, &ajustes_ordenes(true)).await;
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("Warnings:\n⚠ Line 1:"), "{}", t[0]);
        assert!(t[0].contains("Reply **yes**"));
    }

    #[tokio::test]
    async fn un_archivo_sin_estructura_se_rechaza_con_el_enlace_al_manual() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, _) = conversador(
            &server,
            agente_falso("archivo-sin", "exit 1"),
            LIMITE_AGENTE,
        )
        .await;
        let libre = b"Quiero un servidor bonito con muchos canales.".to_vec();
        let e = con_archivo(&server, 1, "idea.md", libre, 45).await;
        c.atender(e, &ajustes_ordenes(true)).await;
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("no structure"), "{}", t[0]);
        assert!(t[0].contains(ENLACE_MANUAL), "{}", t[0]);
        // No queda nada pendiente.
        let r = c.atender(confirmar(1, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
    }

    #[tokio::test]
    async fn un_archivo_demasiado_grande_no_se_descarga_o_se_corta() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, _) =
            conversador(&server, agente_falso("archivo-gr", "exit 1"), LIMITE_AGENTE).await;
        let a = GuildSettings {
            chat_espera_s: 0,
            ..ajustes_ordenes(true)
        };
        // Tamaño declarado por Discord.
        let e = con_archivo(&server, 1, "plan.md", PLAN_VALIDO.into(), 300 * 1024).await;
        c.atender(e, &a).await;
        assert_eq!(descargas(&server).await, 0);
        // Declara poco pero el contenido real es grande.
        let grande = vec![b'a'; MAX_ARCHIVO + 1];
        let e = con_archivo(&server, 1, "plan.md", grande, 10).await;
        c.atender(e, &a).await;
        assert_eq!(descargas(&server).await, 1);
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 2, "{t:?}");
        for x in &t {
            assert!(x.contains("too large (the maximum is 200 KB)"), "{x}");
        }
    }

    #[tokio::test]
    async fn un_autor_sin_ordenes_no_puede_construir_desde_un_archivo() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (mut c, _) =
            conversador(&server, agente_falso("archivo-no", "exit 1"), LIMITE_AGENTE).await;
        let aplicadas = aplicador_falso(&mut c);
        let e = con_archivo(&server, 2, "plan.md", PLAN_VALIDO.into(), 90).await;
        // Autor fuera de la lista, y órdenes desactivadas para el autor 1.
        c.atender(e, &ajustes_ordenes(true)).await;
        let e = con_archivo(&server, 1, "plan.md", PLAN_VALIDO.into(), 90).await;
        c.atender(e, &ajustes()).await;
        assert_eq!(descargas(&server).await, 0);
        let t = textos(&envios(&server).await);
        assert_eq!(t.len(), 2, "{t:?}");
        for x in &t {
            assert!(x.contains("not allowed to give orders"), "{x}");
        }
        let r = c.atender(confirmar(2, "sí"), &ajustes_ordenes(true)).await;
        assert_eq!(r, Resultado::Ignorado);
        assert!(aplicadas.lock().unwrap().is_empty());
    }

    // ---- Modo personaje, silencio y conversación continua ----

    #[tokio::test]
    async fn personaje_callado_no_publica_nada() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let (c, logs) = conversador(
            &server,
            agente_falso("silencio", "echo '[SILENCIO]'"),
            LIMITE_AGENTE,
        )
        .await;
        let r = c.atender(entrada(1, true), &ajustes()).await;
        assert_eq!(r, Resultado::Respondido);
        assert!(textos(&envios(&server).await).is_empty());
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("stay silent")));
    }

    #[tokio::test]
    async fn la_conversacion_continua_se_guarda_y_se_reanuda() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let ruta = agente_falso(
            "sesion",
            r#"echo "$@" >> "$(dirname "$0")/argumentos"
echo '{"type":"step_start","sessionID":"ses_42"}'
echo '{"type":"text","sessionID":"ses_42","part":{"text":"Jawohl."}}'"#,
        );
        let registro = ruta.with_file_name("argumentos");
        let _ = std::fs::remove_file(&registro);
        let (c, _) = conversador(&server, ruta, LIMITE_AGENTE).await;
        let a = GuildSettings {
            chat_espera_s: 0,
            chat_agente: "opencode".into(),
            ..ajustes()
        };
        for autor in [1, 2] {
            assert_eq!(
                c.atender(entrada(autor, true), &a).await,
                Resultado::Respondido
            );
        }
        let llamadas = std::fs::read_to_string(&registro).unwrap();
        let lineas: Vec<&str> = llamadas.lines().collect();
        assert_eq!(lineas.len(), 2);
        assert!(
            !lineas[0].contains("--session"),
            "la primera empieza una sesión"
        );
        assert!(
            lineas[1].contains("--session ses_42"),
            "la segunda la reanuda"
        );
        assert_eq!(textos(&envios(&server).await), vec!["Jawohl.", "Jawohl."]);
        let pool = c.pool.as_ref().unwrap();
        let guardada = crate::db::leer_sesion_chat(pool, &BOT.to_string(), "555")
            .await
            .unwrap();
        assert!(guardada.is_some_and(|(_, id)| id == "ses_42"));
    }

    #[tokio::test]
    async fn una_sesion_perdida_empieza_otra_y_sin_continua_no_se_guarda() {
        let server = MockServer::start().await;
        mock_discord(&server).await;
        let ruta = agente_falso(
            "perdida",
            r#"case "$*" in *--session\ vieja*) echo 'Session not found' >&2; exit 1;; esac
echo '{"type":"text","sessionID":"ses_nueva","part":{"text":"Hola."}}'"#,
        );
        let (c, logs) = conversador(&server, ruta, LIMITE_AGENTE).await;
        let pool = c.pool.clone().unwrap();
        let (bot, guild) = (BOT.to_string(), "555".to_string());
        crate::db::guardar_sesion_chat(&pool, &bot, &guild, "opencode", "vieja")
            .await
            .unwrap();
        let a = GuildSettings {
            chat_espera_s: 0,
            chat_agente: "opencode".into(),
            ..ajustes()
        };
        assert_eq!(c.atender(entrada(1, true), &a).await, Resultado::Respondido);
        assert_eq!(textos(&envios(&server).await), vec!["Hola."]);
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("starting a new one")));
        let ahora = crate::db::leer_sesion_chat(&pool, &bot, &guild)
            .await
            .unwrap();
        assert_eq!(ahora.map(|(_, id)| id).as_deref(), Some("ses_nueva"));
        // Con la conversación continua apagada no se toca la sesión guardada.
        crate::db::borrar_sesion_chat(&pool, &bot, &guild)
            .await
            .unwrap();
        let sin = GuildSettings {
            chat_sesion_continua: false,
            ..a
        };
        c.atender(entrada(2, true), &sin).await;
        assert!(crate::db::leer_sesion_chat(&pool, &bot, &guild)
            .await
            .unwrap()
            .is_none());
    }
