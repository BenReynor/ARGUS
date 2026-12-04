use super::*;

impl ArgusMcp {
    pub(super) fn mensaje(&self, texto: String) -> Result<String, String> {
        Ok(json!({ "mensaje": self.tr(&texto) }).to_string())
    }

    /// Idioma guardado en la config de la base (inglés por defecto).
    fn idioma(&self) -> String {
        i18n::idioma(&self.state)
    }

    pub(super) fn tr(&self, texto: &str) -> String {
        i18n::tr(&self.idioma(), texto)
    }

    /// Salida de una herramienta: el error sale en el idioma de la config.
    pub(super) fn salida(&self, r: Result<String, String>) -> Result<String, String> {
        r.map_err(|e| self.tr(&e))
    }

    pub async fn enviar_mensaje_json(
        &self,
        channel_id: &str,
        contenido: &str,
        responder_a: Option<&str>,
    ) -> Result<String, String> {
        self.enviar_mensaje_embed_json(channel_id, Some(contenido), None, responder_a)
            .await
    }

    pub async fn enviar_mensaje_embed_json(
        &self,
        channel_id: &str,
        contenido: Option<&str>,
        embed: Option<&crate::discord::EmbedMensaje>,
        responder_a: Option<&str>,
    ) -> Result<String, String> {
        self.preparar().await?;
        let reply = responder_a.map(str::trim).filter(|m| !m.is_empty());
        let texto = commands::enviar_a_canal_embed(
            &self.state,
            channel_id.trim(),
            contenido,
            embed,
            reply,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn editar_mensaje_json(
        &self,
        channel_id: &str,
        message_id: &str,
        contenido: &str,
    ) -> Result<String, String> {
        self.editar_mensaje_embed_json(channel_id, message_id, Some(contenido), None)
            .await
    }

    pub async fn editar_mensaje_embed_json(
        &self,
        channel_id: &str,
        message_id: &str,
        contenido: Option<&str>,
        embed: Option<&crate::discord::EmbedMensaje>,
    ) -> Result<String, String> {
        self.preparar().await?;
        let texto = commands::editar_mensaje_con_embed(
            &self.state,
            channel_id.trim(),
            message_id.trim(),
            contenido,
            embed,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// `reaccionar` (anadir) y `quitar_reaccion`. El servidor es opcional: si
    /// se conoce se comprueba antes el permiso «Añadir reacciones».
    pub async fn reaccion_json(&self, p: &ReaccionParams, anadir: bool) -> Result<String, String> {
        self.preparar().await?;
        let gid = p
            .guild_id
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_string)
            .or_else(|| self.state.get_active_guild());
        let texto = commands::reaccionar_a_mensaje(
            &self.state,
            gid.as_deref(),
            p.channel_id.trim(),
            p.message_id.trim(),
            &p.emoji,
            anadir,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// `crear_encuesta`. Con servidor conocido exige «Crear encuestas».
    pub async fn crear_encuesta_json(&self, p: &CrearEncuestaParams) -> Result<String, String> {
        self.preparar().await?;
        let gid = p
            .guild_id
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_string)
            .or_else(|| self.state.get_active_guild());
        let respuestas: Vec<crate::encuestas::RespuestaEncuesta> = p
            .respuestas
            .iter()
            .map(|r| crate::encuestas::RespuestaEncuesta {
                texto: r.texto.clone(),
                emoji: r.emoji.clone(),
            })
            .collect();
        let texto = commands::crear_encuesta_en_canal(
            &self.state,
            gid.as_deref(),
            p.channel_id.trim(),
            &p.pregunta,
            &respuestas,
            p.duracion_horas.unwrap_or(24),
            p.voto_multiple.unwrap_or(false),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// `resultados_encuesta` (lectura).
    pub async fn resultados_encuesta_json(
        &self,
        p: &EncuestaMensajeParams,
    ) -> Result<String, String> {
        self.preparar().await?;
        let r = commands::resultados_de_encuesta(
            &self.state,
            p.channel_id.trim(),
            p.message_id.trim(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        Ok(r.to_string())
    }

    pub async fn cerrar_encuesta_json(&self, p: &EncuestaMensajeParams) -> Result<String, String> {
        self.preparar().await?;
        let texto = commands::cerrar_encuesta_de_canal(
            &self.state,
            p.channel_id.trim(),
            p.message_id.trim(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn crear_post_foro_json(
        &self,
        channel_id: &str,
        titulo: &str,
        contenido: &str,
        etiquetas: &[String],
    ) -> Result<String, String> {
        self.preparar().await?;
        let texto = commands::crear_post_en_foro(
            &self.state,
            channel_id.trim(),
            titulo,
            contenido,
            etiquetas,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// `etiquetas_foro` (lectura).
    pub async fn etiquetas_foro_json(&self, channel_id: &str) -> Result<String, String> {
        self.preparar().await?;
        let tags = commands::etiquetas_del_foro(&self.state, channel_id.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "etiquetas": tags }).to_string())
    }

    pub async fn editar_etiquetas_foro_json(
        &self,
        p: &EditarEtiquetasForoParams,
    ) -> Result<String, String> {
        self.preparar().await?;
        let cambios: Vec<crate::discord::CambioEtiqueta> = p
            .etiquetas
            .iter()
            .map(|c| crate::discord::CambioEtiqueta {
                nombre: c.nombre.clone(),
                nuevo_nombre: c.nuevo_nombre.clone(),
                emoji: c.emoji.clone(),
            })
            .collect();
        let texto = commands::editar_etiquetas_del_foro(
            &self.state,
            p.channel_id.trim(),
            &cambios,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn etiquetar_post_json(&self, p: &EtiquetarPostParams) -> Result<String, String> {
        self.preparar().await?;
        let texto = commands::etiquetar_post_de_foro(
            &self.state,
            p.post_id.trim(),
            &p.etiquetas,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn enviar_dm_json(&self, user_id: &str, contenido: &str) -> Result<String, String> {
        self.preparar().await?;
        let texto = commands::enviar_dm(&self.state, user_id.trim(), contenido, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// Resuelve un usuario dado por ID o por nombre (usuario o apodo, sin
    /// distinguir mayúsculas) a su ID.
    async fn resolver_usuario(&self, gid: &str, texto: &str) -> Result<String, String> {
        let texto = texto.trim();
        if texto.is_empty() {
            return Err("The user is empty".to_string());
        }
        if texto.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(texto.to_string());
        }
        let miembros = commands::leer_miembros(&self.state, gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        let b = texto.trim_start_matches('@').to_lowercase();
        let coincide = |m: &Member| {
            m.username.to_lowercase() == b
                || m.nickname.as_deref().is_some_and(|n| n.to_lowercase() == b)
        };
        let halladas: Vec<&Member> = miembros.iter().filter(|m| coincide(m)).collect();
        match halladas.as_slice() {
            [m] => Ok(m.user_id.clone()),
            [] => Err(format!("No member named «{texto}» in the server")),
            _ => Err(format!(
                "More than one member is named «{texto}»: use the user ID"
            )),
        }
    }

    pub async fn avisar_json(&self, p: &AvisarParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let motivo = p.motivo.trim();
        if motivo.is_empty() {
            return Err("The warning needs a reason".to_string());
        }
        let user = self.resolver_usuario(&gid, &p.user_id).await?;
        let mensaje_id = p
            .mensaje_id
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty());
        let autor = self
            .state
            .get_active_bot()
            .map(|b| b.id)
            .unwrap_or_default();
        let (aviso, total) =
            crate::db::guardar_aviso(&self.pool, &gid, &user, motivo, mensaje_id, &autor)
                .await
                .map_err(|e| format!("Could not save the warning: {e}"))?;
        let dm = if p.dm.unwrap_or(true) {
            let texto = format!(
                "{}\n{}",
                self.tr(&format!("You have received a warning: {motivo}")),
                self.tr(&format!("Warnings so far: {total}"))
            );
            match commands::enviar_dm(&self.state, &user, &texto, self.url()).await {
                Ok(_) => json!({ "enviado": true }),
                Err(e) => json!({
                    "enviado": false,
                    "error": self.tr(&self.limpiar(e)),
                    "nota": self.tr("The warning was saved, but the direct message could not be sent"),
                }),
            }
        } else {
            json!({ "enviado": false, "omitido": true })
        };
        Ok(json!({
            "mensaje": self.tr(&format!("Warning {total} saved for user {user}")),
            "aviso": aviso,
            "total_avisos": total,
            "dm": dm,
        })
        .to_string())
    }

    pub async fn listar_avisos_json(
        &self,
        guild_id: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let user = match user_id.map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) => Some(self.resolver_usuario(&gid, u).await?),
            None => None,
        };
        let err = |e: anyhow::Error| format!("Could not read the warnings: {e}");
        let recuento = crate::db::recuento_avisos(&self.pool, &gid, user.as_deref())
            .await
            .map_err(err)?;
        let ultimos = crate::db::ultimos_avisos(&self.pool, &gid, user.as_deref(), 20)
            .await
            .map_err(err)?;
        let total: i64 = recuento.iter().map(|(_, n)| n).sum();
        let por_usuario: Vec<_> = recuento
            .iter()
            .map(|(u, n)| json!({ "user_id": u, "avisos": n }))
            .collect();
        Ok(json!({
            "total": total,
            "por_usuario": por_usuario,
            "ultimos": ultimos,
        })
        .to_string())
    }

    pub async fn borrar_mensaje_json(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        message_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_mensaje(
            &self.state,
            &gid,
            channel_id.trim(),
            message_id.trim(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn borrar_mensajes_json(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        message_ids: &[String],
    ) -> Result<String, String> {
        // Discord exige de 2 a 100 mensajes para el borrado masivo: con uno
        // solo se borra ese mensaje en vez de fallar.
        if let [unico] = message_ids {
            return self.borrar_mensaje_json(guild_id, channel_id, unico).await;
        }
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_mensajes_en_masa(
            &self.state,
            &gid,
            channel_id.trim(),
            message_ids,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn fijar_mensaje_json(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        message_id: &str,
        fijar: bool,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::fijar_mensaje(
            &self.state,
            &gid,
            channel_id.trim(),
            message_id.trim(),
            fijar,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }
}
