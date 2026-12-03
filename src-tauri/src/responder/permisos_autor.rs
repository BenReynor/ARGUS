//! Permisos reales que necesita el autor de una orden de Discord.
//!
//! Una sola tabla dice qué permiso exige cada herramienta y dónde se calcula:
//! en el servidor o en el canal de la acción (su `channel_id`, la categoría
//! destino, el canal del webhook, de la invitación, del evento, el foro del
//! post o el canal de la orden). Una herramienta que no está en la tabla se
//! rechaza: nunca se aplica por defecto.

use crate::discord::{calcular_permisos, pedir_json};
use crate::i18n::tr;
use crate::propuesta::{clave, ordenar_propuesta, Nombres, Propuesta};
use crate::state::{Channel, Member, Role};

use super::{Conversador, Entrada};

/// Dónde se calculan los permisos de una herramienta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ambito {
    /// Permisos del servidor (roles del autor, sin overwrites).
    Servidor,
    /// La acción siempre tiene canal; si no se puede resolver, se rechaza.
    Canal,
    /// En el canal si la acción nombra uno; si no, en el servidor.
    CanalOpcional,
}

type Requisito = (u32, &'static str);

const VER: Requisito = (10, "View Channel");
const ENVIAR: Requisito = (11, "Send Messages");
const REACCIONAR: Requisito = (6, "Add Reactions");
const INVITAR: Requisito = (0, "Create Instant Invite");
const EXPULSAR: Requisito = (1, "Kick Members");
const BANEAR: Requisito = (2, "Ban Members");
const CANALES: Requisito = (4, "Manage Channels");
const SERVIDOR: Requisito = (5, "Manage Server");
const MENSAJES: Requisito = (13, "Manage Messages");
const APODOS: Requisito = (27, "Manage Nicknames");
const ROLES: Requisito = (28, "Manage Roles");
const WEBHOOKS: Requisito = (29, "Manage Webhooks");
const EVENTOS: Requisito = (33, "Manage Events");
const HILOS: Requisito = (34, "Manage Threads");
const MODERAR: Requisito = (40, "Moderate Members");

/// Tabla única herramienta → permisos de Discord del autor y ámbito del cálculo.
/// `None`: la herramienta no se puede ordenar desde Discord.
pub(crate) fn requisitos_orden(herramienta: &str) -> Option<(&'static [Requisito], Ambito)> {
    use Ambito::*;
    Some(match herramienta {
        "enviar_mensaje" | "crear_encuesta" | "crear_post_foro" | "avisar" => {
            (&[VER, ENVIAR], Canal)
        }
        // Escribe en privado en nombre del servidor desde el canal de la orden.
        "enviar_dm" => (&[VER, ENVIAR, MODERAR], Canal),
        // Mensajes que no son del autor (los publica el bot u otros miembros).
        "editar_mensaje" | "cerrar_encuesta" | "borrar_mensaje" | "borrar_mensajes"
        | "fijar_mensaje" | "desfijar_mensaje" => (&[VER, MENSAJES], Canal),
        "reaccionar" | "quitar_reaccion" => (&[VER, REACCIONAR], Canal),
        "etiquetar_post" => (&[VER, HILOS], Canal),
        "editar_etiquetas_foro" | "editar_canal" | "borrar_canal" => (&[VER, CANALES], Canal),
        "permiso_canal" | "quitar_permiso_canal" => (&[VER, CANALES, ROLES], Canal),
        "crear_webhook" | "borrar_webhook" => (&[VER, WEBHOOKS], Canal),
        "crear_invitacion" => (&[VER, INVITAR], Canal),
        "borrar_invitacion" => (&[VER, CANALES, SERVIDOR], Canal),
        "crear_canal" | "ordenar_canales" => (&[CANALES], CanalOpcional),
        "crear_evento" | "editar_evento" | "cancelar_evento" => (&[EVENTOS], CanalOpcional),
        "crear_rol" | "editar_rol" | "borrar_rol" | "ordenar_roles" | "dar_rol" | "quitar_rol" => {
            (&[ROLES], Servidor)
        }
        "cambiar_apodo" => (&[APODOS], Servidor),
        "silenciar" => (&[MODERAR], Servidor),
        "expulsar" => (&[EXPULSAR], Servidor),
        "banear" | "desbanear" => (&[BANEAR], Servidor),
        "editar_servidor" => (&[SERVIDOR], Servidor),
        "aplicar_restauracion" => (&[CANALES, ROLES, SERVIDOR], Servidor),
        _ => return None,
    })
}

/// Campos de argumentos que nombran un canal o una categoría.
const CAMPOS_CANAL: &[&str] = &["channel_id", "categoria_id", "parent", "canal_id"];

/// Datos que se consultan a Discord una sola vez por comprobación.
#[derive(Default)]
struct Consultas {
    webhooks: Option<Vec<crate::mensajes::Webhook>>,
    invitaciones: Option<Vec<crate::mensajes::Invitacion>>,
    eventos: Option<Vec<serde_json::Value>>,
}

/// Permisos efectivos del autor en un canal: roles y overwrites del canal
/// (@everyone, roles y miembro). Si el canal está en una categoría, se exige
/// también el permiso en la categoría: así una denegación de la categoría
/// nunca queda ignorada, esté o no sincronizado el canal.
fn permisos_en_canal(
    gid: &str,
    owner: Option<&str>,
    miembro: &Member,
    roles: &[Role],
    canal: &Channel,
    conocidos: &[&Channel],
) -> u64 {
    let mut bits = crate::mcp::audit_channel_permissions(gid, owner, miembro, roles, canal);
    if let Some(padre) = canal
        .parent_id
        .as_deref()
        .and_then(|id| conocidos.iter().find(|c| c.id == id))
    {
        bits &= crate::mcp::audit_channel_permissions(gid, owner, miembro, roles, padre);
    }
    bits
}

fn buscar_canal<'a>(
    virtuales: &'a [Channel],
    canales: &'a [Channel],
    original: &str,
    resuelto: &str,
) -> Option<&'a Channel> {
    let mismo_nombre =
        |c: &&Channel, t: &str| clave(&c.name) == clave(t.trim().trim_start_matches('#'));
    virtuales
        .iter()
        .rev()
        .find(|c| mismo_nombre(c, original))
        .or_else(|| {
            virtuales
                .iter()
                .rev()
                .chain(canales.iter())
                .find(|c| c.id == resuelto || mismo_nombre(c, resuelto))
        })
}

impl Conversador {
    /// Comprueba, antes de escribir nada, que el autor tiene en Discord cada
    /// permiso que exige cada acción de la propuesta, y la jerarquía de roles.
    pub(super) async fn comprobar_permisos_autor(
        &self,
        e: &Entrada,
        propuesta: &Propuesta,
        idioma: &str,
    ) -> Result<(), String> {
        let gid = e.guild_id.to_string();
        let autor = e.msg.autor_id.to_string();
        let base = self.base_url.as_deref();
        let owner = crate::discord::fetch_guild_owner_id(&self.token, base, &gid).await?;
        if owner.as_deref() == Some(autor.as_str()) {
            return Ok(());
        }
        let roles = crate::discord::fetch_guild_roles(&self.token, base, &gid).await?;
        let miembro = crate::discord::fetch_guild_member(&self.token, base, &gid, &autor).await?;
        let canales = crate::discord::fetch_guild_channels(&self.token, base, &gid).await?;
        self.comprobar_permisos_acciones(
            e,
            propuesta,
            idioma,
            owner.as_deref(),
            &roles,
            &miembro,
            &canales,
        )
        .await?;
        let global = calcular_permisos(&gid, owner.as_deref(), &autor, &roles, &miembro.roles);
        self.comprobar_jerarquia_autor(&gid, owner.as_deref(), &roles, &miembro, propuesta, global)
            .await
            .map_err(|motivo| tr(idioma, &motivo))
    }

    /// Solo los permisos de la tabla (sin jerarquía), acción por acción y en
    /// el orden de ejecución, para contar los canales que crea la propuesta.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn comprobar_permisos_acciones(
        &self,
        e: &Entrada,
        propuesta: &Propuesta,
        idioma: &str,
        owner: Option<&str>,
        roles: &[Role],
        miembro: &Member,
        canales: &[Channel],
    ) -> Result<(), String> {
        let gid = e.guild_id.to_string();
        let global = calcular_permisos(&gid, owner, &miembro.user_id, roles, &miembro.roles);
        let nombres = Nombres::desde(roles, canales);
        let sin_canal = || {
            tr(
                idioma,
                "Could not verify the destination channel permissions",
            )
        };
        let mut virtuales: Vec<Channel> = Vec::new();
        let mut consultas = Consultas::default();
        for accion in &ordenar_propuesta(propuesta).acciones {
            let h = accion.herramienta.as_str();
            let Some((requisitos, ambito)) = requisitos_orden(h) else {
                return Err(tr(
                    idioma,
                    &format!("Could not verify author permissions for action «{h}»"),
                ));
            };
            let resueltos = nombres
                .resolver_args(h, &accion.args)
                .unwrap_or_else(|_| accion.args.clone());
            // Lugares donde se exige el permiso: `None` es el servidor.
            let mut lugares: Vec<Option<Channel>> = Vec::new();
            if ambito != Ambito::Servidor {
                let ids = self
                    .canales_de_accion(e, h, &accion.args, &resueltos, &mut consultas)
                    .await
                    .map_err(|motivo| tr(idioma, &motivo))?;
                for (original, resuelto) in &ids {
                    let canal = buscar_canal(&virtuales, canales, original, resuelto)
                        .ok_or_else(sin_canal)?;
                    lugares.push(Some(canal.clone()));
                }
                if lugares.is_empty() && ambito == Ambito::Canal {
                    return Err(sin_canal());
                }
            }
            // Reordenar canales es un cambio del servidor además de cada canal.
            if lugares.is_empty() || h == "ordenar_canales" {
                lugares.push(None);
            }
            let conocidos: Vec<&Channel> = virtuales.iter().rev().chain(canales.iter()).collect();
            for lugar in &lugares {
                let bits = match lugar {
                    Some(c) => permisos_en_canal(&gid, owner, miembro, roles, c, &conocidos),
                    None => global,
                };
                for (bit, nombre) in requisitos {
                    if bits & (1u64 << bit) == 0 {
                        let sitio = match lugar {
                            Some(c) => format!("#{}", c.name),
                            None if !e.servidor.is_empty() => e.servidor.clone(),
                            None => gid.clone(),
                        };
                        let nombre = tr(idioma, nombre);
                        return Err(tr(
                            idioma,
                            &format!("The author is missing the permission «{nombre}» in {sitio}"),
                        ));
                    }
                }
            }
            if h == "crear_canal" {
                if let Some(nombre) = accion.args.get("nombre").and_then(|v| v.as_str()) {
                    let padre = lugares.first().cloned().flatten();
                    let mut nuevo = Channel {
                        id: nombre.to_string(),
                        name: nombre.to_string(),
                        channel_type: 0,
                        parent_id: padre.as_ref().map(|c| c.id.clone()),
                        position: 0,
                        overwrites: padre.and_then(|c| c.overwrites),
                        permissions_bitfield: None,
                        topic: None,
                    };
                    aplicar_overwrites_nuevos(&mut nuevo, &accion.args, &gid, roles)?;
                    virtuales.push(nuevo);
                }
            }
        }
        Ok(())
    }

    /// Canales de una acción como (texto original, ID resuelto). Los que no van
    /// en los argumentos se consultan a Discord; si no aparecen, es un error.
    async fn canales_de_accion(
        &self,
        e: &Entrada,
        h: &str,
        args: &serde_json::Value,
        resueltos: &serde_json::Value,
        consultas: &mut Consultas,
    ) -> Result<Vec<(String, String)>, String> {
        const SIN_CANAL: &str = "Could not verify the destination channel permissions";
        let gid = e.guild_id.to_string();
        let base = self.base_url.as_deref();
        let texto = |v: &serde_json::Value| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let mut ids = Vec::new();
        for campo in CAMPOS_CANAL {
            if let Some(original) = texto(&args[*campo]) {
                let resuelto = texto(&resueltos[*campo]).unwrap_or_else(|| original.clone());
                ids.push((original, resuelto));
            }
        }
        match h {
            "ordenar_canales" => {
                for (i, p) in args["posiciones"]
                    .as_array()
                    .ok_or(SIN_CANAL)?
                    .iter()
                    .enumerate()
                {
                    let original = texto(&p["id"]).ok_or(SIN_CANAL)?;
                    let resuelto = texto(&resueltos["posiciones"][i]["id"])
                        .unwrap_or_else(|| original.clone());
                    ids.push((original, resuelto));
                }
            }
            "avisar" | "enviar_dm" => {
                let origen = e.msg.canal_id.to_string();
                ids.push((origen.clone(), origen));
            }
            "borrar_webhook" => {
                let id = texto(&args["webhook_id"]).ok_or(SIN_CANAL)?;
                if consultas.webhooks.is_none() {
                    consultas.webhooks =
                        Some(crate::mensajes::fetch_webhooks(&self.token, base, &gid).await?);
                }
                let canal = consultas
                    .webhooks
                    .iter()
                    .flatten()
                    .find(|w| w.id == id)
                    .and_then(|w| w.channel_id.clone())
                    .ok_or(SIN_CANAL)?;
                ids.push((canal.clone(), canal));
            }
            "borrar_invitacion" => {
                let codigo = texto(&args["codigo"]).ok_or(SIN_CANAL)?;
                if consultas.invitaciones.is_none() {
                    consultas.invitaciones =
                        Some(crate::mensajes::fetch_invites(&self.token, base, &gid).await?);
                }
                let canal = consultas
                    .invitaciones
                    .iter()
                    .flatten()
                    .find(|i| i.code == codigo)
                    .and_then(|i| i.channel_id.clone())
                    .ok_or(SIN_CANAL)?;
                ids.push((canal.clone(), canal));
            }
            "etiquetar_post" => {
                let post = texto(&args["post_id"])
                    .and_then(|p| p.parse::<u64>().ok())
                    .ok_or(SIN_CANAL)?;
                let datos = pedir_json(
                    &self.token,
                    base,
                    twilight_http::routing::Route::GetChannel { channel_id: post },
                    None,
                )
                .await?;
                if datos["guild_id"].as_str().is_some_and(|g| g != gid) {
                    return Err(SIN_CANAL.into());
                }
                // Un post es un hilo: sus permisos son los de su foro.
                let foro = texto(&datos["parent_id"]).ok_or(SIN_CANAL)?;
                ids.push((foro.clone(), foro));
            }
            "editar_evento" | "cancelar_evento" => {
                let id = texto(&args["evento_id"]).ok_or(SIN_CANAL)?;
                if consultas.eventos.is_none() {
                    consultas.eventos =
                        Some(crate::eventos::listar(&self.token, base, &gid).await?);
                }
                let evento = consultas
                    .eventos
                    .iter()
                    .flatten()
                    .find(|v| v["id"].as_str() == Some(id.as_str()))
                    .ok_or(SIN_CANAL)?;
                // Un evento externo no tiene canal: basta el permiso del servidor.
                if let Some(canal) = texto(&evento["canal_id"]) {
                    ids.push((canal.clone(), canal));
                }
            }
            _ => {}
        }
        Ok(ids)
    }
}

/// Añade al canal que se va a crear los overwrites de su propia acción.
fn aplicar_overwrites_nuevos(
    nuevo: &mut Channel,
    args: &serde_json::Value,
    gid: &str,
    roles: &[Role],
) -> Result<(), String> {
    let Some(permisos) = args.get("permisos").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    let overwrites = nuevo.overwrites.get_or_insert_with(Vec::new);
    for permiso in permisos {
        let objetivo = permiso
            .get("objetivo")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let tipo = permiso.get("tipo").and_then(|v| v.as_str()).unwrap_or("");
        let id = if objetivo == "@everyone" {
            gid.to_string()
        } else if tipo == "rol" {
            roles
                .iter()
                .find(|r| r.id == objetivo || r.name.eq_ignore_ascii_case(objetivo))
                .map(|r| r.id.clone())
                .unwrap_or_else(|| objetivo.to_string())
        } else {
            objetivo.to_string()
        };
        let bits = |campo: &str| -> Result<String, String> {
            match permiso.get(campo) {
                None => Ok("0".into()),
                Some(v) => serde_json::from_value::<crate::mcp::PermisosParam>(v.clone())
                    .map_err(|e| e.to_string())?
                    .a_bits(),
            }
        };
        let tipo_num = u8::from(tipo == "miembro");
        overwrites.retain(|o| o.id != id || o.type_ != tipo_num);
        overwrites.push(crate::state::Overwrite {
            id,
            type_: tipo_num,
            allow: bits("permitir")?,
            deny: bits("denegar")?,
        });
    }
    Ok(())
}
