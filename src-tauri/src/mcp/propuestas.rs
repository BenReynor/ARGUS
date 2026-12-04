use super::*;

impl ArgusMcp {
    /// Ejecuta una herramienta de escritura por nombre con la misma lógica que
    /// el MCP (permisos, jerarquía y mensajes). Rechaza nombres desconocidos,
    /// herramientas de lectura y argumentos inválidos.
    pub async fn ejecutar_accion(
        &self,
        nombre: &str,
        args: serde_json::Value,
    ) -> Result<String, String> {
        let r = self.despachar_accion(nombre, args).await;
        self.salida(r)
    }

    /// Ejecuta una propuesta en orden seguro. Los nombres de roles, categorías y
    /// canales se resuelven a IDs con lo que ya existe o se ha creado antes. Una
    /// acción que falla no detiene las demás; una cuya referencia no se resuelve
    /// se marca como omitida.
    pub async fn ejecutar_propuesta(
        &self,
        propuesta: &Propuesta,
    ) -> Result<Vec<ResultadoAccion>, String> {
        let cancelar = AtomicBool::new(false);
        Ok(self
            .ejecutar_propuesta_con(propuesta, &cancelar, &mut |_, _| {})
            .await?
            .resultados)
    }

    /// Como `ejecutar_propuesta`, avisando de cada acción en cuanto termina
    /// (`avance(total, resultado)`) y parando antes de la siguiente si `cancelar`
    /// se activa.
    pub async fn ejecutar_propuesta_con(
        &self,
        propuesta: &Propuesta,
        cancelar: &AtomicBool,
        avance: &mut (dyn FnMut(usize, &ResultadoAccion) + Send),
    ) -> Result<ResumenPropuesta, String> {
        self.ejecutar_propuesta_reanudable(propuesta, cancelar, avance, &[])
            .await
    }

    /// Reanuda la misma propuesta conservando únicamente las acciones exitosas.
    pub async fn ejecutar_propuesta_reanudable(
        &self,
        propuesta: &Propuesta,
        cancelar: &AtomicBool,
        avance: &mut (dyn FnMut(usize, &ResultadoAccion) + Send),
        anteriores: &[ResultadoAccion],
    ) -> Result<ResumenPropuesta, String> {
        // El servidor de la propuesta (la app pone su `guild_id` en cada
        // acción); si no lo trae, el servidor activo del MCP.
        let de_la_propuesta = propuesta
            .acciones
            .iter()
            .find_map(|a| a.args.get("guild_id").and_then(serde_json::Value::as_str));
        self.preparar().await?;
        let mut config = { self.state.config.lock().unwrap().clone() };
        let gid = de_la_propuesta
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_owned)
            .or_else(|| config.active_guild_id.clone())
            .ok_or_else(|| SIN_SERVIDOR.to_string())?;
        if self.contexto_fijado && config.active_guild_id.as_deref() != Some(gid.as_str()) {
            return Err("The proposal does not match the selected server".to_string());
        }
        if propuesta.acciones.iter().any(|a| {
            a.args
                .get("guild_id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|g| g != gid)
        }) {
            return Err("All actions must target the same server".to_string());
        }
        if propuesta
            .acciones
            .iter()
            .any(|a| a.herramienta == "elegir_servidor")
        {
            return Err("A proposal cannot change its server".to_string());
        }
        config.active_guild_id = Some(gid.clone());
        let estado_fijado = AppState::new();
        *estado_fijado.config.lock().unwrap() = config;
        let bot = estado_fijado
            .get_active_bot()
            .ok_or_else(|| SIN_BOT.to_string())?;
        let id = crate::operaciones::iniciar(&self.pool, &bot.id, &gid, propuesta)
            .await
            .map_err(|e| e.to_string())?;
        let fijado = Self {
            pool: self.pool.clone(),
            state: Arc::new(estado_fijado),
            base_url: self.base_url.clone(),
            contexto_fijado: true,
            conectores: None,
        };
        let resultado = fijado
            .ejecutar_propuesta_registrada(propuesta, cancelar, avance, anteriores, &gid, &id)
            .await;
        let preparacion = resultado
            .as_ref()
            .err()
            .map(|e| crate::operaciones::motivo_seguro(e));
        let inciertas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM operation_steps WHERE operation_id=? AND status = 'unverified' AND reason LIKE '%timed out%'")
            .bind(&id).fetch_one(&self.pool).await.map_err(|e| e.to_string())?;
        let (estado, razon) = match &resultado {
            Err(_) => (crate::operaciones::FAILED, preparacion.as_deref().unwrap()),
            Ok(r) if inciertas > 0 && r.hechas == 0 => (
                crate::operaciones::UNVERIFIED,
                "The outcome of a timed-out creation is unknown",
            ),
            Ok(r) if r.hechas > 0 && (r.fallidas > 0 || r.omitidas > 0 || r.canceladas > 0) => (
                crate::operaciones::PARTIAL,
                "Some actions were accepted; others were not completed",
            ),
            Ok(r) if r.fallidas > 0 => (
                crate::operaciones::FAILED,
                "No actions were accepted; at least one failed",
            ),
            Ok(r) if r.canceladas > 0 => (
                "cancelled",
                "Operation stopped before all steps were attempted",
            ),
            Ok(r) if r.omitidas > 0 => ("skipped", "No actions could be attempted"),
            Ok(_) => {
                let pendientes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM operation_steps WHERE operation_id=? AND status != 'correct'")
                    .bind(&id).fetch_one(&self.pool).await.map_err(|e| e.to_string())?;
                if pendientes == 0 {
                    (crate::operaciones::CORRECT, "All results verified")
                } else {
                    (
                        crate::operaciones::UNVERIFIED,
                        "Some results have not been verified",
                    )
                }
            }
        };
        crate::operaciones::terminar(&self.pool, &id, estado, razon)
            .await
            .map_err(|e| e.to_string())?;
        resultado.map(|mut resumen| {
            resumen.operation_id = Some(id);
            resumen.operation_status = Some(estado.to_string());
            resumen
        })
    }

    async fn ejecutar_propuesta_registrada(
        &self,
        propuesta: &Propuesta,
        cancelar: &AtomicBool,
        avance: &mut (dyn FnMut(usize, &ResultadoAccion) + Send),
        anteriores: &[ResultadoAccion],
        gid: &str,
        id: &str,
    ) -> Result<ResumenPropuesta, String> {
        let roles = commands::leer_roles(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let canales = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let mut nombres = Nombres::desde(&roles, &canales);
        nombres.olvidar_nombres_creados(propuesta);
        if propuesta.acciones.iter().any(|a| {
            a.herramienta == "crear_canal"
                && a.args["permisos"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|p| p["tipo"] == "miembro"))
        }) {
            let miembros = commands::leer_miembros(&self.state, &gid, self.url()).await?;
            nombres.registrar_miembros(&miembros);
        }
        let total = propuesta.acciones.len();
        let mut resultados = Vec::new();
        // `indice` es la posición original de la acción: la app empareja así
        // cada resultado con su fila aunque el orden de ejecución sea otro.
        for indice in orden_de_ejecucion(propuesta) {
            let a = &propuesta.acciones[indice];
            if cancelar.load(Ordering::SeqCst) {
                break;
            }
            crate::operaciones::paso(&self.pool, id, indice, "in_progress", None)
                .await
                .map_err(|e| e.to_string())?;
            let mut argumentos_resueltos = None;
            let previo = anteriores.iter().find(|r| {
                r.indice == indice && r.herramienta == a.herramienta && r.estado == EstadoAccion::Ok
            });
            let (estado, mensaje) = match nombres.resolver_args(&a.herramienta, &a.args) {
                Err(e) => (EstadoAccion::Omitida, e),
                Ok(args) => {
                    argumentos_resueltos = Some(args.clone());
                    match if let Some(previo) = previo {
                        Ok(previo.mensaje.clone())
                    } else if a.herramienta == "aplicar_restauracion" {
                        match args_de::<ApplyRestoreParams>(&a.herramienta, args.clone()) {
                            Ok(p) => self
                                .aplicar_restauracion_con(&p, cancelar)
                                .await
                                .and_then(|s| serde_json::to_string(&s).map_err(|e| e.to_string())),
                            Err(e) => Err(e),
                        }
                    } else {
                        self.ejecutar_accion(&a.herramienta, args.clone()).await
                    } {
                        Ok(salida) => {
                            nombres.registrar_creado(&a.herramienta, &args, &salida);
                            (EstadoAccion::Ok, salida)
                        }
                        Err(e) => (EstadoAccion::Error, e),
                    }
                }
            };
            let r = ResultadoAccion {
                indice,
                herramienta: a.herramienta.clone(),
                descripcion: a.descripcion.clone(),
                estado,
                mensaje,
            };
            let motivo = crate::operaciones::motivo_seguro(&r.mensaje);
            let (status, reason) = match r.estado {
                EstadoAccion::Ok => (
                    crate::operaciones::UNVERIFIED,
                    "Discord accepted the action; the result has not been verified",
                ),
                EstadoAccion::Error
                    if a.herramienta == "crear_canal"
                        && r.mensaje.contains("create request timed out") =>
                {
                    (crate::operaciones::UNVERIFIED, motivo.as_str())
                }
                EstadoAccion::Error => (crate::operaciones::FAILED, motivo.as_str()),
                EstadoAccion::Omitida => ("skipped", "A required reference could not be resolved"),
            };
            crate::operaciones::paso(&self.pool, id, indice, status, Some(reason))
                .await
                .map_err(|e| e.to_string())?;
            if r.estado == EstadoAccion::Ok
                && matches!(a.herramienta.as_str(), "crear_canal" | "editar_canal")
            {
                crate::operaciones::iniciar_verificacion(&self.pool, id, indice)
                    .await
                    .map_err(|e| e.to_string())?;
                let verification = async {
                    let output: serde_json::Value = serde_json::from_str(&r.mensaje)
                        .map_err(|_| "Discord returned an unreadable channel".to_string())?;
                    let expected = &output["canal"];
                    let channel_id = expected["id"]
                        .as_str()
                        .ok_or("Discord did not return a channel ID")?;
                    let token = commands::token_del_bot_activo(&self.state)?;
                    let actual =
                        crate::discord::read_channel(&token, self.url(), channel_id).await?;
                    let actual = canal_json(&actual);
                    if let Some(args) = &argumentos_resueltos {
                        for (argument, field) in [
                            ("nombre", "nombre"),
                            ("categoria_id", "categoria_id"),
                            ("tema", "tema"),
                        ] {
                            if let Some(value) = args.get(argument).filter(|v| !v.is_null()) {
                                let desired =
                                    if argument == "categoria_id" && value.as_str() == Some("") {
                                        &serde_json::Value::Null
                                    } else {
                                        value
                                    };
                                if &actual[field] != desired {
                                    return Err(format!(
                                        "Discord does not reflect the requested field: {field}"
                                    ));
                                }
                            }
                        }
                    }
                    if a.herramienta == "crear_canal" {
                        // The created channel must be of the requested type, not
                        // only match what Discord said it accepted.
                        let pedido = argumentos_resueltos
                            .as_ref()
                            .and_then(|args| args.get("tipo"))
                            .and_then(|v| v.as_str());
                        let codigo = codigo_tipo_canal(pedido)?;
                        if actual["tipo"] != tipo_de_canal(codigo) {
                            return Err(
                                "Discord does not reflect the requested field: tipo".to_string()
                            );
                        }
                    }
                    for field in ["id", "nombre", "tipo", "categoria_id", "tema", "posicion"] {
                        if actual[field] != expected[field] {
                            return Err(format!(
                                "Discord does not reflect the channel field: {field}"
                            ));
                        }
                    }
                    Ok::<(), String>(())
                }
                .await;
                match verification {
                    Ok(()) => crate::operaciones::confirmar_verificacion(&self.pool, id, indice)
                        .await
                        .map_err(|e| e.to_string())?,
                    Err(e) => crate::operaciones::paso(
                        &self.pool,
                        id,
                        indice,
                        crate::operaciones::UNVERIFIED,
                        Some(&self.limpiar(e)),
                    )
                    .await
                    .map_err(|e| e.to_string())?,
                }
            }
            if r.estado == EstadoAccion::Ok
                && matches!(
                    a.herramienta.as_str(),
                    "crear_rol"
                        | "editar_rol"
                        | "ordenar_roles"
                        | "permiso_canal"
                        | "quitar_permiso_canal"
                )
            {
                crate::operaciones::iniciar_verificacion(&self.pool, id, indice)
                    .await
                    .map_err(|e| e.to_string())?;
                let verification = async {
                    let args = argumentos_resueltos
                        .as_ref()
                        .ok_or("Missing action arguments")?;
                    match a.herramienta.as_str() {
                        "crear_rol" | "editar_rol" => {
                            let output: serde_json::Value = serde_json::from_str(&r.mensaje)
                                .map_err(|_| "Discord returned an unreadable role")?;
                            let expected = &output["rol"];
                            let role_id = expected["id"]
                                .as_str()
                                .ok_or("Discord did not return a role ID")?;
                            let roles = commands::leer_roles(&self.state, gid, self.url())
                                .await
                                .map_err(|e| self.limpiar(e))?;
                            let role = roles
                                .iter()
                                .find(|role| role.id == role_id)
                                .ok_or("Discord did not return the role")?;
                            let actual = rol_json(role);
                            for field in ["nombre", "color", "permisos_bits", "posicion"] {
                                if actual[field] != expected[field] {
                                    return Err(format!(
                                        "Discord does not reflect the role field: {field}"
                                    ));
                                }
                            }
                            if let Some(name) = args.get("nombre").and_then(|v| v.as_str()) {
                                if role.name != name {
                                    return Err(
                                        "Discord does not reflect the requested role name".into()
                                    );
                                }
                            }
                            if let Some(value) = args.get("color").filter(|v| !v.is_null()) {
                                let color: ColorParam = serde_json::from_value(value.clone())
                                    .map_err(|e| e.to_string())?;
                                if role.color != color.a_u32()? {
                                    return Err(
                                        "Discord does not reflect the requested role color".into(),
                                    );
                                }
                            }
                            if let Some(value) = args.get("permisos").filter(|v| !v.is_null()) {
                                let permissions: PermisosParam =
                                    serde_json::from_value(value.clone())
                                        .map_err(|e| e.to_string())?;
                                if role.permissions != permissions.a_bits()? {
                                    return Err(
                                        "Discord does not reflect the requested role permissions"
                                            .into(),
                                    );
                                }
                            }
                        }
                        "ordenar_roles" => {
                            let p: OrdenarParams = args_de(&a.herramienta, args.clone())?;
                            let roles = commands::leer_roles(&self.state, gid, self.url())
                                .await
                                .map_err(|e| self.limpiar(e))?;
                            for position in p.posiciones {
                                if !roles.iter().any(|role| {
                                    role.id == position.id
                                        && role.position >= 0
                                        && role.position as u64 == position.posicion
                                }) {
                                    return Err(
                                        "Discord does not reflect the requested role position"
                                            .into(),
                                    );
                                }
                            }
                        }
                        _ => {
                            let channel_id =
                                args["channel_id"].as_str().ok_or("Missing channel ID")?;
                            let target_id =
                                args["target_id"].as_str().ok_or("Missing target ID")?;
                            let kind = tipo_de_overwrite(
                                args["tipo"].as_str().ok_or("Missing overwrite type")?,
                            )?;
                            let token = commands::token_del_bot_activo(&self.state)?;
                            let channel =
                                crate::discord::read_channel(&token, self.url(), channel_id)
                                    .await?;
                            let overwrites = channel
                                .overwrites
                                .as_ref()
                                .ok_or("Discord did not return channel overwrites")?;
                            let actual = overwrites
                                .iter()
                                .find(|o| o.id == target_id && o.type_ == kind);
                            if a.herramienta == "quitar_permiso_canal" {
                                if actual.is_some() {
                                    return Err(
                                        "Discord still reports the channel overwrite".into()
                                    );
                                }
                            } else {
                                let p: PermisoCanalParams = args_de(&a.herramienta, args.clone())?;
                                let allow =
                                    bits_opcionales(&p.permitir)?.unwrap_or_else(|| "0".into());
                                let deny =
                                    bits_opcionales(&p.denegar)?.unwrap_or_else(|| "0".into());
                                if !actual.is_some_and(|o| o.allow == allow && o.deny == deny) {
                                    return Err(
                                        "Discord does not reflect the requested channel overwrite"
                                            .into(),
                                    );
                                }
                            }
                        }
                    }
                    Ok::<(), String>(())
                }
                .await;
                match verification {
                    Ok(()) => crate::operaciones::confirmar_verificacion(&self.pool, id, indice)
                        .await
                        .map_err(|e| e.to_string())?,
                    Err(e) => crate::operaciones::paso(
                        &self.pool,
                        id,
                        indice,
                        "unverified",
                        Some(&self.limpiar(e)),
                    )
                    .await
                    .map_err(|e| e.to_string())?,
                }
            }
            if previo.is_none() {
                avance(total, &r);
            }
            resultados.push(r);
        }
        Ok(ResumenPropuesta::de(total, resultados))
    }

    pub(super) async fn despachar_accion(
        &self,
        nombre: &str,
        args: serde_json::Value,
    ) -> Result<String, String> {
        comprobar_escritura(nombre)?;
        match nombre {
            "guardar_plantilla_desde_plan" => {
                self.guardar_plantilla_plan_json(args_de(nombre, args)?)
                    .await
            }
            "guardar_plantilla_desde_snapshot" => {
                self.guardar_plantilla_snapshot_json(args_de(nombre, args)?)
                    .await
            }
            "crear_snapshot" => self.crear_snapshot_json().await,
            "aplicar_restauracion" => {
                let p: ApplyRestoreParams = args_de(nombre, args)?;
                let result = self
                    .aplicar_restauracion_con(&p, &AtomicBool::new(false))
                    .await?;
                serde_json::to_string(&result).map_err(|e| e.to_string())
            }
            "elegir_servidor" => {
                let p: ElegirServidorParams = args_de(nombre, args)?;
                self.elegir_servidor_json(&p.guild_id).await
            }
            "editar_mensaje" => {
                let p: EditarMensajeParams = args_de(nombre, args)?;
                self.editar_mensaje_embed_json(
                    &p.channel_id,
                    &p.message_id,
                    p.contenido.as_deref(),
                    p.embed.as_ref(),
                )
                .await
            }
            "reaccionar" | "quitar_reaccion" => {
                let p: ReaccionParams = args_de(nombre, args)?;
                self.reaccion_json(&p, nombre == "reaccionar").await
            }
            "crear_post_foro" => {
                let p: CrearPostForoParams = args_de(nombre, args)?;
                self.crear_post_foro_json(
                    &p.channel_id,
                    &p.titulo,
                    &p.contenido,
                    p.etiquetas.as_deref().unwrap_or(&[]),
                )
                .await
            }
            "editar_etiquetas_foro" => {
                self.editar_etiquetas_foro_json(&args_de(nombre, args)?)
                    .await
            }
            "etiquetar_post" => self.etiquetar_post_json(&args_de(nombre, args)?).await,
            "crear_evento" => self.crear_evento_json(&args_de(nombre, args)?).await,
            "crear_encuesta" => self.crear_encuesta_json(&args_de(nombre, args)?).await,
            "cerrar_encuesta" => self.cerrar_encuesta_json(&args_de(nombre, args)?).await,
            "editar_evento" => self.editar_evento_json(&args_de(nombre, args)?).await,
            "cancelar_evento" => {
                let p: CancelarEventoParams = args_de(nombre, args)?;
                self.cancelar_evento_json(p.guild_id.as_deref(), &p.evento_id)
                    .await
            }
            "enviar_mensaje" => {
                let p: EnviarMensajeParams = args_de(nombre, args)?;
                self.enviar_mensaje_embed_json(
                    &p.channel_id,
                    p.contenido.as_deref(),
                    p.embed.as_ref(),
                    p.responder_a.as_deref(),
                )
                .await
            }
            "enviar_dm" => {
                let p: EnviarDmParams = args_de(nombre, args)?;
                self.enviar_dm_json(&p.user_id, &p.contenido).await
            }
            "avisar" => self.avisar_json(&args_de(nombre, args)?).await,
            "borrar_mensaje" => {
                let p: MensajeParams = args_de(nombre, args)?;
                self.borrar_mensaje_json(p.guild_id.as_deref(), &p.channel_id, &p.message_id)
                    .await
            }
            "borrar_mensajes" => {
                let p: BorrarMensajesParams = args_de(nombre, args)?;
                self.borrar_mensajes_json(p.guild_id.as_deref(), &p.channel_id, &p.message_ids)
                    .await
            }
            "fijar_mensaje" | "desfijar_mensaje" => {
                let p: MensajeParams = args_de(nombre, args)?;
                self.fijar_mensaje_json(
                    p.guild_id.as_deref(),
                    &p.channel_id,
                    &p.message_id,
                    nombre == "fijar_mensaje",
                )
                .await
            }
            "crear_canal" => self.crear_canal_json(&args_de(nombre, args)?).await,
            "editar_canal" => self.editar_canal_json(&args_de(nombre, args)?).await,
            "borrar_canal" => {
                let p: CanalParams = args_de(nombre, args)?;
                self.borrar_canal_json(p.guild_id.as_deref(), &p.channel_id)
                    .await
            }
            "ordenar_canales" => {
                let p: OrdenarParams = args_de(nombre, args)?;
                self.ordenar_canales_json(p.guild_id.as_deref(), &p.posiciones)
                    .await
            }
            "crear_rol" => self.crear_rol_json(&args_de(nombre, args)?).await,
            "editar_rol" => self.editar_rol_json(&args_de(nombre, args)?).await,
            "borrar_rol" => {
                let p: RolParams = args_de(nombre, args)?;
                self.borrar_rol_json(p.guild_id.as_deref(), &p.role_id)
                    .await
            }
            "ordenar_roles" => {
                let p: OrdenarParams = args_de(nombre, args)?;
                self.ordenar_roles_json(p.guild_id.as_deref(), &p.posiciones)
                    .await
            }
            "dar_rol" | "quitar_rol" => {
                let p: RolMiembroParams = args_de(nombre, args)?;
                self.cambiar_rol_json(
                    p.guild_id.as_deref(),
                    &p.user_id,
                    &p.role_id,
                    nombre == "dar_rol",
                )
                .await
            }
            "permiso_canal" => self.permiso_canal_json(&args_de(nombre, args)?).await,
            "quitar_permiso_canal" => {
                let p: QuitarPermisoCanalParams = args_de(nombre, args)?;
                self.quitar_permiso_canal_json(&p).await
            }
            "expulsar" => self.expulsar_json(&args_de(nombre, args)?).await,
            "banear" => self.banear_json(&args_de(nombre, args)?).await,
            "desbanear" => {
                let p: ExpulsarParams = args_de(nombre, args)?;
                self.desbanear_json(p.guild_id.as_deref(), &p.user_id, p.motivo.as_deref())
                    .await
            }
            "silenciar" => self.silenciar_json(&args_de(nombre, args)?).await,
            "cambiar_apodo" => self.cambiar_apodo_json(&args_de(nombre, args)?).await,
            "editar_servidor" => self.editar_servidor_json(&args_de(nombre, args)?).await,
            "crear_invitacion" => self.crear_invitacion_json(&args_de(nombre, args)?).await,
            "borrar_invitacion" => {
                let p: BorrarInvitacionParams = args_de(nombre, args)?;
                self.borrar_invitacion_json(p.guild_id.as_deref(), &p.codigo)
                    .await
            }
            "crear_webhook" => self.crear_webhook_json(&args_de(nombre, args)?).await,
            "borrar_webhook" => {
                let p: BorrarWebhookParams = args_de(nombre, args)?;
                self.borrar_webhook_json(p.guild_id.as_deref(), &p.webhook_id)
                    .await
            }
            _ => Err(format!("Unknown action: «{nombre}»")),
        }
    }
}
