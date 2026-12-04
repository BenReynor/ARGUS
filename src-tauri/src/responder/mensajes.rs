use super::*;

impl Conversador {
    /// Mensajes previos del canal, del más antiguo al más reciente, sin el que
    /// se responde. Si no se pueden leer, se responde sin contexto.
    pub(super) async fn leer_previos(&self, canal: &str, mensaje_id: u64) -> Vec<MensajeContexto> {
        let id = mensaje_id.to_string();
        match crate::mensajes::fetch_channel_messages(&self.token, self.base_url.as_deref(), canal)
            .await
        {
            Ok(mut m) => {
                m.reverse();
                m.into_iter()
                    .filter(|m| m.id != id && !m.content.trim().is_empty())
                    .map(|m| MensajeContexto {
                        autor: m.author_name,
                        texto: m.content,
                    })
                    .collect()
            }
            Err(err) => {
                tracing::warn!("No se pudo leer el contexto del canal: {err}");
                Vec::new()
            }
        }
    }

    /// Cada etapa que puede gastar necesita una respuesta reservada para su resultado.
    pub(super) async fn asegurar_cupo(&self, e: &Entrada) -> Result<(), String> {
        let Some(cupo) = &e.cupo else {
            return Ok(());
        };
        if cupo.reservada.load(Ordering::SeqCst)
            && *cupo.dia.lock().unwrap() == crate::db::dia_chat()
        {
            return Ok(());
        }
        if self.reservar(e).await? {
            *cupo.dia.lock().unwrap() = crate::db::dia_chat();
            cupo.reservada.store(true, Ordering::SeqCst);
            Ok(())
        } else {
            self.aviso_tope(e).await;
            Err("Daily reply limit reached".into())
        }
    }

    pub(super) async fn reservar(&self, e: &Entrada) -> Result<bool, String> {
        let cupo = e.cupo.as_ref().ok_or("Daily reply budget unavailable")?;
        let pool = self.pool.as_ref().ok_or("Daily reply budget unavailable")?;
        crate::db::reservar_respuesta(
            pool,
            &self.bot_id.to_string(),
            &e.guild_id.to_string(),
            &crate::db::dia_chat(),
            cupo.max,
        )
        .await
        .map_err(|_| "Daily reply budget unavailable".into())
    }

    pub(super) async fn aviso_tope(&self, e: &Entrada) {
        let (Some(pool), Some(cupo)) = (&self.pool, &e.cupo) else {
            return;
        };
        if !crate::db::tomar_aviso_diario(
            pool,
            &self.bot_id.to_string(),
            &e.guild_id.to_string(),
            &crate::db::dia_chat(),
            cupo.max,
        )
        .await
        .unwrap_or(false)
        {
            return;
        }
        let idioma = (self.ordenes.idioma)();
        let aviso = crate::i18n::tr(
            &idioma,
            "Daily reply limit reached. I will reply again tomorrow (00:00 UTC).",
        );
        self.log(crate::i18n::tr(
            &idioma,
            &format!(
                "[WARN] Daily reply limit reached in {} #{}: {}",
                e.servidor, e.canal, cupo.max
            ),
        ));
        if let Err(error) = self.enviar_sin_cupo(e, &aviso).await {
            self.log(format!("[WARN] {error}"));
        }
    }

    // Un envío lógico consume una respuesta; sus fragmentos de 2000 caracteres
    // forman una única respuesta. El aviso del tope queda fuera del presupuesto.
    pub(super) async fn enviar(&self, e: &Entrada, respuesta: &str) -> Result<u64, String> {
        if let Some(cupo) = &e.cupo {
            let reservada = cupo.reservada.swap(false, Ordering::SeqCst)
                && *cupo.dia.lock().unwrap() == crate::db::dia_chat();
            if !reservada && !self.reservar(e).await? {
                self.aviso_tope(e).await;
                return Err("Daily reply limit reached".into());
            }
        }
        let resultado = self.enviar_sin_cupo(e, respuesta).await;
        self.aviso_tope(e).await;
        resultado
    }

    /// Publica la respuesta y devuelve el id del primer mensaje publicado (0 si
    /// Discord no lo devolvió legible).
    pub(super) async fn enviar_sin_cupo(
        &self,
        e: &Entrada,
        respuesta: &str,
    ) -> Result<u64, String> {
        let client = build_client(&self.token, self.base_url.as_deref());
        let cid = Id::new_checked(e.msg.canal_id).ok_or("Invalid channel ID")?;
        let mid = Id::new_checked(e.mensaje_id).ok_or("Invalid message ID")?;
        let mut primero = 0;
        for (i, trozo) in partir_mensaje(respuesta, MAX_LONGITUD_MENSAJE)
            .iter()
            .enumerate()
        {
            // Solo el primer trozo avisa al autor.
            let permitidas = menciones_permitidas(e.msg.autor_id, i == 0);
            let publicado = client
                .create_message(cid)
                .reply(mid)
                .fail_if_not_exists(false)
                .allowed_mentions(Some(&permitidas))
                .content(trozo)
                .map_err(|err| format!("Invalid message: {err}"))?
                .await
                .map_err(traducir_error)?;
            if i == 0 {
                primero = publicado
                    .model()
                    .await
                    .map(|m| m.id.get())
                    .unwrap_or_default();
            }
        }
        Ok(primero)
    }
}
