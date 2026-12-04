use super::*;

impl Conversador {
    /// Prepara la propuesta de una orden y la publica como respuesta al mensaje.
    /// Todo lo que falle queda en Logs y se avisa en el canal con el motivo.
    pub(super) async fn preparar_orden(
        &self,
        e: &Entrada,
        ajustes: &GuildSettings,
        tipo: TipoOrden,
        orden: &str,
    ) {
        let idioma = (self.ordenes.idioma)();
        self.log(format!(
            "[ORDER] Order from {} in {} #{}: {}",
            e.autor_nombre, e.servidor, e.canal, orden
        ));
        // Mientras se aplica una propuesta, no se acepta otra orden en el servidor.
        if self.coord.esta_aplicando(e.guild_id) {
            self.fallo_orden(e, &idioma, MOTIVO_APLICANDO).await;
            return;
        }
        let Some(_guardia) = self.coord.tomar_constructor(e.guild_id) else {
            let motivo = "Another proposal is already being prepared in this server";
            self.fallo_orden(e, &idioma, motivo).await;
            return;
        };
        let activa = self.coord.registrar(e);
        if let Err(err) = self
            .enviar(e, &crate::i18n::tr(&idioma, "Preparing the proposal…"))
            .await
        {
            self.log(format!(
                "[WARN] Could not prepare the proposal in {} #{} for {}: {}",
                e.servidor, e.canal, e.autor_nombre, err
            ));
            return;
        }
        let inicio = Instant::now();
        let construido = if let Some(args) = orden.strip_prefix("restore ") {
            self.construir_restauracion(e, args, ajustes, &idioma).await
        } else {
            self.construir(e, ajustes, tipo, Some(orden), &idioma, &activa.parada)
                .await
        };
        if activa.parada.cancelar.load(Ordering::SeqCst) {
            self.preparacion_cancelada(e, &idioma).await;
            return;
        }
        match construido {
            Ok(Construido::Propuesta(ev)) => {
                self.publicar_propuesta(e, ajustes, ev, "", &idioma, inicio, &activa.parada)
                    .await
            }
            // Sin propuesta pero con explicación (p. ej. una pregunta): se publica tal cual.
            Ok(Construido::Respuesta(texto)) => {
                self.log(format!(
                    "[ORDER] No proposal for {} in {} #{}: the builder answered in text",
                    e.autor_nombre, e.servidor, e.canal
                ));
                if let Err(err) = self.enviar(e, &texto).await {
                    tracing::warn!("No se pudo publicar la respuesta del constructor: {err}");
                }
            }
            Err(motivo) => self.fallo_orden(e, &idioma, &motivo).await,
        }
    }

    /// Publica la propuesta (más `extra`, p. ej. avisos) y, según los ajustes,
    /// la deja esperando el «sí» o la aplica directamente.
    pub(super) async fn publicar_propuesta(
        &self,
        e: &Entrada,
        ajustes: &GuildSettings,
        ev: crate::asistente::EventoPropuesta,
        extra: &str,
        idioma: &str,
        inicio: Instant,
        parada: &Parada,
    ) {
        if parada.cancelar.load(Ordering::SeqCst) {
            self.preparacion_cancelada(e, idioma).await;
            return;
        }
        if let Err(motivo) = validar_orden_discord(&ev.propuesta, ajustes) {
            self.fallo_orden(e, idioma, &motivo).await;
            return;
        }
        let n = ev.propuesta.acciones.len();
        let destructivas = ev.propuesta.acciones_destructivas();
        let confirmar = ajustes.chat_ordenes_confirmar || !destructivas.is_empty();
        let mut texto = texto_propuesta(&ev, false, idioma, MAX_PROPUESTA);
        texto.push_str(extra);
        if !destructivas.is_empty() {
            texto.push_str("\n\n");
            texto.push_str(&crate::i18n::tr(
                idioma,
                &format!("Contains irreversible actions: {}", destructivas.join(", ")),
            ));
        }
        if confirmar {
            texto.push_str("\n\n");
            texto.push_str(&crate::i18n::tr(
                idioma,
                "Reply **yes** within the next 5 minutes to apply it",
            ));
        }
        match self.enviar(e, &texto).await {
            Ok(mensaje_id) => {
                // La parada y el guardado comparten el lock de órdenes activas:
                // no puede entrar una cancelación entre comprobar y guardar.
                // Nunca se retiene este lock al esperar a Discord.
                let cancelada = {
                    let _activas = self.coord.activas.lock().unwrap();
                    if parada.cancelar.load(Ordering::SeqCst) {
                        self.coord
                            .sacar_pendiente((e.guild_id, e.msg.canal_id, e.msg.autor_id));
                        true
                    } else {
                        if confirmar {
                            self.coord.guardar_pendiente(
                                (e.guild_id, e.msg.canal_id, e.msg.autor_id),
                                ev.propuesta.clone(),
                                mensaje_id,
                            );
                        }
                        false
                    }
                };
                if cancelada {
                    self.preparacion_cancelada(e, idioma).await;
                    return;
                }
                self.log(format!(
                    "[ORDER] Proposal for {} in {} #{}: {} actions in {} ms",
                    e.autor_nombre,
                    e.servidor,
                    e.canal,
                    n,
                    inicio.elapsed().as_millis()
                ));
                if confirmar {
                    return;
                } else if let Some(guardia) = self.coord.tomar_aplicacion(e.guild_id) {
                    self.aplicar_propuesta(e, ev.propuesta, idioma, parada)
                        .await;
                    drop(guardia);
                } else {
                    self.fallo_orden(e, idioma, MOTIVO_APLICANDO).await;
                }
            }
            Err(err) => self.log(format!(
                "[WARN] Could not prepare the proposal in {} #{} for {}: {}",
                e.servidor, e.canal, e.autor_nombre, err
            )),
        }
    }
}
