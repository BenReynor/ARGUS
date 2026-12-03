use std::collections::HashMap;

use super::Conversador;
use crate::commands::{rango_mas_alto, rango_rol};
use crate::discord::{buscar_miembro, fetch_guild_members};
use crate::propuesta::{orden_de_ejecucion, Nombres, Propuesta};
use crate::state::{Member, Role};

const ROL_SUPERIOR: &str = "The target role is equal to or above the author's highest role";
const MIEMBRO_SUPERIOR: &str = "The target member is equal to or above the author's highest role";
const SIN_JERARQUIA: &str = "Could not verify the author's role hierarchy";

impl Conversador {
    pub(super) async fn comprobar_jerarquia_autor(
        &self,
        guild: &str,
        owner: Option<&str>,
        roles: &[Role],
        autor: &Member,
        propuesta: &Propuesta,
        permisos: u64,
    ) -> Result<(), String> {
        let owner = owner.ok_or(SIN_JERARQUIA)?;
        let tope = rango_mas_alto(roles, autor);
        let comprobar_rol = |id: &str, posicion: Option<u64>| {
            // La resolución usa un ID vacío para un rol que se creará primero,
            // en la parte inferior de la jerarquía.
            if id.is_empty() {
                return tope.filter(|r| r.0 > 0).map(|_| ()).ok_or(ROL_SUPERIOR);
            }
            let rol = roles.iter().find(|r| r.id == id).ok_or(SIN_JERARQUIA)?;
            match tope {
                Some(tope)
                    if rango_rol(rol) < tope
                        && posicion.is_none_or(|n| n < tope.0.max(0) as u64) =>
                {
                    Ok(())
                }
                _ => Err(ROL_SUPERIOR),
            }
        };
        let mut nombres = Nombres::desde(roles, &[]);
        nombres.olvidar_nombres_creados(propuesta);
        let mut miembros = HashMap::new();
        let mut registrados = false;
        let base = self.base_url.as_deref();
        for indice in orden_de_ejecucion(propuesta) {
            let accion = &propuesta.acciones[indice];
            let args = &accion.args;
            let campo = |nombre| args[nombre].as_str().map(str::trim).ok_or(SIN_JERARQUIA);
            let herramienta = accion.herramienta.as_str();
            let mut objetivos_miembro = Vec::new();
            match herramienta {
                "editar_rol" | "borrar_rol" | "dar_rol" | "quitar_rol" => {
                    let rol = campo("role_id")?;
                    if rol.is_empty() {
                        return Err(SIN_JERARQUIA.into());
                    }
                    let id = nombres.resolver_args(herramienta, args)?;
                    comprobar_rol(id["role_id"].as_str().ok_or(SIN_JERARQUIA)?.trim(), None)?;
                    if matches!(herramienta, "dar_rol" | "quitar_rol") {
                        let usuario = campo("user_id")?;
                        // Un miembro puede gestionarse sus roles inferiores.
                        objetivos_miembro.push((usuario.to_string(), false, true));
                    }
                }
                "ordenar_roles" => {
                    let p: crate::mcp::OrdenarParams =
                        serde_json::from_value(args.clone()).map_err(|_| SIN_JERARQUIA)?;
                    for rol in p.posiciones {
                        if rol.id.trim().is_empty() {
                            return Err(SIN_JERARQUIA.into());
                        }
                        comprobar_rol(rol.id.trim(), Some(rol.posicion))?;
                    }
                }
                "expulsar" | "banear" | "silenciar" | "cambiar_apodo" => {
                    objetivos_miembro.push((
                        campo("user_id")?.to_string(),
                        herramienta == "banear",
                        herramienta == "cambiar_apodo",
                    ));
                }
                "permiso_canal" | "quitar_permiso_canal" => {
                    let id = campo("target_id")?;
                    if id.is_empty() {
                        return Err(SIN_JERARQUIA.into());
                    }
                    if crate::mcp::tipo_de_overwrite(campo("tipo")?)? == 0 {
                        if id != guild {
                            // Solo se resuelve el rol: el canal puede haberse creado también.
                            let args_rol =
                                serde_json::json!({"target_id": id, "tipo": args["tipo"]});
                            let resueltos = nombres.resolver_args(herramienta, &args_rol)?;
                            comprobar_rol(
                                resueltos["target_id"].as_str().ok_or(SIN_JERARQUIA)?,
                                None,
                            )?;
                        }
                    } else {
                        objetivos_miembro.push((id.to_string(), false, true));
                    }
                }
                "crear_canal" => {
                    if let Some(overwrites) = args["permisos"].as_array() {
                        for permiso in overwrites {
                            let objetivo = permiso["objetivo"]
                                .as_str()
                                .map(str::trim)
                                .ok_or(SIN_JERARQUIA)?;
                            match permiso["tipo"].as_str() {
                                Some("rol") if objetivo != "@everyone" && objetivo != guild => {
                                    let id = nombres.resolver_objetivo(objetivo, "rol")?;
                                    comprobar_rol(&id, None)?;
                                }
                                Some("miembro") => {
                                    if !registrados {
                                        let lista =
                                            fetch_guild_members(&self.token, base, guild).await?;
                                        nombres.registrar_miembros(&lista);
                                        registrados = true;
                                    }
                                    let id = nombres.resolver_objetivo(objetivo, "miembro")?;
                                    objetivos_miembro.push((id, false, true));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                // El motor de restauración resuelve sus propios objetivos al aplicar.
                "aplicar_restauracion" => {
                    return Err("Only the server owner can restore a snapshot from Discord".into());
                }
                _ => {}
            }
            if matches!(herramienta, "crear_rol" | "editar_rol") {
                if let Some(bits) = args.get("permisos").filter(|v| !v.is_null()) {
                    let solicitados =
                        serde_json::from_value::<crate::mcp::PermisosParam>(bits.clone())
                            .map_err(|_| SIN_JERARQUIA)?
                            .a_bits()?
                            .parse::<u64>()
                            .map_err(|_| SIN_JERARQUIA)?;
                    if solicitados & !permisos != 0 {
                        return Err("The author cannot grant permissions they do not have".into());
                    }
                }
                if herramienta == "crear_rol" {
                    nombres.registrar_rol(campo("nombre")?, "");
                }
            }
            for (id, admitir_ausente, permitir_al_autor) in objetivos_miembro {
                if id == owner {
                    return Err("That cannot be done to the server owner".into());
                }
                if !miembros.contains_key(&id) {
                    let miembro =
                        buscar_miembro(&self.token, base, guild, &id, admitir_ausente).await?;
                    miembros.insert(id.clone(), miembro);
                }
                let Some(objetivo) = &miembros[&id] else {
                    if admitir_ausente {
                        continue;
                    }
                    return Err(SIN_JERARQUIA.into());
                };
                if objetivo.user_id == owner {
                    return Err("That cannot be done to the server owner".into());
                }
                if permitir_al_autor && objetivo.user_id == autor.user_id {
                    continue;
                }
                if rango_mas_alto(roles, objetivo) >= tope {
                    return Err(MIEMBRO_SUPERIOR.into());
                }
            }
        }
        Ok(())
    }
}
