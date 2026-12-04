//! Servidor MCP de ARGUS (herramientas que usa el binario `argus-mcp`).
//!
//! Lee la misma base de datos que la app, así que funciona con la app cerrada.
//! El token del bot nunca sale de aquí: ni en respuestas, ni en logs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rmcp::{
    handler::server::wrapper::Parameters,
    model::{Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ServerHandler,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;

use crate::commands::{self, sincronizar_guilds, token_del_bot_activo};
use crate::discord::{DatosCanal, DatosRol};
use crate::i18n;
use crate::propuesta::{
    orden_de_ejecucion, EstadoAccion, Nombres, Propuesta, ResultadoAccion, ResumenPropuesta,
};
use crate::state::{AppState, Channel, Guild, Member, Role};

/// Respuesta de cada herramienta cuando no hay ningún bot activo.
pub const SIN_BOT: &str = "No active bot in ARGUS: add or choose one in the app";

/// Respuesta cuando una herramienta no recibe `guild_id` y no hay servidor activo.
pub const SIN_SERVIDOR: &str =
    "No active server in ARGUS: pass `guild_id` or choose one with `elegir_servidor`";

/// Mensajes que devuelve `leer_mensajes` como máximo.
/// Máximo de `leer_mensajes` por llamada (más de 50 se lee paginando).
const MENSAJES_MAX: usize = 500;
/// Lo que devuelve `leer_mensajes` si no se indica `limite`.
const MENSAJES_DEFECTO: usize = 50;
/// Mensajes revisados por canal en `buscar_mensajes` (por defecto y máximo).
const BUSQUEDA_DEFECTO: usize = 100;
/// «Todos» en la búsqueda: el historial completo, hasta este tope por canal.
pub const BUSQUEDA_MAX: usize = 5000;
/// Caracteres máximos del fragmento que devuelve `buscar_mensajes`.
const FRAGMENTO_MAX: usize = 160;
/// Miembros por defecto y máximo de `listar_miembros`.
const MIEMBROS_DEFECTO: usize = 25;
const MIEMBROS_MAX: usize = 100;

mod canales_roles;
mod contexto;
mod herramientas;
mod lectura;
mod mensajes;
mod moderacion_servidor;
mod parametros;
mod propuestas;
mod registro;
mod utilidades;

pub use contexto::ArgusMcp;
pub use herramientas::{nombres_registrados, INSTRUCCIONES};
pub use parametros::*;
pub use registro::{
    esquema_args, firmas_de, firmas_escritura, validar_accion, HERRAMIENTAS_ESCRITURA,
    HERRAMIENTAS_LECTURA,
};
pub(crate) use utilidades::{audit_channel_permissions, tipo_de_overwrite};

use parametros::{bits_opcionales, color_opcional};
use registro::{args_de, comprobar_escritura};
use utilidades::*;

#[cfg(test)]
#[path = "../mcp_tests_nuevo.rs"]
mod tests_mcp_nuevo;

#[cfg(test)]
mod tests {
    include!("tests_1.rs");
    include!("tests_2.rs");
    include!("tests_3.rs");
    include!("tests_4.rs");
}

#[cfg(test)]
mod tests_firmas {
    use super::*;

    #[test]
    fn firmas_cubren_todas_las_de_escritura_con_sus_obligatorios() {
        let f = firmas_escritura();
        println!("{f}");
        for h in HERRAMIENTAS_ESCRITURA
            .iter()
            .filter(|h| **h != "elegir_servidor")
        {
            assert!(f.contains(&format!("- `{h}`:")), "falta {h}");
            assert!(esquema_args(h).is_some(), "sin esquema {h}");
        }
        // La que falló en la prueba real: `posiciones` es obligatorio.
        let ordenar = f
            .lines()
            .find(|l| l.starts_with("- `ordenar_roles`"))
            .unwrap();
        assert!(
            ordenar.contains("posiciones (") && ordenar.contains("required"),
            "{ordenar}"
        );
        let canal = f
            .lines()
            .find(|l| l.starts_with("- `crear_canal`"))
            .unwrap();
        assert!(canal.contains("nombre (string, required)"), "{canal}");
        assert!(!f.contains("guild_id"));
    }
}
