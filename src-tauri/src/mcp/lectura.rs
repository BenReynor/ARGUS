use super::*;

impl ArgusMcp {
    pub async fn mapa_servidor_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let guild = commands::informacion_del_servidor(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let canales = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let roles = commands::leer_roles(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        // Sin el intent de miembros Discord rechaza la lista: el mapa sigue siendo útil.
        let (miembros, aviso) = match commands::leer_miembros(&self.state, &gid, self.url()).await {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(self.tr(&self.limpiar(e)))),
        };
        let visibles: Vec<&Channel> = canales
            .iter()
            .filter(|c| !matches!(c.channel_type, 10..=12))
            .collect();
        let hijos = |padre: Option<&str>| {
            let mut v: Vec<&&Channel> = visibles
                .iter()
                .filter(|c| c.channel_type != 4 && c.parent_id.as_deref() == padre)
                .collect();
            v.sort_by_key(|c| c.position);
            v.into_iter().map(|c| canal_json(c)).collect::<Vec<_>>()
        };
        let mut categorias: Vec<&&Channel> =
            visibles.iter().filter(|c| c.channel_type == 4).collect();
        categorias.sort_by_key(|c| c.position);
        let categorias: Vec<_> = categorias
            .iter()
            .map(|c| json!({ "id": c.id, "nombre": c.name, "canales": hijos(Some(&c.id)) }))
            .collect();
        let mut roles_ord: Vec<&Role> = roles.iter().collect();
        roles_ord.sort_by_key(|r| std::cmp::Reverse(r.position));
        let roles_json: Vec<_> = roles_ord
            .iter()
            .map(|r| {
                let mut v = json!({ "id": r.id, "nombre": r.name, "posicion": r.position });
                if let Some(m) = &miembros {
                    v["miembros"] = json!(m.iter().filter(|x| x.roles.contains(&r.id)).count());
                }
                v
            })
            .collect();
        let mut salida = json!({
            "servidor": { "id": guild.id, "nombre": guild.name, "miembros": guild.member_count },
            "categorias": categorias,
            "sin_categoria": hijos(None),
            "roles": roles_json,
        });
        if let Some(m) = &miembros {
            salida["miembros_cargados"] = json!(m.len());
        }
        if let Some(a) = aviso {
            salida["aviso_miembros"] = json!(a);
        }
        Ok(salida.to_string())
    }

    pub async fn listar_canales_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let canales = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        // Nombres de los roles para los permisos (el de @everyone es el del servidor).
        let roles = commands::leer_roles(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let nombre_de = |id: &str, tipo: u8| -> Option<String> {
            if tipo != 0 {
                return None;
            }
            if id == gid {
                return Some("@everyone".into());
            }
            roles.iter().find(|r| r.id == id).map(|r| r.name.clone())
        };
        let nombres =
            |bits: &str| crate::discord::nombres_api_de_permisos(bits.parse::<u64>().unwrap_or(0));
        let lista: Vec<_> = canales
            .iter()
            .map(|c| {
                let categoria = c
                    .parent_id
                    .as_ref()
                    .and_then(|p| canales.iter().find(|x| &x.id == p))
                    .map(|p| p.name.clone());
                let mut v = canal_json(c);
                v["categoria_id"] = json!(c.parent_id);
                v["categoria"] = json!(categoria);
                if let Some(t) = c.topic.as_deref().filter(|t| !t.is_empty()) {
                    v["tema"] = json!(t);
                }
                if let Some(o) = c.overwrites.as_ref().filter(|o| !o.is_empty()) {
                    v["overwrites"] = json!(o
                        .iter()
                        .map(|o| json!({
                            "id": o.id,
                            "nombre": nombre_de(&o.id, o.type_),
                            "tipo": if o.type_ == 0 { "rol" } else { "miembro" },
                            // Nombres de la API, los mismos que acepta `permiso_canal`.
                            "permitir": nombres(&o.allow),
                            "denegar": nombres(&o.deny),
                        }))
                        .collect::<Vec<_>>());
                }
                v
            })
            .collect();
        Ok(json!({ "canales": lista }).to_string())
    }

    pub async fn listar_roles_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let mut roles = commands::leer_roles(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let lista: Vec<_> = roles
            .iter()
            .map(|r| {
                let bits = r.permissions.parse::<u64>().unwrap_or(0);
                json!({
                    "id": r.id,
                    "nombre": r.name,
                    "posicion": r.position,
                    "color": format!("#{:06x}", r.color),
                    "separado": r.hoist,
                    "mencionable": r.mentionable,
                    "permisos_bits": r.permissions,
                    "permisos": crate::discord::nombres_de_permisos(bits),
                })
            })
            .collect();
        Ok(json!({ "roles": lista }).to_string())
    }

    pub async fn listar_miembros_json(
        &self,
        guild_id: Option<&str>,
        buscar: Option<&str>,
        limite: Option<u32>,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let limite = (limite.unwrap_or(MIEMBROS_DEFECTO as u32) as usize).clamp(1, MIEMBROS_MAX);
        let miembros = commands::leer_miembros(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let roles = self.roles_con_nombre(&gid).await;
        let buscar = buscar
            .map(|b| b.trim().to_lowercase())
            .filter(|b| !b.is_empty());
        let coinciden: Vec<&Member> = miembros
            .iter()
            .filter(|m| match &buscar {
                None => true,
                Some(b) => {
                    m.username.to_lowercase().contains(b)
                        || m.user_id == *b
                        || m.nickname
                            .as_deref()
                            .is_some_and(|n| n.to_lowercase().contains(b))
                }
            })
            .collect();
        let lista: Vec<_> = coinciden
            .iter()
            .take(limite)
            .map(|m| miembro_json(m, &roles))
            .collect();
        Ok(json!({
            "total_servidor": miembros.len(),
            "coincidencias": coinciden.len(),
            "devueltos": lista.len(),
            "miembros": lista,
        })
        .to_string())
    }

    pub async fn info_miembro_json(
        &self,
        guild_id: Option<&str>,
        user_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let miembro = commands::leer_miembro(&self.state, &gid, user_id.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let roles = self.roles_con_nombre(&gid).await;
        let mut v = miembro_json(&miembro, &roles);
        v["unido"] = json!(miembro.joined_at);
        Ok(v.to_string())
    }

    pub async fn permisos_bot_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let permisos = commands::permisos_del_bot(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(
            json!({ "bot": { "id": bot.id, "nombre": bot.name }, "permisos": permisos })
                .to_string(),
        )
    }

    pub async fn info_servidor_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let g = commands::informacion_del_servidor(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({
            "id": g.id,
            "nombre": g.name,
            "icono": g.icon,
            "miembros_aprox": g.member_count,
        })
        .to_string())
    }

    pub async fn ajustes_servidor_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let a = commands::leer_ajustes_servidor(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let canales = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .unwrap_or_default();
        let canal = |id: &Option<String>| {
            id.as_ref().map(|id| {
                json!({
                    "id": id,
                    "nombre": canales.iter().find(|c| &c.id == id).map(|c| c.name.clone()),
                })
            })
        };
        Ok(json!({
            "nombre": a.name,
            "descripcion": a.description,
            "nivel_verificacion": a.verification_level,
            "filtro_contenido_explicito": a.explicit_content_filter,
            "notificaciones_por_defecto": a.default_message_notifications,
            "canal_del_sistema": canal(&a.system_channel_id),
            "canal_afk": canal(&a.afk_channel_id),
            "afk_segundos": a.afk_timeout,
        })
        .to_string())
    }

    pub async fn registro_auditoria_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let entradas = commands::leer_auditoria(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "entradas": entradas }).to_string())
    }

    /// Point-in-time, read-only permission audit. Missing inputs remain explicitly unknown.
    /// Prepara la corrección de un hallazgo de la auditoría como propuesta del
    /// motor (sin aplicarla). Rehace la auditoría para trabajar con datos
    /// frescos y se niega si el bot no podría aplicarla (permiso o jerarquía):
    /// nunca se ofrece una acción que supere al bot.
    pub async fn preparar_correccion_json(
        &self,
        guild_id: &str,
        hallazgo: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let informe: serde_json::Value =
            serde_json::from_str(&self.informe_permisos_json(Some(guild_id)).await?)
                .map_err(|e| e.to_string())?;
        if informe["incomplete"] == true {
            return Err("The audit is incomplete; a correction cannot be prepared".into());
        }
        let mismo = |f: &&serde_json::Value| {
            [
                "tipo",
                "role_id",
                "channel_id",
                "target_id",
                "permission_bit",
            ]
            .iter()
            .all(|k| f[*k] == hallazgo[*k])
        };
        let actual = informe["findings"]
            .as_array()
            .and_then(|f| f.iter().find(mismo))
            .ok_or("The finding is no longer present; run the audit again")?;
        let bit = actual["permission_bit"]
            .as_u64()
            .filter(|b| *b < 53)
            .ok_or("Invalid finding")?;
        let bits = |v: &serde_json::Value| v.as_str().and_then(|t| t.parse::<u64>().ok());
        let token = commands::token_del_bot_activo(&self.state)?;
        commands::exigir_permiso(&self.state, guild_id, "Gestionar roles", self.url()).await?;
        let (accion, antes, despues) = match actual["tipo"].as_str() {
            Some("role_grant") => {
                let role_id = actual["role_id"].as_str().ok_or("Invalid finding")?;
                if role_id == guild_id {
                    // @everyone: no hay jerarquía, pero el bot debe poder gestionar roles.
                } else {
                    commands::exigir_jerarquia(
                        &self.state,
                        guild_id,
                        &[(role_id, None)],
                        self.url(),
                    )
                    .await?;
                }
                let antes = bits(&actual["evidence_bits"]).ok_or("Invalid finding")?;
                let despues = antes & !(1u64 << bit);
                (
                    crate::propuesta::Accion {
                        herramienta: "editar_rol".into(),
                        args: json!({"guild_id": guild_id, "role_id": role_id, "permisos": despues.to_string()}),
                        descripcion: format!(
                            "Remove {} from role «{}»",
                            actual["permission"].as_str().unwrap_or_default(),
                            actual["role_name"].as_str().unwrap_or(role_id)
                        ),
                    },
                    antes,
                    despues,
                )
            }
            Some("channel_overwrite_grant") => {
                let channel_id = actual["channel_id"].as_str().ok_or("Invalid finding")?;
                let target_id = actual["target_id"].as_str().ok_or("Invalid finding")?;
                let tipo = match actual["target_type"].as_u64() {
                    Some(0) => "rol",
                    Some(1) => "miembro",
                    _ => return Err("Invalid finding".into()),
                };
                if tipo == "rol" && target_id != guild_id {
                    commands::exigir_jerarquia(
                        &self.state,
                        guild_id,
                        &[(target_id, None)],
                        self.url(),
                    )
                    .await?;
                }
                let canal = crate::discord::read_channel(&token, self.url(), channel_id).await?;
                let ow = canal
                    .overwrites
                    .iter()
                    .flatten()
                    .find(|o| o.id == target_id)
                    .ok_or("The channel overwrite no longer exists; run the audit again")?;
                let antes = ow.allow.parse::<u64>().map_err(|_| "Invalid overwrite")?;
                let despues = antes & !(1u64 << bit);
                (
                    crate::propuesta::Accion {
                        herramienta: "permiso_canal".into(),
                        args: json!({
                            "guild_id": guild_id, "channel_id": channel_id, "target_id": target_id,
                            "tipo": tipo, "permitir": despues.to_string(), "denegar": ow.deny,
                        }),
                        descripcion: format!(
                            "Remove {} from a channel overwrite",
                            actual["permission"].as_str().unwrap_or_default()
                        ),
                    },
                    antes,
                    despues,
                )
            }
            _ => return Err("This finding has no automatic correction".into()),
        };
        let propuesta = crate::propuesta::Propuesta {
            resumen: accion.descripcion.clone(),
            acciones: vec![accion],
        };
        let validacion = crate::propuesta::validar_en_estado(&self.state, &propuesta);
        Ok(json!({
            "hallazgo": actual,
            "propuesta": propuesta,
            "validacion": validacion,
            "antes": crate::discord::nombres_api_de_permisos(antes),
            "despues": crate::discord::nombres_api_de_permisos(despues),
        }))
    }

    pub async fn informe_permisos_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        self.informe_permisos_con_expectativas_json(guild_id, &[])
            .await
    }

    pub async fn informe_permisos_con_expectativas_json(
        &self,
        guild_id: Option<&str>,
        expectations: &[ExpectativaPrivacidad],
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let mut missing = Vec::new();
        let roles = commands::leer_roles(&self.state, &gid, self.url())
            .await
            .ok();
        let channels = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .ok();
        let members = commands::leer_miembros(&self.state, &gid, self.url())
            .await
            .ok();
        let owner = match commands::token_del_bot_activo(&self.state) {
            Ok(token) => crate::discord::fetch_guild_owner_id(&token, self.url(), &gid)
                .await
                .ok()
                .flatten(),
            Err(_) => None,
        };
        if roles.is_none() {
            missing.push("roles");
        }
        if channels.is_none() {
            missing.push("channels");
        }
        if members.is_none() {
            missing.push("members");
        }
        if owner.is_none() {
            missing.push("owner");
        }
        let roles = roles.unwrap_or_default();
        let channels = channels.unwrap_or_default();
        let members = members.unwrap_or_default();
        if !roles.iter().any(|r| r.id == gid)
            || roles.iter().any(|r| r.permissions.parse::<u64>().is_err())
        {
            missing.push("role permissions");
        }
        if channels.iter().any(|c| {
            c.overwrites.is_none()
                || c.overwrites.iter().flatten().any(|o| {
                    o.allow.parse::<u64>().is_err() || o.deny.parse::<u64>().is_err() || o.type_ > 1
                })
        }) {
            missing.push("channel overwrites");
        }
        if members
            .iter()
            .any(|m| m.roles.iter().any(|id| !roles.iter().any(|r| &r.id == id)))
        {
            missing.push("member roles");
        }
        let checked_at = chrono::Utc::now().to_rfc3339();
        let sensibles = [
            (3, "Administrator"),
            (13, "ManageMessages"),
            (4, "ManageChannels"),
            (28, "ManageRoles"),
            (29, "ManageWebhooks"),
            (1, "KickMembers"),
            (2, "BanMembers"),
            (17, "MentionEveryone"),
        ];
        let mut findings = Vec::new();
        for role in &roles {
            let bits = role.permissions.parse::<u64>().unwrap_or(0);
            for (bit, permission) in sensibles {
                if bits & (1 << bit) != 0 {
                    findings.push(json!({"tipo":"role_grant","role_id":role.id,"role_name":role.name,"permission":permission,"permission_bit":bit,"evidence_bits":bits.to_string()}));
                }
            }
        }
        let mut overwrites = Vec::new();
        for channel in &channels {
            for o in channel.overwrites.iter().flatten() {
                overwrites.push(json!({"channel_id":channel.id,"channel_name":channel.name,"target_id":o.id,"target_type":o.type_,"allow":o.allow,"deny":o.deny}));
                let allow = o.allow.parse::<u64>().unwrap_or(0);
                for (bit, permission) in sensibles {
                    if allow & (1 << bit) != 0 {
                        findings.push(json!({"tipo":"channel_overwrite_grant","channel_id":channel.id,"target_id":o.id,"target_type":o.type_,"permission":permission,"permission_bit":bit,"evidence_bits":o.allow}));
                    }
                }
            }
        }
        let inputs_ok = missing.is_empty();
        let mut access = Vec::new();
        if inputs_ok {
            for channel in &channels {
                for member in &members {
                    let bits =
                        audit_channel_permissions(&gid, owner.as_deref(), member, &roles, channel);
                    let view = bits & (1 << 10) != 0;
                    let sensitive: Vec<_> = sensibles
                        .iter()
                        .filter_map(|(bit, name)| (bits & (1 << bit) != 0).then_some(*name))
                        .collect();
                    access.push(json!({"channel_id":channel.id,"channel_name":channel.name,"parent_id":channel.parent_id,"member_id":member.user_id,"member_name":member.username,"view":view,"write":view && bits & (1 << 11) != 0,"manage":view && bits & ((1 << 4)|(1 << 28)|(1 << 29)|(1 << 13)) != 0,"permissions_bits":bits.to_string(),"sensitive_permissions":sensitive}));
                }
            }
        }
        for expected in expectations {
            if expected.evidence.trim().is_empty() {
                continue;
            }
            if let Some(observed) = access.iter().find(|a| {
                a["channel_id"] == expected.channel_id && a["member_id"] == expected.member_id
            }) {
                let actual = observed["view"].as_bool().unwrap_or(false);
                if actual != expected.can_view {
                    findings.push(json!({"tipo":"privacy_discrepancy", "channel_id":expected.channel_id, "member_id":expected.member_id, "expected_can_view":expected.can_view, "actual_can_view":actual, "expectation_source":expected.source, "expectation_evidence":expected.evidence, "permissions_bits":observed["permissions_bits"], "checked_at":checked_at}));
                }
            }
        }
        for finding in &mut findings {
            finding["checked_at"] = json!(checked_at);
        }
        let bot = self.state.get_active_bot();
        let bot_member = bot
            .as_ref()
            .and_then(|b| members.iter().find(|m| m.user_id == b.id));
        let bot_missing = if inputs_ok {
            bot_member.map(|m| {
                let bits = crate::discord::calcular_permisos(
                    &gid,
                    owner.as_deref(),
                    &m.user_id,
                    &roles,
                    &m.roles,
                );
                [(4, "ManageChannels"), (28, "ManageRoles")]
                    .iter()
                    .filter_map(|(bit, name)| (bits & (1 << bit) == 0).then_some(*name))
                    .collect::<Vec<_>>()
            })
        } else {
            None
        };
        let bot_channel_missing = if inputs_ok {
            bot_member.map(|member| {
                channels
                    .iter()
                    .map(|channel| {
                        let bits = audit_channel_permissions(
                            &gid,
                            owner.as_deref(),
                            member,
                            &roles,
                            channel,
                        );
                        let absent: Vec<_> = [
                            (10, "ViewChannel"),
                            (4, "ManageChannels"),
                            (28, "ManageRoles"),
                        ]
                        .iter()
                        .filter_map(|(bit, name)| (bits & (1 << bit) == 0).then_some(*name))
                        .collect();
                        json!({"channel_id": channel.id, "missing_permissions": absent})
                    })
                    .collect::<Vec<_>>()
            })
        } else {
            None
        };
        let role_hierarchy = if inputs_ok {
            bot_member.map(|member| {
            let top = roles.iter().filter(|r| member.roles.contains(&r.id)).map(commands::rango_rol).max();
            roles.iter().filter(|r| r.id != gid).map(|r| json!({"role_id":r.id, "role_name":r.name, "below_bot":top.is_some_and(|rank| commands::rango_rol(r) < rank)})).collect::<Vec<_>>()
        })
        } else {
            None
        };
        if bot_missing.is_none() {
            missing.push("bot permissions");
        }
        Ok(json!({"guild_id":gid,"checked_at":checked_at,"status":"partial","incomplete":!missing.is_empty(),"missing_data":missing,"findings":findings,"channel_overwrites":overwrites,"channel_access":access,"bot_missing_build_permissions":bot_missing,"bot_channel_missing_permissions":bot_channel_missing,"bot_role_hierarchy":role_hierarchy,
            "limits":["Data is a point-in-time observation; threads and expectations not supplied are not assessed, and absence of findings does not establish security."],
            "correction_workflow":"Explain evidence and prepare a proposal; the user must review and Apply it in ARGUS, including any destructive confirmations."}).to_string())
    }

    pub async fn leer_mensajes_json(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        limite: Option<u32>,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let limite = (limite.unwrap_or(MENSAJES_DEFECTO as u32) as usize).clamp(1, MENSAJES_MAX);
        // Hasta 50 basta una petición; más, se pagina hacia atrás.
        let mensajes = if limite <= MENSAJES_DEFECTO {
            commands::leer_mensajes(&self.state, &gid, channel_id.trim(), self.url()).await
        } else {
            commands::leer_historial(&self.state, &gid, channel_id.trim(), limite, self.url()).await
        }
        .map_err(|e| self.limpiar(e))?;
        // Discord los entrega del más nuevo al más antiguo.
        let lista: Vec<_> = mensajes.into_iter().take(limite).collect();
        Ok(json!({ "canal_id": channel_id.trim(), "mensajes": lista }).to_string())
    }

    /// Los bots no pueden usar la búsqueda de Discord: se lee el historial
    /// reciente de cada canal y se filtra en local.
    pub async fn buscar_mensajes_json(
        &self,
        guild_id: Option<&str>,
        texto: &str,
        canales: Option<&[String]>,
        autor: Option<&str>,
        limite_por_canal: Option<u32>,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let aguja = plegar(texto);
        if aguja.is_empty() {
            return Err("Enter the text to search for".to_string());
        }
        let limite =
            (limite_por_canal.unwrap_or(BUSQUEDA_DEFECTO as u32) as usize).clamp(1, BUSQUEDA_MAX);
        let autor = autor.map(plegar).filter(|a| !a.is_empty());
        let todos = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let de_texto: Vec<&Channel> = todos
            .iter()
            .filter(|c| matches!(c.channel_type, 0 | 5))
            .collect();
        let elegidos: Vec<&Channel> = match canales.filter(|c| !c.is_empty()) {
            None => de_texto,
            Some(pedidos) => {
                let mut v: Vec<&Channel> = Vec::new();
                for p in pedidos {
                    let limpio = p.trim().trim_start_matches('#');
                    let nombre = plegar(limpio);
                    let c = de_texto
                        .iter()
                        .find(|c| c.id == limpio || plegar(&c.name) == nombre)
                        .ok_or_else(|| format!("Text channel not found: «{}»", p.trim()))?;
                    if !v.iter().any(|x| x.id == c.id) {
                        v.push(c);
                    }
                }
                v
            }
        };
        let mut coincidencias = Vec::new();
        let mut revisados = Vec::new();
        for c in elegidos {
            match commands::leer_historial(&self.state, &gid, &c.id, limite, self.url()).await {
                Ok(mensajes) => {
                    revisados.push(json!({
                        "canal_id": c.id, "canal": c.name, "revisados": mensajes.len(),
                    }));
                    for m in mensajes {
                        let del_autor = autor.as_ref().is_none_or(|a| {
                            m.author_id == *a || plegar(&m.author_name).contains(a.as_str())
                        });
                        if !del_autor {
                            continue;
                        }
                        let Some(fragmento) = fragmento_de(&m.content, &aguja) else {
                            continue;
                        };
                        coincidencias.push(json!({
                            "canal_id": c.id,
                            "canal": c.name,
                            "autor": { "id": m.author_id, "nombre": m.author_name },
                            "mensaje_id": m.id,
                            "enlace": format!(
                                "https://discord.com/channels/{gid}/{}/{}", c.id, m.id
                            ),
                            "fecha": m.timestamp,
                            "fragmento": fragmento,
                        }));
                    }
                }
                Err(e) => revisados.push(json!({
                    "canal_id": c.id, "canal": c.name, "revisados": 0,
                    "error": self.limpiar(e),
                })),
            }
        }
        Ok(json!({
            "total": coincidencias.len(),
            "coincidencias": coincidencias,
            "revisados_por_canal": revisados,
        })
        .to_string())
    }

    pub async fn listar_baneos_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let bans = commands::listar_bans(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "baneos": bans }).to_string())
    }

    pub async fn listar_invitaciones_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let invitaciones = commands::leer_invitaciones(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "invitaciones": invitaciones }).to_string())
    }

    /// Los webhooks nunca llevan su URL (contiene el token): solo se da al crearlos.
    pub async fn listar_webhooks_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let webhooks = commands::leer_webhooks(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let canales = commands::leer_canales(&self.state, &gid, self.url())
            .await
            .unwrap_or_default();
        let lista: Vec<_> = webhooks
            .iter()
            .map(|w| {
                let canal = w
                    .channel_id
                    .as_ref()
                    .and_then(|id| canales.iter().find(|c| &c.id == id))
                    .map(|c| c.name.clone());
                json!({ "id": w.id, "nombre": w.name, "canal_id": w.channel_id, "canal": canal })
            })
            .collect();
        Ok(json!({ "webhooks": lista }).to_string())
    }
}
