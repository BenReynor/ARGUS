//! Comando de ejecución y confirmaciones privadas de Discord.

use super::*;
use crate::i18n::tr as t;
use twilight_http::client::InteractionClient;
use twilight_http::Client;
use twilight_model::application::command::{CommandOption, CommandOptionType, CommandType};
use twilight_model::application::interaction::{
    application_command::CommandOptionValue, Interaction, InteractionData,
};
use twilight_model::channel::message::{
    component::{ActionRow, Button, ButtonStyle},
    Component, MessageFlags,
};
use twilight_model::http::interaction::{
    InteractionResponse, InteractionResponseData, InteractionResponseType,
};
use twilight_model::id::marker::{ApplicationMarker, GuildMarker};

const COMANDO: &str = "ordenar";
const OPCION: &str = "texto";
const CONFIRMAR: &str = "ordenar:confirmar:";
const CANCELAR: &str = "ordenar:cancelar:";
const SIN_PERMISO: &str = "You are not allowed to give orders from Discord";
const SIN_PROPUESTA: &str = "This proposal is no longer pending";

pub(crate) struct PendienteSlash {
    entrada: Entrada,
    propuesta: Propuesta,
    vence: Instant,
}

pub(crate) async fn registrar(
    cliente: &Client,
    aplicacion: Id<ApplicationMarker>,
    servidor: Id<GuildMarker>,
) -> Result<(), String> {
    let descripcion = "Prepare a server change for review";
    let descripcion_opcion = "Describe what you want ARGUS to do";
    let opciones = [CommandOption {
        name: OPCION.into(),
        kind: CommandOptionType::String,
        required: Some(true),
        description: t("en", descripcion_opcion),
        description_localizations: Some(HashMap::from([(
            "es-ES".into(),
            t("es", descripcion_opcion),
        )])),
        autocomplete: None,
        choices: None,
        channel_types: None,
        max_length: None,
        max_value: None,
        min_length: Some(1),
        min_value: None,
        name_localizations: None,
        options: None,
    }];
    let descripciones = HashMap::from([("es-ES".into(), t("es", descripcion))]);
    let nombre_descripcion = t("en", descripcion);
    // El POST de un comando de servidor actualiza el del mismo nombre y tipo.
    // Los demás comandos de la aplicación se conservan.
    cliente
        .interaction(aplicacion)
        .create_guild_command(servidor)
        .chat_input(COMANDO, &nombre_descripcion)
        .map_err(|e| e.to_string())?
        .command_options(&opciones)
        .map_err(|e| e.to_string())?
        .description_localizations(&descripciones)
        .map_err(|e| e.to_string())?
        .await
        .map_err(traducir_error)?;
    Ok(())
}

enum AccionSlash<'a> {
    Orden(Option<&'a str>),
    Confirmar(u64),
    Cancelar(u64),
}

impl<'a> AccionSlash<'a> {
    fn de(interaccion: &'a Interaction) -> Option<Self> {
        match interaccion.data.as_ref()? {
            InteractionData::ApplicationCommand(cmd)
                if cmd.name == COMANDO && cmd.kind == CommandType::ChatInput =>
            {
                Some(Self::Orden(cmd.options.iter().find_map(
                    |opcion| match &opcion.value {
                        CommandOptionValue::String(texto) if opcion.name == OPCION => {
                            Some(texto.as_str())
                        }
                        _ => None,
                    },
                )))
            }
            InteractionData::MessageComponent(boton) => {
                if let Some(id) = boton.custom_id.strip_prefix(CONFIRMAR) {
                    Some(Self::Confirmar(id.parse().ok()?))
                } else {
                    let id = boton.custom_id.strip_prefix(CANCELAR)?;
                    Some(Self::Cancelar(id.parse().ok()?))
                }
            }
            _ => None,
        }
    }
}

impl Conversador {
    pub(crate) async fn atender_ordenar(
        &self,
        interaccion: &Interaction,
        servidor: String,
    ) -> Result<(), String> {
        let Some(accion) = AccionSlash::de(interaccion) else {
            return Ok(());
        };
        let (Some(guild), Some(autor)) = (interaccion.guild_id, interaccion.author()) else {
            return Ok(());
        };
        #[allow(deprecated)]
        let Some(canal) = interaccion
            .channel
            .as_ref()
            .map(|c| c.id)
            .or(interaccion.channel_id)
        else {
            return Ok(());
        };

        let cliente = build_client(&self.token, self.base_url.as_deref());
        let api = cliente.interaction(interaccion.application_id);
        // El acuse precede a la BD, el constructor y la verificación de permisos.
        api.create_response(
            interaccion.id,
            &interaccion.token,
            &InteractionResponse {
                kind: InteractionResponseType::DeferredChannelMessageWithSource,
                data: Some(InteractionResponseData {
                    flags: Some(MessageFlags::EPHEMERAL),
                    ..Default::default()
                }),
            },
        )
        .await
        .map_err(|_| "Could not acknowledge the Discord interaction".to_string())?;

        let idioma = (self.ordenes.idioma)();
        let ajustes = match &self.pool {
            Some(pool) => {
                crate::db::get_guild_settings(pool, &self.bot_id.to_string(), &guild.to_string())
                    .await
                    .ok()
            }
            None => None,
        };
        let Some(ajustes) = ajustes else {
            return seguimiento(
                &api,
                interaccion,
                &t(&idioma, "The database is not available"),
                &[],
            )
            .await;
        };
        let autor_roles: Vec<String> = interaccion
            .member
            .as_ref()
            .map(|m| m.roles.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
        if autor.bot
            || !ajustes.personality_enabled
            || !crate::db::ordenes_activas(&ajustes, &autor.id.to_string(), &autor_roles)
        {
            return seguimiento(&api, interaccion, &t(&idioma, SIN_PERMISO), &[]).await;
        }

        match accion {
            AccionSlash::Orden(texto) => {
                let Some(texto) = texto.filter(|s| !s.trim().is_empty()) else {
                    return seguimiento(&api, interaccion, &t(&idioma, "Enter an order"), &[])
                        .await;
                };
                let e = Entrada {
                    msg: MensajeEntrante {
                        autor_id: autor.id.get(),
                        autor_roles,
                        canal_id: canal.get(),
                        ..Default::default()
                    },
                    mensaje_id: interaccion.id.get(),
                    guild_id: guild.get(),
                    texto: texto.to_string(),
                    autor_nombre: autor
                        .global_name
                        .clone()
                        .unwrap_or_else(|| autor.name.clone()),
                    servidor,
                    canal: interaccion
                        .channel
                        .as_ref()
                        .and_then(|c| c.name.clone())
                        .unwrap_or_else(|| canal.to_string()),
                    ..Default::default()
                };
                match self
                    .preparar_slash(e, &ajustes, &api, interaccion, &idioma)
                    .await
                {
                    Ok(()) => Ok(()),
                    Err(motivo) => {
                        let motivo = t(&idioma, &motivo);
                        let aviso = t(
                            &idioma,
                            &format!("I could not prepare the proposal: {motivo}"),
                        );
                        seguimiento(&api, interaccion, &aviso, &[]).await
                    }
                }
            }
            AccionSlash::Confirmar(id) | AccionSlash::Cancelar(id) => {
                let confirmar = matches!(accion, AccionSlash::Confirmar(_));
                let resultado = self
                    .resolver_slash(
                        id,
                        (guild.get(), canal.get(), autor.id.get()),
                        confirmar,
                        &ajustes,
                        &idioma,
                    )
                    .await;
                let texto = resultado.unwrap_or_else(|motivo| {
                    t(
                        &idioma,
                        &format!("I could not apply the proposal: {}", t(&idioma, &motivo)),
                    )
                });
                seguimiento(&api, interaccion, &texto, &[]).await
            }
        }
    }

    async fn preparar_slash(
        &self,
        e: Entrada,
        ajustes: &GuildSettings,
        api: &InteractionClient<'_>,
        interaccion: &Interaction,
        idioma: &str,
    ) -> Result<(), String> {
        if self.coord.esta_aplicando(e.guild_id) {
            return Err(MOTIVO_APLICANDO.into());
        }
        let _guardia = self
            .coord
            .tomar_constructor(e.guild_id)
            .ok_or("Another proposal is already being prepared in this server")?;
        let construido = self
            .construir(
                &e,
                ajustes,
                TipoOrden::Estructura,
                None,
                idioma,
                &Parada::default(),
            )
            .await?;
        let ev = match construido {
            Construido::Respuesta(texto) => {
                return seguimiento(api, interaccion, &texto, &[]).await
            }
            Construido::Propuesta(ev) => ev,
        };
        validar_orden_discord(&ev.propuesta, ajustes)?;
        let guild = e.guild_id.to_string();
        let propuesta = con_servidor(&ev.propuesta, &guild);
        if propuesta
            .acciones
            .iter()
            .any(|a| a.args["guild_id"].as_str().is_some_and(|id| id != guild))
        {
            return Err("All actions must target the same server".into());
        }
        let mut vista = t(
            idioma,
            &format!("Destination: {} ({})", e.servidor, e.guild_id),
        );
        vista.push_str("\n\n");
        vista.push_str(&ev.propuesta.resumen);
        // Incluye los argumentos revisables, también si la propuesta ocupa varios mensajes.
        for accion in &propuesta.acciones {
            vista.push_str(&format!(
                "\n• {} — {} {}",
                accion.descripcion, accion.herramienta, accion.args,
            ));
        }
        let destructivas = propuesta.acciones_destructivas();
        if !destructivas.is_empty() {
            vista.push_str("\n\n");
            vista.push_str(&t(
                idioma,
                &format!("Contains irreversible actions: {}", destructivas.join(", ")),
            ));
        }
        let id = interaccion.id.get();
        {
            let ahora = Instant::now();
            let mut pendientes = self.coord.pendientes_slash.lock().unwrap();
            pendientes.retain(|_, p| p.vence > ahora);
            pendientes.insert(
                id,
                PendienteSlash {
                    entrada: e,
                    propuesta,
                    vence: ahora + self.coord.caducidad,
                },
            );
        }
        if let Err(error) = seguimiento(api, interaccion, &vista, &botones(id, idioma)).await {
            self.coord.pendientes_slash.lock().unwrap().remove(&id);
            return Err(error);
        }
        Ok(())
    }

    async fn resolver_slash(
        &self,
        id: u64,
        origen: (u64, u64, u64),
        confirmar: bool,
        ajustes: &GuildSettings,
        idioma: &str,
    ) -> Result<String, String> {
        let (pendiente, _guardia) = {
            let mut pendientes = self.coord.pendientes_slash.lock().unwrap();
            pendientes.retain(|_, p| p.vence > Instant::now());
            let Some(p) = pendientes.get(&id) else {
                return Ok(t(idioma, SIN_PROPUESTA));
            };
            let e = &p.entrada;
            if (e.guild_id, e.msg.canal_id, e.msg.autor_id) != origen {
                return Ok(t(idioma, SIN_PERMISO));
            }
            if !confirmar {
                pendientes.remove(&id);
                return Ok(t(idioma, "Proposal discarded"));
            }
            let guardia = self
                .coord
                .tomar_aplicacion(e.guild_id)
                .ok_or(MOTIVO_APLICANDO)?;
            // Consumir bajo el mismo lock que verifica el origen, antes de cualquier await.
            (pendientes.remove(&id).unwrap(), guardia)
        };
        let PendienteSlash {
            entrada, propuesta, ..
        } = pendiente;
        validar_orden_discord(&propuesta, ajustes)?;
        self.comprobar_permisos_autor(&entrada, &propuesta, idioma)
            .await?;
        let r = self
            .ejecutar_orden(&entrada, propuesta, &Parada::default())
            .await?;
        if r.operation_status.as_deref() == Some(crate::operaciones::CORRECT) {
            return Ok(texto_resultado_con_encabezado(
                &r,
                idioma,
                &format!("Verified changes: {}", r.hechas),
            ));
        }
        let encabezado = format!(
            "Accepted changes: {}. Failed or skipped: {}. Verification incomplete",
            r.hechas,
            r.fallidas + r.omitidas
        );
        Ok(texto_resultado_con_encabezado(&r, idioma, &encabezado))
    }
}

fn botones(id: u64, idioma: &str) -> [Component; 1] {
    let boton = |prefijo, estilo, etiqueta| {
        Component::Button(Button {
            custom_id: Some(format!("{prefijo}{id}")),
            label: Some(t(idioma, etiqueta)),
            style: estilo,
            disabled: false,
            emoji: None,
            url: None,
        })
    };
    [Component::ActionRow(ActionRow {
        components: vec![
            boton(CONFIRMAR, ButtonStyle::Success, "Confirm"),
            boton(CANCELAR, ButtonStyle::Secondary, "Cancel"),
        ],
    })]
}

async fn seguimiento(
    api: &InteractionClient<'_>,
    interaccion: &Interaction,
    texto: &str,
    botones: &[Component],
) -> Result<(), String> {
    let menciones = AllowedMentions::default();
    let partes = partir_mensaje(texto, MAX_PROPUESTA);
    for (i, parte) in partes.iter().enumerate() {
        let mut peticion = api
            .create_followup(&interaccion.token)
            .content(parte)
            .map_err(|e| e.to_string())?
            .allowed_mentions(Some(&menciones))
            .flags(MessageFlags::EPHEMERAL);
        if i + 1 == partes.len() && !botones.is_empty() {
            peticion = peticion.components(botones).map_err(|e| e.to_string())?;
        }
        // Las rutas de interacción contienen un token. El error del cliente queda privado.
        peticion
            .await
            .map_err(|_| "Could not send the private Discord response".to_string())?;
    }
    Ok(())
}
