use super::*;

#[tool_router(vis = "pub(super)")]
impl ArgusMcp {
    #[tool(
        name = "listar_plantillas",
        description = "Lists the user's local template library, without modifying it."
    )]
    pub(super) async fn listar_plantillas(&self) -> Result<String, String> {
        let items = crate::db::list_templates(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
        Ok(json!(items.into_iter().map(|t| json!({"id": t.id, "name": t.name, "description": t.description, "tags": t.tags})).collect::<Vec<_>>()).to_string())
    }

    #[tool(
        name = "consultar_plantilla",
        description = "Reads one template by its library ID. Never applies or modifies it."
    )]
    pub(super) async fn consultar_plantilla(
        &self,
        Parameters(p): Parameters<PlantillaParams>,
    ) -> Result<String, String> {
        let item = crate::db::get_template(&self.pool, &p.id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("Template not found")?;
        serde_json::to_string(&item).map_err(|e| e.to_string())
    }

    #[tool(
        name = "proponer_plantilla",
        description = "Prepares, without applying it, the proposal that would create a saved template (see listar_plantillas) on the active server, with its validation. Nothing is changed: return the proposal in Execute mode so the user can approve it."
    )]
    pub(super) async fn proponer_plantilla(
        &self,
        Parameters(p): Parameters<PlantillaParams>,
    ) -> Result<String, String> {
        self.salida(self.proponer_plantilla_json(&p.id).await)
    }

    #[tool(
        name = "guardar_plantilla_desde_plan",
        description = "Saves a Markdown server plan as a template in the local library. It is a write: it only runs from an approved proposal, never from a direct call. Return a guardar_plantilla_desde_plan action and wait for the user to approve it."
    )]
    pub(super) async fn guardar_plantilla_desde_plan(
        &self,
        Parameters(p): Parameters<GuardarPlantillaPlanParams>,
    ) -> Result<String, String> {
        let _ = p;
        self.salida(Err(
            "Saving a template requires approval in ARGUS".to_string()
        ))
    }

    #[tool(
        name = "guardar_plantilla_desde_snapshot",
        description = "Saves a snapshot of the active server (see listar_snapshots) as a template in the local library, without tokens or source IDs. It is a write: it only runs from an approved proposal, never from a direct call. Return a guardar_plantilla_desde_snapshot action and wait for the user to approve it."
    )]
    pub(super) async fn guardar_plantilla_desde_snapshot(
        &self,
        Parameters(p): Parameters<GuardarPlantillaSnapshotParams>,
    ) -> Result<String, String> {
        let _ = p;
        self.salida(Err(
            "Saving a template requires approval in ARGUS".to_string()
        ))
    }

    #[tool(
        name = "proponer_correccion",
        description = "Prepares, without applying it, the correction proposal for one finding of informe_permisos (pass the finding unchanged). It refuses when the audit is incomplete, the finding is gone or the bot could not apply it. Nothing is changed: return the proposal in Execute mode so the user can approve it."
    )]
    pub(super) async fn proponer_correccion(
        &self,
        Parameters(p): Parameters<ProponerCorreccionParams>,
    ) -> Result<String, String> {
        let r = self
            .proponer_correccion_json(p.guild_id.as_deref(), &p.finding)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "listar_snapshots",
        description = "Lists local snapshots for the active bot and server. Does not modify Discord."
    )]
    pub(super) async fn listar_snapshots(&self) -> Result<String, String> {
        self.salida(self.listar_snapshots_json().await)
    }

    #[tool(
        name = "crear_snapshot",
        description = "Captures a local snapshot of the active server using only Discord reads. Never changes the server or applies a restore."
    )]
    pub(super) async fn crear_snapshot(&self) -> Result<String, String> {
        self.salida(self.crear_snapshot_json().await)
    }

    #[tool(
        name = "comparar_snapshot",
        description = "Compares a saved snapshot with the active server without applying changes."
    )]
    pub(super) async fn comparar_snapshot(
        &self,
        Parameters(p): Parameters<SnapshotParams>,
    ) -> Result<String, String> {
        self.salida(self.comparar_snapshot_json(&p.snapshot_id).await)
    }

    #[tool(
        name = "info_restauracion",
        description = "Lists snapshots or generates a restore proposal without applying it. Reports conflicts, unrecoverable items, exact steps and duration. Review all steps before applying."
    )]
    pub(super) async fn info_restauracion(
        &self,
        Parameters(p): Parameters<RestoreParams>,
    ) -> Result<String, String> {
        let r = self.info_restauracion_json(&p).await;
        self.salida(r)
    }
    #[tool(
        name = "aplicar_restauracion",
        description = "Applies a restore proposal generated by info_restauracion (its `id`). Only works if the user enabled «Allow the MCP to apply restores» for this bot and server in Backups; otherwise return the aplicar_restauracion action as a proposal and wait for user confirmation. When the proposal deletes extra items, `confirmation` must be the exact server name, given by the user. Steps the bot cannot do (a role above its own, a missing dependency) are skipped and reported; the rest are applied."
    )]
    pub(super) async fn aplicar_restauracion(
        &self,
        Parameters(p): Parameters<ApplyRestoreParams>,
    ) -> Result<String, String> {
        let r = self.aplicar_restauracion_mcp(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "estado",
        description = "Shows the active ARGUS bot (with its official Discord name) and the active server, which the other tools use by default."
    )]
    pub(super) async fn estado(&self) -> Result<String, String> {
        let r = self.estado_json().await;
        self.salida(r)
    }

    #[tool(
        name = "listar_servidores",
        description = "Lists the Discord servers the active bot is in (id and name) and marks which one is the active server."
    )]
    async fn listar_servidores(&self) -> Result<String, String> {
        let r = self.listar_servidores_json().await;
        self.salida(r)
    }

    #[tool(
        name = "elegir_servidor",
        description = "Changes the active server (saved in the ARGUS database, same as choosing it in the app). It must be one of the active bot's servers."
    )]
    pub(super) async fn elegir_servidor(
        &self,
        Parameters(p): Parameters<ElegirServidorParams>,
    ) -> Result<String, String> {
        let r = self.elegir_servidor_json(&p.guild_id).await;
        self.salida(r)
    }

    #[tool(
        name = "mapa_servidor",
        description = "Server map: categories with their channels, channels without a category and roles (with member counts). Read-only. `guild_id` is optional (defaults to the active server)."
    )]
    async fn mapa_servidor(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.mapa_servidor_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_canales",
        description = "Lists the server's channels and categories (id, name, type, category, position and specific permissions). Read-only. `guild_id` is optional."
    )]
    pub(super) async fn listar_canales(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_canales_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_roles",
        description = "Lists the server's roles, highest to lowest, with color and readable permissions. Read-only. `guild_id` is optional."
    )]
    async fn listar_roles(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_roles_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_miembros",
        description = "Lists server members with their roles. Supports `buscar` (user, nickname or ID) and `limite` (default 25, maximum 100). Read-only. `guild_id` is optional."
    )]
    async fn listar_miembros(
        &self,
        Parameters(p): Parameters<ListarMiembrosParams>,
    ) -> Result<String, String> {
        let r = self
            .listar_miembros_json(p.guild_id.as_deref(), p.buscar.as_deref(), p.limite)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "info_miembro",
        description = "Details of one member (user, nickname, roles with names, join date). Read-only. `guild_id` is optional."
    )]
    async fn info_miembro(
        &self,
        Parameters(p): Parameters<InfoMiembroParams>,
    ) -> Result<String, String> {
        let r = self
            .info_miembro_json(p.guild_id.as_deref(), &p.user_id)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "permisos_bot",
        description = "Effective permissions of the active bot on the server, with their official names. Read-only. `guild_id` is optional."
    )]
    async fn permisos_bot(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.permisos_bot_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "info_servidor",
        description = "Name, icon and approximate member count of the server. Read-only. `guild_id` is optional."
    )]
    async fn info_servidor(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.info_servidor_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "ajustes_servidor",
        description = "General server settings (description, verification, content filter, notifications, system and AFK channels). Requires «Manage Server». Read-only. `guild_id` is optional."
    )]
    async fn ajustes_servidor(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.ajustes_servidor_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "informe_permisos",
        description = "Read a partial structured permissions report, evidence and limitations. Never concludes the server is safe. Corrections require a proposal and user Apply."
    )]
    async fn informe_permisos(
        &self,
        Parameters(p): Parameters<InformePermisosParams>,
    ) -> Result<String, String> {
        let r = self
            .informe_permisos_con_expectativas_json(
                p.guild_id.as_deref(),
                p.expectations.as_deref().unwrap_or(&[]),
            )
            .await;
        self.salida(r)
    }

    #[tool(
        name = "registro_auditoria",
        description = "Latest 50 audit log entries as readable text. Requires «View Audit Log». Read-only. `guild_id` is optional."
    )]
    async fn registro_auditoria(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.registro_auditoria_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "leer_mensajes",
        description = "Reads the latest messages of a channel (`limite` from 1 to 500, default 50, newest first). Requires «Read Message History». Read-only. `guild_id` is optional."
    )]
    async fn leer_mensajes(
        &self,
        Parameters(p): Parameters<LeerMensajesParams>,
    ) -> Result<String, String> {
        let r = self
            .leer_mensajes_json(p.guild_id.as_deref(), &p.channel_id, p.limite)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "buscar_mensajes",
        description = "Searches messages by text (ignoring case and accents). Bots cannot use Discord search, so it reads the recent history of each channel (`limite_por_canal`, default 100, max 5000 = the whole history) and filters locally. `canales` (IDs or names) defaults to all text channels; `autor` (ID or name) is optional. Returns matches (channel, author, message id, link, date, snippet) and how many messages were checked per channel. Requires «Read Message History». Read-only. `guild_id` is optional."
    )]
    async fn buscar_mensajes(
        &self,
        Parameters(p): Parameters<BuscarMensajesParams>,
    ) -> Result<String, String> {
        let r = self
            .buscar_mensajes_json(
                p.guild_id.as_deref(),
                &p.texto,
                p.canales.as_deref(),
                p.autor.as_deref(),
                p.limite_por_canal,
            )
            .await;
        self.salida(r)
    }

    #[tool(
        name = "listar_baneos",
        description = "Lists banned users with their reason. Requires «Ban Members». Read-only. `guild_id` is optional."
    )]
    async fn listar_baneos(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_baneos_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_invitaciones",
        description = "Lists the server's invites (code, link, channel, uses). Requires «Manage Server». Read-only. `guild_id` is optional."
    )]
    async fn listar_invitaciones(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_invitaciones_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_webhooks",
        description = "Lists the server's webhooks (id, name, channel) without token or URL: the full URL is only given when creating one. Requires «Manage Webhooks». Read-only. `guild_id` is optional."
    )]
    async fn listar_webhooks(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_webhooks_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "enviar_mensaje",
        description = "Sends a text message (up to 2000 characters) and/or an optional embed (titulo, descripcion, color hex, pie, campos nombre/valor/en_linea, imagen_url) to a channel as the active bot; at least one of contenido or embed is required; with responder_a it replies to that message. Requires permission to send messages in that channel."
    )]
    async fn enviar_mensaje(
        &self,
        Parameters(p): Parameters<EnviarMensajeParams>,
    ) -> Result<String, String> {
        let r = self
            .enviar_mensaje_embed_json(
                &p.channel_id,
                p.contenido.as_deref(),
                p.embed.as_ref(),
                p.responder_a.as_deref(),
            )
            .await;
        self.salida(r)
    }

    #[tool(
        name = "editar_mensaje",
        description = "Edits the text (up to 2000 characters) and/or the embed of a message previously sent by the active bot; at least one of contenido or embed is required; Discord does not allow editing other users' messages."
    )]
    async fn editar_mensaje(
        &self,
        Parameters(p): Parameters<EditarMensajeParams>,
    ) -> Result<String, String> {
        let r = self
            .editar_mensaje_embed_json(
                &p.channel_id,
                &p.message_id,
                p.contenido.as_deref(),
                p.embed.as_ref(),
            )
            .await;
        self.salida(r)
    }

    #[tool(
        name = "crear_post_foro",
        description = "Creates a post (thread) in a forum channel as the active bot, with a title (up to 100 characters), a first message (up to 2000 characters) and optional `etiquetas` (up to 5 existing forum tags, by name or id). To reply inside a post, use enviar_mensaje with the post's ID as channel_id. Requires permission to create posts in that forum."
    )]
    async fn crear_post_foro(
        &self,
        Parameters(p): Parameters<CrearPostForoParams>,
    ) -> Result<String, String> {
        let r = self
            .crear_post_foro_json(
                &p.channel_id,
                &p.titulo,
                &p.contenido,
                p.etiquetas.as_deref().unwrap_or(&[]),
            )
            .await;
        self.salida(r)
    }

    #[tool(
        name = "etiquetas_foro",
        description = "Lists the tags of a forum channel (id, name, emoji, moderated). Read-only."
    )]
    async fn etiquetas_foro(
        &self,
        Parameters(p): Parameters<EtiquetasForoParams>,
    ) -> Result<String, String> {
        let r = self.etiquetas_foro_json(&p.channel_id).await;
        self.salida(r)
    }

    #[tool(
        name = "editar_etiquetas_foro",
        description = "Creates or renames tags of a forum channel. Each item has `nombre` (existing tag name/id to modify, or a new name to create; up to 20 characters), optional `nuevo_nombre` and optional `emoji` (Unicode or name:id). A forum has at most 20 tags. Requires «Manage Channels»."
    )]
    async fn editar_etiquetas_foro(
        &self,
        Parameters(p): Parameters<EditarEtiquetasForoParams>,
    ) -> Result<String, String> {
        let r = self.editar_etiquetas_foro_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "etiquetar_post",
        description = "Sets the tags of a forum post (replacing the current ones): up to 5 existing forum tags, by name or id. `post_id` is the post's thread ID."
    )]
    async fn etiquetar_post(
        &self,
        Parameters(p): Parameters<EtiquetarPostParams>,
    ) -> Result<String, String> {
        let r = self.etiquetar_post_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_eventos",
        description = "Lists the server's scheduled events (id, name, description, start, end, type voice/stage/external, status, channel, location). Read-only. `guild_id` is optional."
    )]
    async fn listar_eventos(
        &self,
        Parameters(p): Parameters<ServidorParams>,
    ) -> Result<String, String> {
        let r = self.listar_eventos_json(p.guild_id.as_deref()).await;
        self.salida(r)
    }

    #[tool(
        name = "crear_evento",
        description = "Creates a scheduled event (server members only). `inicio` and `fin` are ISO 8601 with a time zone (2030-05-01T20:00:00+02:00); the start must be in the future and the end after the start. Give either `lugar` (external location, needs `fin`) or `canal_id` (voice or stage channel). Requires «Create Events» or «Manage Events». `guild_id` is optional."
    )]
    async fn crear_evento(
        &self,
        Parameters(p): Parameters<CrearEventoParams>,
    ) -> Result<String, String> {
        let r = self.crear_evento_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "editar_evento",
        description = "Edits a scheduled event; only the given fields change. Same date rules as crear_evento (future start, end after start). `lugar` makes it external, `canal_id` moves it to a voice/stage channel. Requires «Create Events» or «Manage Events». `guild_id` is optional."
    )]
    async fn editar_evento(
        &self,
        Parameters(p): Parameters<EditarEventoParams>,
    ) -> Result<String, String> {
        let r = self.editar_evento_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "cancelar_evento",
        description = "Cancels (deletes) a scheduled event by its ID (irreversible). Requires «Create Events» or «Manage Events». `guild_id` is optional."
    )]
    async fn cancelar_evento(
        &self,
        Parameters(p): Parameters<CancelarEventoParams>,
    ) -> Result<String, String> {
        let r = self
            .cancelar_evento_json(p.guild_id.as_deref(), &p.evento_id)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "crear_encuesta",
        description = "Posts a native poll in a channel. `pregunta` ≤ 300 characters, 2–10 `respuestas` (`texto` ≤ 55, optional `emoji`), `duracion_horas` 1–768 (default 24), `voto_multiple` (default false). Requires «Create Polls». `guild_id` is optional."
    )]
    async fn crear_encuesta(
        &self,
        Parameters(p): Parameters<CrearEncuestaParams>,
    ) -> Result<String, String> {
        let r = self.crear_encuesta_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "resultados_encuesta",
        description = "Read-only: returns the vote count of each answer of a poll message (also total votes and whether it has ended)."
    )]
    async fn resultados_encuesta(
        &self,
        Parameters(p): Parameters<EncuestaMensajeParams>,
    ) -> Result<String, String> {
        let r = self.resultados_encuesta_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "cerrar_encuesta",
        description = "Ends a poll posted by the bot right away (Discord only lets the poll's author end it)."
    )]
    async fn cerrar_encuesta(
        &self,
        Parameters(p): Parameters<EncuestaMensajeParams>,
    ) -> Result<String, String> {
        let r = self.cerrar_encuesta_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "reaccionar",
        description = "Adds a reaction from the active bot to a message. emoji is a Unicode emoji (👍) or a custom one as name:id. Requires the Add Reactions permission."
    )]
    async fn reaccionar(
        &self,
        Parameters(p): Parameters<ReaccionParams>,
    ) -> Result<String, String> {
        let r = self.reaccion_json(&p, true).await;
        self.salida(r)
    }

    #[tool(
        name = "quitar_reaccion",
        description = "Removes the active bot's own reaction from a message (it never removes other users' reactions). emoji is a Unicode emoji or a custom one as name:id."
    )]
    async fn quitar_reaccion(
        &self,
        Parameters(p): Parameters<ReaccionParams>,
    ) -> Result<String, String> {
        let r = self.reaccion_json(&p, false).await;
        self.salida(r)
    }

    #[tool(
        name = "enviar_dm",
        description = "Sends a direct message (up to 2000 characters) to a user as the active bot. The user must allow direct messages."
    )]
    async fn enviar_dm(&self, Parameters(p): Parameters<EnviarDmParams>) -> Result<String, String> {
        let r = self.enviar_dm_json(&p.user_id, &p.contenido).await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_mensaje",
        description = "Deletes a message from a channel. Requires «Manage Messages». `guild_id` is optional (defaults to the active server)."
    )]
    async fn borrar_mensaje(
        &self,
        Parameters(p): Parameters<MensajeParams>,
    ) -> Result<String, String> {
        let r = self
            .borrar_mensaje_json(p.guild_id.as_deref(), &p.channel_id, &p.message_id)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_mensajes",
        description = "Deletes several messages from a channel at once (between 2 and 100, all less than 14 days old). Requires «Manage Messages». `guild_id` is optional."
    )]
    async fn borrar_mensajes(
        &self,
        Parameters(p): Parameters<BorrarMensajesParams>,
    ) -> Result<String, String> {
        let r = self
            .borrar_mensajes_json(p.guild_id.as_deref(), &p.channel_id, &p.message_ids)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "fijar_mensaje",
        description = "Pins a message in its channel. Requires «Manage Messages». `guild_id` is optional."
    )]
    async fn fijar_mensaje(
        &self,
        Parameters(p): Parameters<MensajeParams>,
    ) -> Result<String, String> {
        let r = self
            .fijar_mensaje_json(p.guild_id.as_deref(), &p.channel_id, &p.message_id, true)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "desfijar_mensaje",
        description = "Unpins a message from its channel. Requires «Manage Messages». `guild_id` is optional."
    )]
    async fn desfijar_mensaje(
        &self,
        Parameters(p): Parameters<MensajeParams>,
    ) -> Result<String, String> {
        let r = self
            .fijar_mensaje_json(p.guild_id.as_deref(), &p.channel_id, &p.message_id, false)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "crear_canal",
        description = "Creates a channel or category (`tipo`: texto, voz, categoria, anuncios or foro). Requires «Manage Channels». `guild_id` is optional."
    )]
    async fn crear_canal(
        &self,
        Parameters(p): Parameters<CrearCanalParams>,
    ) -> Result<String, String> {
        let r = self.crear_canal_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "editar_canal",
        description = "Edits a channel's name, category, topic, NSFW flag or slowmode; only the given fields change. Requires «Manage Channels». `guild_id` is optional."
    )]
    async fn editar_canal(
        &self,
        Parameters(p): Parameters<EditarCanalParams>,
    ) -> Result<String, String> {
        let r = self.editar_canal_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_canal",
        description = "Deletes a channel or category (irreversible). Requires «Manage Channels». `guild_id` is optional."
    )]
    async fn borrar_canal(&self, Parameters(p): Parameters<CanalParams>) -> Result<String, String> {
        let r = self
            .borrar_canal_json(p.guild_id.as_deref(), &p.channel_id)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "ordenar_canales",
        description = "Changes the position of several channels at once with a list of {id, posicion}. Requires «Manage Channels». `guild_id` is optional."
    )]
    async fn ordenar_canales(
        &self,
        Parameters(p): Parameters<OrdenarParams>,
    ) -> Result<String, String> {
        let r = self
            .ordenar_canales_json(p.guild_id.as_deref(), &p.posiciones)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "crear_rol",
        description = "Creates a role. `permisos` accepts the bits text or a list of names (e.g. [\"ManageMessages\",\"ViewChannel\"]). Requires «Manage Roles». `guild_id` is optional."
    )]
    async fn crear_rol(&self, Parameters(p): Parameters<CrearRolParams>) -> Result<String, String> {
        let r = self.crear_rol_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "editar_rol",
        description = "Edits a role; only the given fields change. `permisos` (bits or list of names) replaces the current ones. Requires «Manage Roles» and the role must be below the bot's role. `guild_id` is optional."
    )]
    async fn editar_rol(
        &self,
        Parameters(p): Parameters<EditarRolParams>,
    ) -> Result<String, String> {
        let r = self.editar_rol_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_rol",
        description = "Deletes a role (irreversible). Requires «Manage Roles» and the role must be below the bot's role. `guild_id` is optional."
    )]
    async fn borrar_rol(&self, Parameters(p): Parameters<RolParams>) -> Result<String, String> {
        let r = self
            .borrar_rol_json(p.guild_id.as_deref(), &p.role_id)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "ordenar_roles",
        description = "Changes the position of several roles with a list of {id, posicion}. Source and target must stay below the bot's role. Requires «Manage Roles». `guild_id` is optional."
    )]
    async fn ordenar_roles(
        &self,
        Parameters(p): Parameters<OrdenarParams>,
    ) -> Result<String, String> {
        let r = self
            .ordenar_roles_json(p.guild_id.as_deref(), &p.posiciones)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "dar_rol",
        description = "Adds a role to a member. Discord requires «Manage Roles» and the role must be below the bot's role. `guild_id` is optional."
    )]
    async fn dar_rol(&self, Parameters(p): Parameters<RolMiembroParams>) -> Result<String, String> {
        let r = self
            .cambiar_rol_json(p.guild_id.as_deref(), &p.user_id, &p.role_id, true)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "quitar_rol",
        description = "Removes a role from a member. Discord requires «Manage Roles» and the role must be below the bot's role. `guild_id` is optional."
    )]
    async fn quitar_rol(
        &self,
        Parameters(p): Parameters<RolMiembroParams>,
    ) -> Result<String, String> {
        let r = self
            .cambiar_rol_json(p.guild_id.as_deref(), &p.user_id, &p.role_id, false)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "permiso_canal",
        description = "Sets the specific permissions of a role or member in a channel (`tipo`: rol or miembro; `permitir` and `denegar` as bits or a list of names). Requires «Manage Roles». `guild_id` is optional."
    )]
    async fn permiso_canal(
        &self,
        Parameters(p): Parameters<PermisoCanalParams>,
    ) -> Result<String, String> {
        let r = self.permiso_canal_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "quitar_permiso_canal",
        description = "Removes the specific permissions of a role or member in a channel (`tipo`: rol or miembro). Requires «Manage Roles». `guild_id` is optional."
    )]
    async fn quitar_permiso_canal(
        &self,
        Parameters(p): Parameters<QuitarPermisoCanalParams>,
    ) -> Result<String, String> {
        let r = self.quitar_permiso_canal_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "avisar",
        description = "Warns a member: saves the warning (reason, optional `mensaje_id`) and, unless `dm` is false, sends them a direct message with the reason and how many warnings they have. If the DM fails the warning is saved anyway and the result says so. `user_id` accepts an ID or a name. `guild_id` is optional."
    )]
    async fn avisar(&self, Parameters(p): Parameters<AvisarParams>) -> Result<String, String> {
        let r = self.avisar_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "listar_avisos",
        description = "Lists the warnings of the server: count per user and the latest warnings. `user_id` (ID or name) is optional and limits it to one user. `guild_id` is optional."
    )]
    async fn listar_avisos(
        &self,
        Parameters(p): Parameters<ListarAvisosParams>,
    ) -> Result<String, String> {
        let r = self
            .listar_avisos_json(p.guild_id.as_deref(), p.user_id.as_deref())
            .await;
        self.salida(r)
    }

    #[tool(
        name = "expulsar",
        description = "Kicks a member from the server. The `motivo` goes to the audit log. Requires «Kick Members»; the owner and anyone with a role equal to or above the bot's are rejected. `guild_id` is optional."
    )]
    async fn expulsar(&self, Parameters(p): Parameters<ExpulsarParams>) -> Result<String, String> {
        let r = self.expulsar_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "banear",
        description = "Bans a user (even if not in the server), with a `motivo` for the audit log and `dias_mensajes` (0–7) of messages to delete. Requires «Ban Members»; the owner and anyone with a role equal to or above the bot's are rejected. `guild_id` is optional."
    )]
    async fn banear(&self, Parameters(p): Parameters<BanearParams>) -> Result<String, String> {
        let r = self.banear_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "desbanear",
        description = "Unbans a user, with an optional `motivo` for the audit log. Requires «Ban Members». `guild_id` is optional."
    )]
    async fn desbanear(&self, Parameters(p): Parameters<ExpulsarParams>) -> Result<String, String> {
        let r = self
            .desbanear_json(p.guild_id.as_deref(), &p.user_id, p.motivo.as_deref())
            .await;
        self.salida(r)
    }

    #[tool(
        name = "silenciar",
        description = "Times out a member for `minutos` (maximum 40320 = 28 days); 0 removes the timeout. The `motivo` goes to the audit log. Requires «Timeout Members»; the owner and anyone with a role equal to or above the bot's are rejected. `guild_id` is optional."
    )]
    async fn silenciar(
        &self,
        Parameters(p): Parameters<SilenciarParams>,
    ) -> Result<String, String> {
        let r = self.silenciar_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "cambiar_apodo",
        description = "Changes a member's nickname on the server (up to 32 characters); without `apodo` it is cleared. The `motivo` goes to the audit log. Requires «Manage Nicknames»; the owner and anyone with a role equal to or above the bot's are rejected (the bot itself always can). `guild_id` is optional."
    )]
    async fn cambiar_apodo(
        &self,
        Parameters(p): Parameters<CambiarApodoParams>,
    ) -> Result<String, String> {
        let r = self.cambiar_apodo_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "editar_servidor",
        description = "Edits the general server settings (name, description, verification level, content filter, default notifications, system channel, AFK channel and AFK timeout); only the given fields change and an empty description or channel clears it. Requires «Manage Server». `guild_id` is optional."
    )]
    async fn editar_servidor(
        &self,
        Parameters(p): Parameters<EditarServidorParams>,
    ) -> Result<String, String> {
        let r = self.editar_servidor_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "crear_invitacion",
        description = "Creates an invite to a channel (`caducidad_segundos` 0–604800, default 86400; `usos_maximos` 0–100, default unlimited). Requires «Create Invite». `guild_id` is optional."
    )]
    async fn crear_invitacion(
        &self,
        Parameters(p): Parameters<CrearInvitacionParams>,
    ) -> Result<String, String> {
        let r = self.crear_invitacion_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_invitacion",
        description = "Deletes an invite by its code. Requires «Manage Server». `guild_id` is optional."
    )]
    async fn borrar_invitacion(
        &self,
        Parameters(p): Parameters<BorrarInvitacionParams>,
    ) -> Result<String, String> {
        let r = self
            .borrar_invitacion_json(p.guild_id.as_deref(), &p.codigo)
            .await;
        self.salida(r)
    }

    #[tool(
        name = "crear_webhook",
        description = "Creates a webhook in a channel and returns its full URL (shown only this once: it contains the token, keep it safe). Requires «Manage Webhooks». `guild_id` is optional."
    )]
    async fn crear_webhook(
        &self,
        Parameters(p): Parameters<CrearWebhookParams>,
    ) -> Result<String, String> {
        let r = self.crear_webhook_json(&p).await;
        self.salida(r)
    }

    #[tool(
        name = "borrar_webhook",
        description = "Deletes a webhook by its ID (irreversible). Requires «Manage Webhooks». `guild_id` is optional."
    )]
    async fn borrar_webhook(
        &self,
        Parameters(p): Parameters<BorrarWebhookParams>,
    ) -> Result<String, String> {
        let r = self
            .borrar_webhook_json(p.guild_id.as_deref(), &p.webhook_id)
            .await;
        self.salida(r)
    }
}

#[tool_handler]
impl ServerHandler for ArgusMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("argus-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCCIONES)
    }

    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
        let nombre = request.name.to_string();
        if self.herramientas_conectores().await.contains(&nombre) {
            let args = request
                .arguments
                .map(serde_json::Value::Object)
                .unwrap_or_else(|| json!({}));
            let (_tx, rx) = tokio::sync::watch::channel(false);
            let r = self
                .llamar_conector(&nombre, args, rx)
                .await
                .map(|v| v.to_string())
                .map_err(|e| self.limpiar(e));
            return rmcp::handler::server::tool::IntoCallToolResult::into_call_tool_result(r);
        }
        let ctx = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        Self::tool_router().call(ctx).await
    }

    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListToolsResult, rmcp::ErrorData> {
        Ok(rmcp::model::ListToolsResult::with_all_items(
            self.herramientas_publicas().await,
        ))
    }
}

/// Names of every tool registered by the MCP server (without connector tools).
pub fn nombres_registrados() -> Vec<String> {
    ArgusMcp::tool_router()
        .list_all()
        .iter()
        .map(|t| t.name.to_string())
        .collect()
}

/// Instructions returned by `get_info`: what the server can do and how writes work.
pub const INSTRUCCIONES: &str = "Manage Discord with the bots registered in ARGUS. \
Start with `estado` to see the active bot and server.\n\
- Writes are proposals: the user approves them in ARGUS and ARGUS runs exactly what was approved. \
Never claim a change is done before that.\n\
- Result verification: an accepted request is not a verified change. Operation results are \
correct, partial, failed, cancelled or unverified; report partial or unverified results \
honestly and re-read the server to check the outcome.\n\
- History: ARGUS keeps a persistent history of operations per bot, server and operation; \
do not repeat an operation that already appears there as done.\n\
- Diagnostics: ARGUS can check connection, permissions, agents, MCP and storage without \
changing Discord; ask the user to open Diagnostics when a tool fails.\n\
- Templates: `listar_plantillas` and `consultar_plantilla` read the user's library; \
`proponer_plantilla` prepares the proposal to apply one to the active server; \
`guardar_plantilla_desde_plan` and `guardar_plantilla_desde_snapshot` save one (only as an \
approved proposal action).\n\
- Permission audit: `informe_permisos` reports partial evidence and never proves a server is \
safe; `proponer_correccion` prepares the correction of one finding as a proposal for the user to approve.\n\
- Connectors: when the user enabled connectors for other bots, their read-only tools appear \
as `connector__tool`. They only read; configuring another bot is a proposal the user approves.";
