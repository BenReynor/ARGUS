use super::*;

#[derive(Clone)]
pub struct ArgusMcp {
    pub(super) pool: SqlitePool,
    pub(super) state: Arc<AppState>,
    /// URL base de Discord; solo los tests la cambian (Discord falso).
    pub(super) base_url: Option<String>,
    pub(super) contexto_fijado: bool,
    /// Capa de conectores (solo lectura); None si no hay conectores habilitados.
    pub(super) conectores: Option<Arc<crate::agregador::Aggregator>>,
}

impl ArgusMcp {
    /// Activa la capa de conectores: solo herramientas de lectura del catálogo.
    pub fn con_conectores(mut self, capa: Arc<crate::agregador::Aggregator>) -> Self {
        self.conectores = Some(capa);
        self
    }

    /// Herramientas `conector__herramienta` expuestas (misma política para todos los agentes).
    pub async fn herramientas_conectores(&self) -> Vec<String> {
        match &self.conectores {
            Some(c) => c.list_tools().await,
            None => Vec::new(),
        }
    }

    /// Builds (without applying) the proposal that creates a saved template on
    /// the active server. The user reviews and approves it in ARGUS.
    pub async fn proponer_plantilla_json(&self, id: &str) -> Result<String, String> {
        let plantilla = crate::db::get_template(&self.pool, id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("Template not found")?;
        let documento = crate::template_transfer::parse(&plantilla.data)?;
        let propuesta = crate::template_aplicar::propuesta_de_documento(&documento);
        let validacion = crate::propuesta::validar_en_estado(&self.state, &propuesta);
        Ok(json!({
            "propuesta": propuesta,
            "validacion": validacion,
            "nota": "Proposal only: nothing was changed. Return it in Execute mode for the user to approve.",
        })
        .to_string())
    }

    /// Prepares the correction of an audit finding as a proposal (never applied here).
    pub async fn proponer_correccion_json(
        &self,
        guild_id: Option<&str>,
        hallazgo: &serde_json::Value,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let r = self.preparar_correccion_json(&gid, hallazgo).await?;
        Ok(r.to_string())
    }

    /// Local write (template library): only runs after the user approves a proposal.
    pub(super) async fn guardar_plantilla_plan_json(
        &self,
        p: GuardarPlantillaPlanParams,
    ) -> Result<String, String> {
        let (d, omitidos) = crate::template_guardar::desde_plan(&p.plan, p.nombre, p.descripcion)?;
        let id = crate::template_guardar::guardar(&self.pool, d, &p.etiquetas).await?;
        Ok(json!({"template_id": id, "omitidos": omitidos}).to_string())
    }

    pub(super) async fn guardar_plantilla_snapshot_json(
        &self,
        p: GuardarPlantillaSnapshotParams,
    ) -> Result<String, String> {
        let guild = self.servidor_de(None).await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let snapshot = crate::snapshots::load(&self.pool, &bot.id, &guild, &p.snapshot_id)
            .await
            .map_err(|_| "Snapshot not found".to_string())?;
        let (d, omitidos) =
            crate::template_guardar::desde_snapshot(&snapshot, p.nombre, p.descripcion)?;
        let id = crate::template_guardar::guardar(&self.pool, d, &p.etiquetas).await?;
        Ok(json!({"template_id": id, "omitidos": omitidos}).to_string())
    }

    /// Tool list the MCP exposes: the fixed ARGUS tools plus, only when there
    /// are enabled connectors, their read tools (`connector__tool`).
    pub async fn herramientas_publicas(&self) -> Vec<rmcp::model::Tool> {
        let mut tools = Self::tool_router().list_all();
        for nombre in self.herramientas_conectores().await {
            let esquema: rmcp::model::JsonObject =
                serde_json::from_value(json!({"type": "object", "additionalProperties": true}))
                    .unwrap_or_default();
            tools.push(rmcp::model::Tool::new(
                nombre.clone(),
                format!(
                    "Read-only tool «{nombre}» of an enabled connector. It never changes anything."
                ),
                std::sync::Arc::new(esquema),
            ));
        }
        tools
    }

    pub async fn llamar_conector(
        &self,
        nombre: &str,
        args: serde_json::Value,
        cancelar: tokio::sync::watch::Receiver<bool>,
    ) -> Result<serde_json::Value, String> {
        let capa = self
            .conectores
            .as_ref()
            .ok_or_else(|| "Unknown connector tool".to_string())?;
        capa.call(nombre, args, cancelar)
            .await
            .map_err(|e| e.to_string())
    }

    /// Abre el servidor sobre una base ya abierta y carga el bot activo. Si hay
    /// un bot activo comprueba que su token se pueda descifrar (sin mostrarlo).
    pub async fn nuevo(pool: SqlitePool, base_url: Option<String>) -> Result<Self, String> {
        let servidor = Self {
            pool,
            state: Arc::new(AppState::new()),
            base_url,
            contexto_fijado: false,
            conectores: None,
        };
        servidor.recargar().await?;
        if servidor.state.get_active_bot().is_some() {
            token_del_bot_activo(&servidor.state)?;
        }
        Ok(servidor)
    }

    /// Ejecuta usando una copia del contexto capturada por el llamador.
    pub fn con_contexto(
        pool: SqlitePool,
        base_url: Option<String>,
        config: crate::state::Config,
    ) -> Self {
        let state = AppState::new();
        *state.config.lock().unwrap() = config;
        Self {
            pool,
            state: Arc::new(state),
            base_url,
            contexto_fijado: true,
            conectores: None,
        }
    }

    /// Relee la configuración de la base: la app puede haber cambiado de bot o
    /// de servidor mientras el MCP seguía abierto.
    async fn recargar(&self) -> Result<(), String> {
        self.state
            .load_config_from_pool(&self.pool)
            .await
            .map_err(|e| format!("Could not read the ARGUS configuration: {e}"))
    }

    /// Recarga y exige un bot activo.
    pub(super) async fn preparar(&self) -> Result<(), String> {
        if !self.contexto_fijado {
            self.recargar().await?;
        }
        if self.state.get_active_bot().is_none() {
            return Err(SIN_BOT.to_string());
        }
        Ok(())
    }

    /// Quita el token de un mensaje de error por si Discord lo repitiera.
    pub(super) fn limpiar(&self, mensaje: String) -> String {
        match token_del_bot_activo(&self.state) {
            Ok(token) if !token.is_empty() => mensaje.replace(&token, "***"),
            _ => mensaje,
        }
    }

    /// Servidores del bot activo: los pide a Discord y, si falla, usa los
    /// guardados en la base.
    async fn servidores(&self) -> Result<Vec<Guild>, String> {
        match sincronizar_guilds(&self.pool, &self.state, self.base_url.as_deref()).await {
            Ok(guilds) => Ok(guilds),
            Err(e) => {
                let cache = crate::db::list_guilds_cached(&self.pool)
                    .await
                    .unwrap_or_default();
                if cache.is_empty() {
                    Err(e)
                } else {
                    Ok(cache)
                }
            }
        }
    }

    pub async fn listar_snapshots_json(&self) -> Result<String, String> {
        self.info_restauracion_json(&RestoreParams {
            snapshot_id: None,
            undo: false,
            delete_extra: false,
        })
        .await
    }

    pub async fn crear_snapshot_json(&self) -> Result<String, String> {
        let guild = self.servidor_de(None).await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let token = token_del_bot_activo(&self.state)?;
        let saved = crate::snapshots::capture(&token, self.url(), &guild)
            .await
            .map_err(|e| format!("{e:#}"))?;
        let id = crate::snapshots::store(&self.pool, &bot.id, &guild, &saved, false)
            .await
            .map_err(|e| format!("{e:#}"))?;
        Ok(json!({"snapshot_id":id}).to_string())
    }

    pub async fn comparar_snapshot_json(&self, snapshot: &str) -> Result<String, String> {
        let guild = self.servidor_de(None).await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let token = token_del_bot_activo(&self.state)?;
        let comparison = crate::snapshots::compare::compare_saved(
            &self.pool,
            &bot.id,
            &guild,
            snapshot,
            &token,
            self.url(),
        )
        .await
        .map_err(|e| format!("{e:#}"))?;
        serde_json::to_string(&comparison).map_err(|e| e.to_string())
    }

    pub async fn info_restauracion_json(&self, p: &RestoreParams) -> Result<String, String> {
        let guild = self.servidor_de(None).await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let token = token_del_bot_activo(&self.state)?;
        let mut value = if let Some(snapshot) = &p.snapshot_id {
            serde_json::to_value(
                crate::snapshots::restore::preview(
                    &self.pool,
                    &bot.id,
                    &guild,
                    snapshot,
                    &token,
                    self.url(),
                    p.undo,
                    p.delete_extra,
                )
                .await
                .map_err(|e| format!("{e:#}"))?,
            )
            .map_err(|e| e.to_string())?
        } else {
            crate::snapshots::listing(&self.pool, &bot.id, &guild)
                .await
                .map_err(|e| format!("{e:#}"))?
        };
        if p.snapshot_id.is_some() {
            value["requires_confirmation"] = json!(true);
            value["propuesta"] = json!({"resumen":"Restore snapshot", "acciones":[{
                "herramienta":"aplicar_restauracion",
                "args":{"id":value["id"], "guild_id":guild},
                "descripcion":"Apply the reviewed restore proposal"
            }]});
        }
        Ok(value.to_string())
    }

    /// Llamada directa del MCP: solo con el ajuste activado para este bot y servidor.
    pub(super) async fn aplicar_restauracion_mcp(
        &self,
        p: &ApplyRestoreParams,
    ) -> Result<String, String> {
        self.preparar().await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let guild = self.state.get_active_guild().ok_or("No server selected")?;
        if !crate::snapshots::restore::mcp_restore_enabled(&self.pool, &bot.id, &guild).await {
            return Err("Restore requires confirmation in ARGUS. To let the MCP apply restores, the user can enable «Allow the MCP to apply restores» in Backups for this bot and server".to_string());
        }
        let summary = match self
            .aplicar_restauracion_con(p, &AtomicBool::new(false))
            .await
        {
            Ok(summary) => summary,
            // Un resumen con pasos fallidos también es un resultado: se devuelve tal cual.
            Err(e) if e.starts_with('{') => return Ok(e),
            Err(e) => return Err(e),
        };
        serde_json::to_string(&summary).map_err(|e| e.to_string())
    }

    pub(super) async fn aplicar_restauracion_con(
        &self,
        p: &ApplyRestoreParams,
        cancelar: &AtomicBool,
    ) -> Result<ResumenPropuesta, String> {
        self.preparar().await?;
        crate::snapshots::restore::load_reviewed(&self.pool, &self.state, &p.id)
            .await
            .map_err(|e| format!("{e:#}"))?;
        let summary = crate::snapshots::restore::apply_cancelable(
            &self.state,
            &p.id,
            &p.confirmation,
            self.url(),
            cancelar,
            |_| {},
        )
        .await
        .map_err(|e| format!("{e:#}"))?;
        if summary.fallidas > 0 || summary.canceladas > 0 {
            return Err(serde_json::to_string(&summary).map_err(|e| e.to_string())?);
        }
        Ok(summary)
    }

    pub async fn estado_json(&self) -> Result<String, String> {
        self.preparar().await?;
        let bot = self.state.get_active_bot().ok_or(SIN_BOT)?;
        let activo = self.state.get_active_guild();
        let servidor = match activo {
            Some(id) => {
                let nombre = crate::db::list_guilds_cached(&self.pool)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .find(|g| g.id == id)
                    .map(|g| g.name);
                json!({ "id": id, "nombre": nombre })
            }
            None => serde_json::Value::Null,
        };
        let registrados = self.state.config.lock().unwrap().bots.len();
        Ok(json!({
            "bot_activo": { "id": bot.id, "nombre": bot.name, "avatar": bot.avatar },
            "servidor_activo": servidor,
            "bots_registrados": registrados,
        })
        .to_string())
    }

    pub async fn listar_servidores_json(&self) -> Result<String, String> {
        self.preparar().await?;
        let activo = self.state.get_active_guild();
        let guilds = self.servidores().await.map_err(|e| self.limpiar(e))?;
        let lista: Vec<_> = guilds
            .iter()
            .map(|g| json!({ "id": g.id, "nombre": g.name, "activo": activo.as_deref() == Some(&g.id) }))
            .collect();
        Ok(json!({ "servidores": lista }).to_string())
    }

    pub async fn elegir_servidor_json(&self, guild_id: &str) -> Result<String, String> {
        self.preparar().await?;
        let guild_id = guild_id.trim();
        let guilds = self.servidores().await.map_err(|e| self.limpiar(e))?;
        let guild = guilds.iter().find(|g| g.id == guild_id).ok_or_else(|| {
            format!("The active bot is not in server {guild_id}: use `listar_servidores`")
        })?;
        self.state.set_active_guild(&guild.id);
        self.state
            .save_config_to_pool(&self.pool)
            .await
            .map_err(|e| format!("Could not save the active server: {e}"))?;
        Ok(json!({ "servidor_activo": { "id": guild.id, "nombre": guild.name } }).to_string())
    }

    /// Recarga, exige bot activo y resuelve el servidor: el indicado o el activo.
    pub(super) async fn servidor_de(&self, guild_id: Option<&str>) -> Result<String, String> {
        self.preparar().await?;
        match guild_id.map(str::trim).filter(|g| !g.is_empty()) {
            Some(g) => Ok(g.to_string()),
            None => self
                .state
                .get_active_guild()
                .ok_or_else(|| SIN_SERVIDOR.to_string()),
        }
    }

    pub(super) fn url(&self) -> Option<&str> {
        self.base_url.as_deref()
    }

    /// Roles del servidor para poner nombre a los IDs (vacío si no se pueden leer).
    pub(super) async fn roles_con_nombre(&self, gid: &str) -> Vec<Role> {
        commands::leer_roles(&self.state, gid, self.url())
            .await
            .unwrap_or_default()
    }
}
