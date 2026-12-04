use super::*;

/// Herramientas que solo leen (no cambian nada en Discord ni en la BD). Son las
/// únicas que se le dan a un agente de IA; el resto va por propuesta aprobada.
pub const HERRAMIENTAS_LECTURA: &[&str] = &[
    "listar_plantillas",
    "consultar_plantilla",
    "proponer_plantilla",
    "proponer_correccion",
    "informe_permisos",
    "info_restauracion",
    "listar_snapshots",
    "comparar_snapshot",
    "estado",
    "listar_servidores",
    "mapa_servidor",
    "listar_canales",
    "listar_roles",
    "listar_miembros",
    "info_miembro",
    "permisos_bot",
    "info_servidor",
    "ajustes_servidor",
    "registro_auditoria",
    "leer_mensajes",
    "buscar_mensajes",
    "listar_baneos",
    "listar_invitaciones",
    "listar_webhooks",
    "etiquetas_foro",
    "listar_eventos",
    "resultados_encuesta",
    "listar_avisos",
];

/// Herramientas que modifican algo (Discord o el servidor activo guardado).
pub const HERRAMIENTAS_ESCRITURA: &[&str] = &[
    "guardar_plantilla_desde_plan",
    "guardar_plantilla_desde_snapshot",
    "crear_snapshot",
    "aplicar_restauracion",
    "elegir_servidor",
    "enviar_mensaje",
    "editar_mensaje",
    "crear_post_foro",
    "editar_etiquetas_foro",
    "etiquetar_post",
    "crear_evento",
    "editar_evento",
    "cancelar_evento",
    "crear_encuesta",
    "cerrar_encuesta",
    "reaccionar",
    "quitar_reaccion",
    "enviar_dm",
    "avisar",
    "borrar_mensaje",
    "borrar_mensajes",
    "fijar_mensaje",
    "desfijar_mensaje",
    "crear_canal",
    "editar_canal",
    "borrar_canal",
    "ordenar_canales",
    "crear_rol",
    "editar_rol",
    "borrar_rol",
    "ordenar_roles",
    "dar_rol",
    "quitar_rol",
    "permiso_canal",
    "quitar_permiso_canal",
    "expulsar",
    "banear",
    "desbanear",
    "silenciar",
    "cambiar_apodo",
    "editar_servidor",
    "crear_invitacion",
    "borrar_invitacion",
    "crear_webhook",
    "borrar_webhook",
];

pub(super) fn args_de<T: serde::de::DeserializeOwned>(
    nombre: &str,
    args: serde_json::Value,
) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("Invalid arguments for «{nombre}»: {e}"))
}

/// Rechaza lo que no sea una herramienta de escritura (desconocida o de lectura).
pub(super) fn comprobar_escritura(nombre: &str) -> Result<(), String> {
    if HERRAMIENTAS_ESCRITURA.contains(&nombre) {
        return Ok(());
    }
    Err(if HERRAMIENTAS_LECTURA.contains(&nombre) {
        format!("«{nombre}» is a read-only tool, not an action")
    } else {
        format!("Unknown action: «{nombre}»")
    })
}

/// Comprueba, sin ejecutar nada, que `nombre` es una herramienta de escritura y
/// que `args` se deserializa en sus parámetros.
pub fn validar_accion(nombre: &str, args: &serde_json::Value) -> Result<(), String> {
    comprobar_escritura(nombre)?;
    fn ok<T: serde::de::DeserializeOwned>(n: &str, a: &serde_json::Value) -> Result<(), String> {
        args_de::<T>(n, a.clone()).map(|_| ())
    }
    match nombre {
        "guardar_plantilla_desde_plan" => ok::<GuardarPlantillaPlanParams>(nombre, args),
        "guardar_plantilla_desde_snapshot" => ok::<GuardarPlantillaSnapshotParams>(nombre, args),
        "crear_snapshot" => ok::<ServidorParams>(nombre, args),
        "aplicar_restauracion" => ok::<ApplyRestoreParams>(nombre, args),
        "elegir_servidor" => ok::<ElegirServidorParams>(nombre, args),
        "enviar_mensaje" => ok::<EnviarMensajeParams>(nombre, args),
        "crear_post_foro" => ok::<CrearPostForoParams>(nombre, args),
        "editar_etiquetas_foro" => ok::<EditarEtiquetasForoParams>(nombre, args),
        "etiquetar_post" => ok::<EtiquetarPostParams>(nombre, args),
        "crear_encuesta" => ok::<CrearEncuestaParams>(nombre, args),
        "cerrar_encuesta" => ok::<EncuestaMensajeParams>(nombre, args),
        "crear_evento" => ok::<CrearEventoParams>(nombre, args),
        "editar_evento" => ok::<EditarEventoParams>(nombre, args),
        "cancelar_evento" => ok::<CancelarEventoParams>(nombre, args),
        "editar_mensaje" => ok::<EditarMensajeParams>(nombre, args),
        "reaccionar" | "quitar_reaccion" => ok::<ReaccionParams>(nombre, args),
        "enviar_dm" => ok::<EnviarDmParams>(nombre, args),
        "avisar" => ok::<AvisarParams>(nombre, args),
        "borrar_mensaje" | "fijar_mensaje" | "desfijar_mensaje" => {
            ok::<MensajeParams>(nombre, args)
        }
        "borrar_mensajes" => ok::<BorrarMensajesParams>(nombre, args),
        "crear_canal" => {
            let p = args_de::<CrearCanalParams>(nombre, args.clone())?;
            for permiso in p.permisos.iter().flatten() {
                crate::discord::bits_desde_nombres(&permiso.permitir)?;
                crate::discord::bits_desde_nombres(&permiso.denegar)?;
            }
            Ok(())
        }
        "editar_canal" => ok::<EditarCanalParams>(nombre, args),
        "borrar_canal" => ok::<CanalParams>(nombre, args),
        "ordenar_canales" | "ordenar_roles" => ok::<OrdenarParams>(nombre, args),
        "crear_rol" => ok::<CrearRolParams>(nombre, args),
        "editar_rol" => ok::<EditarRolParams>(nombre, args),
        "borrar_rol" => ok::<RolParams>(nombre, args),
        "dar_rol" | "quitar_rol" => ok::<RolMiembroParams>(nombre, args),
        "permiso_canal" => ok::<PermisoCanalParams>(nombre, args),
        "quitar_permiso_canal" => ok::<QuitarPermisoCanalParams>(nombre, args),
        "expulsar" | "desbanear" => ok::<ExpulsarParams>(nombre, args),
        "banear" => ok::<BanearParams>(nombre, args),
        "silenciar" => ok::<SilenciarParams>(nombre, args),
        "cambiar_apodo" => ok::<CambiarApodoParams>(nombre, args),
        "editar_servidor" => ok::<EditarServidorParams>(nombre, args),
        "crear_invitacion" => ok::<CrearInvitacionParams>(nombre, args),
        "borrar_invitacion" => ok::<BorrarInvitacionParams>(nombre, args),
        "crear_webhook" => ok::<CrearWebhookParams>(nombre, args),
        "borrar_webhook" => ok::<BorrarWebhookParams>(nombre, args),
        _ => Err(format!("Unknown action: «{nombre}»")),
    }
}

/// Esquema JSON de los argumentos de una herramienta de escritura (el mismo tipo
/// que valida `validar_args`), o `None` si no es de escritura.
pub fn esquema_args(nombre: &str) -> Option<serde_json::Value> {
    fn de<T: schemars::JsonSchema>() -> Option<serde_json::Value> {
        serde_json::to_value(schemars::schema_for!(T)).ok()
    }
    match nombre {
        "guardar_plantilla_desde_plan" => de::<GuardarPlantillaPlanParams>(),
        "guardar_plantilla_desde_snapshot" => de::<GuardarPlantillaSnapshotParams>(),
        "crear_snapshot" => de::<ServidorParams>(),
        "aplicar_restauracion" => de::<ApplyRestoreParams>(),
        "elegir_servidor" => de::<ElegirServidorParams>(),
        "enviar_mensaje" => de::<EnviarMensajeParams>(),
        "crear_post_foro" => de::<CrearPostForoParams>(),
        "editar_etiquetas_foro" => de::<EditarEtiquetasForoParams>(),
        "etiquetar_post" => de::<EtiquetarPostParams>(),
        "crear_encuesta" => de::<CrearEncuestaParams>(),
        "cerrar_encuesta" => de::<EncuestaMensajeParams>(),
        "crear_evento" => de::<CrearEventoParams>(),
        "editar_evento" => de::<EditarEventoParams>(),
        "cancelar_evento" => de::<CancelarEventoParams>(),
        "editar_mensaje" => de::<EditarMensajeParams>(),
        "reaccionar" | "quitar_reaccion" => de::<ReaccionParams>(),
        "enviar_dm" => de::<EnviarDmParams>(),
        "avisar" => de::<AvisarParams>(),
        "borrar_mensaje" | "fijar_mensaje" | "desfijar_mensaje" => de::<MensajeParams>(),
        "borrar_mensajes" => de::<BorrarMensajesParams>(),
        "crear_canal" => de::<CrearCanalParams>(),
        "editar_canal" => de::<EditarCanalParams>(),
        "borrar_canal" => de::<CanalParams>(),
        "ordenar_canales" | "ordenar_roles" => de::<OrdenarParams>(),
        "crear_rol" => de::<CrearRolParams>(),
        "editar_rol" => de::<EditarRolParams>(),
        "borrar_rol" => de::<RolParams>(),
        "dar_rol" | "quitar_rol" => de::<RolMiembroParams>(),
        "permiso_canal" => de::<PermisoCanalParams>(),
        "quitar_permiso_canal" => de::<QuitarPermisoCanalParams>(),
        "expulsar" | "desbanear" => de::<ExpulsarParams>(),
        "banear" => de::<BanearParams>(),
        "silenciar" => de::<SilenciarParams>(),
        "cambiar_apodo" => de::<CambiarApodoParams>(),
        "editar_servidor" => de::<EditarServidorParams>(),
        "crear_invitacion" => de::<CrearInvitacionParams>(),
        "borrar_invitacion" => de::<BorrarInvitacionParams>(),
        "crear_webhook" => de::<CrearWebhookParams>(),
        "borrar_webhook" => de::<BorrarWebhookParams>(),
        _ => None,
    }
}

/// Una línea por herramienta de escritura con sus argumentos (nombre, tipo,
/// obligatorio u opcional y su descripción), sacada del esquema de sus params:
/// así el asistente no adivina argumentos (antes solo se documentaban cuatro).
/// `guild_id` se omite: siempre se usa el servidor activo.
pub fn firmas_escritura() -> String {
    firmas_de(HERRAMIENTAS_ESCRITURA)
}

/// Como `firmas_escritura` pero solo para las herramientas indicadas.
pub fn firmas_de(herramientas: &[&str]) -> String {
    fn tipo(v: &serde_json::Value) -> String {
        match v.get("type") {
            Some(serde_json::Value::String(t)) if t == "array" => {
                let item = v.get("items").map(tipo).unwrap_or_else(|| "any".into());
                format!("list of {item}")
            }
            Some(serde_json::Value::String(t)) => t.clone(),
            Some(serde_json::Value::Array(ts)) => ts
                .iter()
                .filter_map(|t| t.as_str())
                .filter(|t| *t != "null")
                .collect::<Vec<_>>()
                .join("|"),
            _ => "any".into(),
        }
    }
    let mut lineas = Vec::new();
    for h in HERRAMIENTAS_ESCRITURA {
        if *h == "elegir_servidor" || !herramientas.contains(h) {
            continue;
        }
        let Some(esquema) = esquema_args(h) else {
            continue;
        };
        let requeridos: Vec<&str> = esquema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        let mut args = Vec::new();
        if let Some(props) = esquema["properties"].as_object() {
            for (campo, def) in props {
                if campo == "guild_id" {
                    continue;
                }
                let oblig = if requeridos.contains(&campo.as_str()) {
                    "required"
                } else {
                    "optional"
                };
                let mut texto = format!("{campo} ({}, {oblig})", tipo(def));
                if let Some(d) = def.get("description").and_then(|d| d.as_str()) {
                    let d: String = d.split_whitespace().collect::<Vec<_>>().join(" ");
                    texto.push_str(&format!(": {d}"));
                }
                args.push(texto);
            }
        }
        lineas.push(format!(
            "- `{h}`: {}",
            if args.is_empty() {
                "no arguments".into()
            } else {
                args.join("; ")
            }
        ));
    }
    lineas.join("\n")
}
