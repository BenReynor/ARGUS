use super::*;

impl ArgusMcp {
    pub async fn expulsar_json(&self, p: &ExpulsarParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let texto = commands::expulsar_miembro(
            &self.state,
            &gid,
            p.user_id.trim(),
            p.motivo.as_deref(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn banear_json(&self, p: &BanearParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        // Fuera de 0–7 (incluso si no cabe en u8) se rechaza con el mismo mensaje de la app.
        let dias = u8::try_from(p.dias_mensajes.unwrap_or(0)).unwrap_or(u8::MAX);
        let texto = commands::banear_miembro(
            &self.state,
            &gid,
            p.user_id.trim(),
            p.motivo.as_deref(),
            dias,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn desbanear_json(
        &self,
        guild_id: Option<&str>,
        user_id: &str,
        motivo: Option<&str>,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::quitar_ban(&self.state, &gid, user_id.trim(), motivo, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn silenciar_json(&self, p: &SilenciarParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let texto = commands::silenciar_miembro(
            &self.state,
            &gid,
            p.user_id.trim(),
            p.minutos,
            p.motivo.as_deref(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn cambiar_apodo_json(&self, p: &CambiarApodoParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let texto = commands::cambiar_apodo(
            &self.state,
            &gid,
            p.user_id.trim(),
            p.apodo.as_deref(),
            p.motivo.as_deref(),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// Lee los ajustes actuales y cambia solo los campos indicados; el guardado
    /// es el de la app (`PATCH /guilds/{id}` con todos los campos).
    pub async fn editar_servidor_json(&self, p: &EditarServidorParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let mut a = commands::leer_ajustes_servidor(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        if let Some(n) = &p.nombre {
            a.name = n.clone();
        }
        if let Some(d) = &p.descripcion {
            a.description = Some(d.clone());
        }
        if let Some(n) = p.nivel_verificacion {
            a.verification_level = n;
        }
        if let Some(n) = p.filtro_contenido_explicito {
            a.explicit_content_filter = n;
        }
        if let Some(n) = p.notificaciones_por_defecto {
            a.default_message_notifications = n;
        }
        if let Some(c) = &p.canal_del_sistema_id {
            a.system_channel_id = Some(c.clone());
        }
        if let Some(c) = &p.canal_afk_id {
            a.afk_channel_id = Some(c.clone());
        }
        if let Some(s) = p.afk_segundos {
            a.afk_timeout = s;
        }
        let nuevo = commands::guardar_ajustes_servidor(&self.state, &gid, &a, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({
            "servidor": {
                "nombre": nuevo.name,
                "descripcion": nuevo.description,
                "nivel_verificacion": nuevo.verification_level,
                "filtro_contenido_explicito": nuevo.explicit_content_filter,
                "notificaciones_por_defecto": nuevo.default_message_notifications,
                "canal_del_sistema_id": nuevo.system_channel_id,
                "canal_afk_id": nuevo.afk_channel_id,
                "afk_segundos": nuevo.afk_timeout,
            }
        })
        .to_string())
    }

    pub async fn crear_invitacion_json(&self, p: &CrearInvitacionParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let invitacion = commands::crear_invitacion(
            &self.state,
            &gid,
            p.channel_id.trim(),
            p.caducidad_segundos.unwrap_or(86_400),
            p.usos_maximos.unwrap_or(0),
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "invitacion": invitacion }).to_string())
    }

    pub async fn borrar_invitacion_json(
        &self,
        guild_id: Option<&str>,
        codigo: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_invitacion(&self.state, &gid, codigo.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// Única respuesta que incluye la URL completa del webhook (lleva su token).
    pub async fn crear_webhook_json(&self, p: &CrearWebhookParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let w = commands::crear_webhook(
            &self.state,
            &gid,
            p.channel_id.trim(),
            &p.nombre,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        Ok(json!({
            "webhook": { "id": w.id, "nombre": w.name, "canal_id": w.channel_id, "url": w.url }
        })
        .to_string())
    }

    pub async fn borrar_webhook_json(
        &self,
        guild_id: Option<&str>,
        webhook_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_webhook(&self.state, &gid, webhook_id.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    /// `listar_eventos` (lectura).
    pub async fn listar_eventos_json(&self, guild_id: Option<&str>) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let eventos = commands::listar_eventos_del_servidor(&self.state, &gid, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "eventos": eventos }).to_string())
    }

    pub async fn crear_evento_json(&self, p: &CrearEventoParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let datos = crate::eventos::DatosEvento {
            nombre: Some(p.nombre.clone()),
            descripcion: p.descripcion.clone(),
            inicio: Some(p.inicio.clone()),
            fin: p.fin.clone(),
            lugar: p.lugar.clone(),
            canal_id: p.canal_id.clone(),
        };
        let texto = commands::crear_evento_del_servidor(&self.state, &gid, &datos, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn editar_evento_json(&self, p: &EditarEventoParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let datos = crate::eventos::DatosEvento {
            nombre: p.nombre.clone(),
            descripcion: p.descripcion.clone(),
            inicio: p.inicio.clone(),
            fin: p.fin.clone(),
            lugar: p.lugar.clone(),
            canal_id: p.canal_id.clone(),
        };
        let texto = commands::editar_evento_del_servidor(
            &self.state,
            &gid,
            p.evento_id.trim(),
            &datos,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn cancelar_evento_json(
        &self,
        guild_id: Option<&str>,
        evento_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto =
            commands::cancelar_evento_del_servidor(&self.state, &gid, evento_id.trim(), self.url())
                .await
                .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }
}
