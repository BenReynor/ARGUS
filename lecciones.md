# Lecciones aprendidas — memoria del proyecto

Cada lección evita repetir un error ya corregido (corrección única de errores).
El agente lee este archivo antes de cada tarea, así que escribe aquí TODO lo que
no quieras que vuelva a pasar. El dedalo añade una entrada automática cuando
una tarea queda bloqueada ([B]).

Formato recomendado:
- Síntoma: qué falló.
- Causa: por qué falló.
- Prevención: qué hacer para no repetirlo (o qué cambiar en plan.md).
- Prueba: cómo verificar que está resuelto (test/check).

Añade las tuyas con el botón "+ Nueva lección" de la pestaña Memoria, o a mano.
- Síntoma: `cargo` falla con "could not find Cargo.toml" desde la raíz.
  Causa: es una app Tauri; el crate Rust vive en `src-tauri/`.
  Prevención: usa `cargo check --manifest-path src-tauri/Cargo.toml` (igual para fmt/test) o trabaja dentro de `src-tauri/`.
  Prueba: el gate de Dédalo corre cargo fmt/check/test en src-tauri.

- Síntoma: "future cannot be sent between threads safely" en un `#[tauri::command]`.
  Causa: un `std::sync::MutexGuard` (o un `Box<dyn Error>` sin `Send + Sync`) sigue vivo a través de un `.await`; `drop(guard)` no basta.
  Prevención: toma el lock dentro de un bloque `{ ... }` o clona los datos antes del `.await`; usa el alias `DynError` de state.rs.
  Prueba: `cargo check` sin errores.

- Síntoma: "cannot find module or crate `log`" al registrar un error.
  Causa: `log` no está en Cargo.toml; el proyecto usa `tracing`.
  Prevención: usa `tracing::error!` / `tracing::info!`; no añadas dependencias sin que la tarea lo pida.
  Prueba: `cargo check --manifest-path src-tauri/Cargo.toml`.

> 23 lecciones antiguas archivadas en .dedalo/estado/archivo/lecciones-20261203-003552.md

## 2026-11-19 16:01 — Tarea bloqueada: Informe visual y correcciones aprobadas
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 11: [GATE] ✗ juez: criterio NO cumplido (Falta la vista de hallazgos y el flujo de corrección, aprobación y comprobación posterior.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:06 — Corregida en reintento: Explicar la auditoría a la IA sin concederle escrituras
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (No existe la herramienta MCP para consultar el informe ni sus pruebas de lectura sin cambios.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (No existe la herramienta MCP para consultar el informe ni sus pruebas de lectura sin cambios.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-11-19 16:11 — Tarea bloqueada: Catálogo de conectores y capacidades reales
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 13: [GATE] ✗ juez: criterio NO cumplido (El catálogo no está integrado: no permite habilitar varios conectores ni probarlos desde diagnóstico.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:14 — Tarea bloqueada: Vincular cuentas y permisos sin compartir credenciales con la IA
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 14: [GATE] ✗ juez: criterio NO cumplido (Solo hay un catálogo sin conectores implementados; faltan autorización, credenciales, desconexión y pruebas.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:17 — Tarea bloqueada: Lectura de varios MCP con aislamiento entre servicios
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 15: [GATE] ✗ juez: criterio NO cumplido (Falta la capa multiconector con límites y aislamiento; tampoco existen los tests con dos MCP falsos.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:20 — Tarea bloqueada: Propuestas para configurar otros bots y comprobar su resultado
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 16: [GATE] ✗ juez: criterio NO cumplido (No existe el adaptador ni el flujo de propuestas, ejecución aprobada y verificación para otros bots.) warning: unused variable: `state` --> src/commands.rs:2346:5 | 2346 |     state: State<'_, AppState>, |     ^^^^^ help: if this is intentional, prefix it with an underscore: `_state` --> src/commands.rs:2369:5 2369 |     state: State<'_, AppState>, --> src/commands.rs:2532:5 2532 |     state: State<'_, AppState>,
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:31 — Tarea bloqueada: Motor de servicio opcional y una sola conexión por bot
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 19: [GATE] ✗ juez: criterio NO cumplido (No existe servicio independiente ni canal local; la interfaz indica que aún no está disponible.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 16:36 — Tarea bloqueada: Arranque opcional y diagnóstico del servicio
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 20: [GATE] ✗ juez: criterio NO cumplido (Faltan el servicio independiente, sus controles, el diagnóstico diferenciado y las pruebas correspondientes.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-19 17:39 — Tarea bloqueada: Historial de operaciones con estados compartidos
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 1: [GATE] ✗ juez: criterio NO cumplido (La regresión cambia el servidor antes de la propuesta; durante ella vuelve a fijar el mismo servidor.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 22:04 — Tarea bloqueada: Verificar canales y categorías tras crearlos o editarlos
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 2: [GATE] ✗ juez: criterio NO cumplido (La verificación no compara el tipo solicitado: puede marcar como verificado un canal creado con tipo incorrecto.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 22:18 — Tarea bloqueada: Verificar roles, posiciones y permisos
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 1: [GATE] ✗ juez: criterio NO cumplido (Falta un test de cambio de servidor a mitad de una operación de roles o permisos de canal.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 22:49 — Corregida en reintento: Diagnóstico de agentes y MCP
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (La sesión de MCP siempre queda sin comprobar; no se determina si está disponible.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (La sesión de MCP siempre queda sin comprobar; no se determina si está disponible.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                          
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-11-20 23:01 — Tarea bloqueada: Pantalla de diagnóstico
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: revisor_fail en la iteración 7: Los cambios cubren diagnóstico accesible, estados compartidos, progreso, reintentos y pruebas de resultados y cancelación; no veo secretos ni cambios ajenos evidentes. Hay un error en la vista: al fallar el diagnóstico global, los estados se marcan `unverified`, pero el botón de cada comprobación solo llama a `diagnostico_agentes`; reintentar comprobaciones de configuración, base de datos, keyring, Gateway o permisos las consulta al grupo incorrecto y no las actualiza.
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 23:09 — Tarea bloqueada: Plantillas propias: guardar desde el plan o desde un snapshot
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 8: [GATE] ✗ juez: criterio NO cumplido (La conversión rechaza snapshots válidos con canales de escenario u otros tipos no contemplados.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 23:22 — Tarea bloqueada: Aplicar una plantilla: ejecutar con el motor de propuestas
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 11: [GATE] ✗ juez: criterio NO cumplido (Solo existe la vista previa de la plantilla; falta conectarla al motor de propuestas y ejecutar su aplicación.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-20 23:32 — Corregida en reintento: Usar la biblioteca desde la IA
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (El test no ejecuta el descarte: solo comenta que no se guarda; tampoco prueba la interacción del agente falso.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (El test no ejecuta el descarte: solo comenta que no se guarda; tampoco prueba la interacción del agente falso.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-11-20 23:54 — Tarea bloqueada: Auditoría: preparar y aplicar correcciones
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 16: [GATE] ✗ juez: criterio NO cumplido (La propuesta se construye manualmente en el frontend, sin generarla con el motor existente.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 18:25 — Tarea bloqueada: Conectores: catálogo y vista
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 1: [GATE] ✗ [rust] cargo test falló error: test failed, to rerun pass `--lib` [GATE] ✗ juez: criterio NO cumplido (GitHub figura implementado, pero no tiene conector; el diagnóstico solo comprueba la conectividad pública.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 18:36 — Tarea bloqueada: Conectores: credenciales en el llavero
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 2: [GATE] ✗ [rust] cargo test falló error: test failed, to rerun pass `--lib` |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 20:34 — Corregida en reintento: Conectores: catálogo y vista
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (Faltan pruebas con un catálogo falso; se prueba el catálogo real y un conector falso.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (Faltan pruebas con un catálogo falso; se prueba el catálogo real y un conector falso.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                      
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-11-21 20:39 — Tarea bloqueada: Conectores: credenciales en el llavero
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 2: [GATE] ✗ juez: criterio NO cumplido (La activación solo guarda una selección; faltan credenciales cifradas y pruebas de expiración y revocación.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 20:41 — Tarea bloqueada: Conectores: lectura de varios MCP con aislamiento
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 3: [GATE] ✗ juez: criterio NO cumplido (Los agentes solo configuran el MCP de ARGUS; falta la capa de conectores habilitados y sus pruebas.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 20:48 — Tarea bloqueada: Conectores: propuestas para configurar otros bots
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 4: [GATE] ✗ juez: criterio NO cumplido (El módulo aislado no conecta la IA ni la aprobación del usuario y carece del test de escritura directa rechazada.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-21 21:03 — Tarea bloqueada: Servicio: proceso sin ventana con una sola conexión por bot
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 5: [GATE] ✗ juez: criterio NO cumplido (Falta el proceso sin ventana y su activación; las pruebas no usan un Gateway falso para doble arranque y parada.) |     ^^^^^^^^^^^^^ | = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default warning: use of deprecated function `base64::encode`: Use Engine::encode --> src/crypto.rs:46:16 46 |     Ok(base64::encode(combined)) |                ^^^^^^ = note: `#[warn(deprecated)]` on by default warning: use of deprecated function `base64::decode`: Use Engine::decode --> src/crypto.rs:52:28 52 |     let combined = base64::decode(ciphertext_b64) |                            ^^^^^^
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-11-23 00:56 — Corregida en reintento: Reacciones a mensajes
- Síntoma: El gate falló antes de pasar: [GATE] ✗ [rust] cargo test falló; [GATE] ✗ rust: 03_test_rust.py falló
- Causa: [GATE] ✗ [rust] cargo test falló thread 'tests_canales::timeout_al_crear_detecta_canal_reflejado_tarde' (3178009) panicked at src/tests_canales.rs:98:5: thread 'tests_canales::timeout_al_crear_busca_sin_repetir_post' (3178008) panicked at src/tests_canales.rs:50:5: ---- tests_canales::timeout_al_crear_detecta_canal_reflejado_tarde stdout ---- ---- tests_canales::timeout_al_crear_busca_sin_repetir_post stdout ---- [GATE] juez: agente=claude (MODELO_JUEZ no aplica a claude)
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 03_test_rust.py` antes de terminar (03_test_rust.py).

## 2026-12-03 01:06 — Tarea bloqueada: Las consultas no revelan canales restringidos
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 2: [GATE] ✗ juez: criterio NO cumplido (CONSULTA[canales] deja de funcionar en hilos porque la búsqueda del canal de respuesta falla.) [GATE] ⏱ 01_fmt_rust.py: 2.1 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 2.3 s [GATE] ⏱ 02_lint_node.py: 0.1 s [GATE] ⏱ 03_test_node.py: 7.1 s [GATE] ⏱ 03_test_rust.py: 29.5 s [GATE] ⏱ 04_tsc_node.py: 6.2 s [GATE] ⏱ 90_i18n.py: 0.3 s [GATE] juez: agente=codex (MODELO_JUEZ no aplica a codex) [GATE] ⏱ 98_criterio.sh: 42.3 s [GATE] ⏱ 99_custom.sh: 15.7 s
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-12-03 03:11 — Tarea bloqueada: Comando /ordenar para el modo ejecutar
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 3: [GATE] ✗ juez: criterio NO cumplido (/ordenar permite editar el servidor sin comprobar que el autor tenga el permiso Gestionar servidor.) [GATE] ⏱ 01_fmt_rust.py: 1.0 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 2.1 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 2.9 s [GATE] ⏱ 03_test_rust.py: 17.6 s [GATE] ⏱ 04_tsc_node.py: 4.2 s [GATE] ⏱ 90_i18n.py: 0.2 s [GATE] juez: agente=codex (MODELO_JUEZ no aplica a codex) [GATE] ⏱ 98_criterio.sh: 37.6 s [GATE] ⏱ 99_custom.sh: 8.9 s
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-12-03 03:57 — Tarea bloqueada: Comando /ordenar para el modo ejecutar
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 1: [GATE] ✗ juez: criterio NO cumplido (Al confirmar borrar_webhook, solo se comprueba el permiso global del autor y se ignoran los permisos del canal.) [GATE] ⏱ 01_fmt_rust.py: 0.9 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 1.0 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 2.9 s [GATE] ⏱ 03_test_rust.py: 16.6 s [GATE] ⏱ 04_tsc_node.py: 4.0 s [GATE] ⏱ 90_i18n.py: 0.2 s [GATE] juez: agente=codex (MODELO_JUEZ no aplica a codex) [GATE] ⏱ 98_criterio.sh: 70.9 s [GATE] ⏱ 99_custom.sh: 9.2 s
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-12-03 08:36 — Corregida en reintento: Modo Consultar con su interruptor y sus listas
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (Con Consultar apagado aún se leen mensajes de Discord; el test solo comprueba la lectura de roles.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (Con Consultar apagado aún se leen mensajes de Discord; el test solo comprueba la lectura de roles.) [GATE] ⏱ 01_fmt_rust.py: 0.7 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 0.4 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 3.1 s [GATE] ⏱ 03_test_rust.py: 16.8 s [GATE] ⏱ 04_tsc_node.py: 4.0 s [GATE] ⏱ 90_i18n.py: 0.2 s [GATE] juez: agente=codex (MODELO_JUEZ no aplica a codex) [GATE] ⏱ 98_criterio.sh: 19.5 s [GATE] ⏱ 99_custom.sh: 8.5 s
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-12-03 20:36 — Tarea bloqueada: Funciones añadidas: pestañas arriba y estado del Worker en una fila
- Síntoma: El agente no cumplió el criterio tras 2 intentos.
- Causa: gate_fail en la iteración 1: [GATE] ✗ juez: criterio NO cumplido (No existe sección Funciones añadidas con pestañas ni fila de estado del Worker en src; tampoco test de componente) [GATE] ⏱ 01_fmt_rust.py: 1.0 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 0.6 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 14.7 s [GATE] ⏱ 03_test_rust.py: 16.4 s [GATE] ⏱ 04_tsc_node.py: 3.9 s [GATE] ⏱ 90_i18n.py: 0.2 s [GATE] juez: agente=claude (MODELO_JUEZ no aplica a claude) [GATE] ⏱ 98_criterio.sh: 38.0 s [GATE] ⏱ 99_custom.sh: 8.4 s
- Prevención: Reformular la tarea en plan.md, dividirla en pasos más pequeños o revisar los criterios.

## 2026-12-03 21:55 — Corregida en reintento: Perfil de compilación final más pequeño
- Síntoma: El gate falló antes de pasar: [GATE] ✗ juez: criterio NO cumplido (El README no anota el tamaño del binario antes y después medido con cargo build --release.); [GATE] ✗ criterio: 98_criterio.sh falló
- Causa: [GATE] ✗ juez: criterio NO cumplido (El README no anota el tamaño del binario antes y después medido con cargo build --release.) [GATE] ⏱ 01_fmt_rust.py: 0.7 s [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 0.6 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 15.8 s [GATE] ⏱ 03_test_rust.py: 17.6 s [GATE] ⏱ 04_tsc_node.py: 4.0 s [GATE] ⏱ 90_i18n.py: 0.2 s [GATE] juez: agente=codex (MODELO_JUEZ no aplica a codex) [GATE] ⏱ 98_criterio.sh: 9.9 s [GATE] ⏱ 99_custom.sh: 8.5 s
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 98_criterio.sh` antes de terminar (98_criterio.sh).

## 2026-12-03 22:16 — Corregida en reintento: mcp.rs dividido en módulos por área
- Síntoma: El gate falló antes de pasar: [GATE] ✗ [rust] cargo test falló; [GATE] ✗ juez: criterio NO cumplido (Falta el test que compare la lista completa de herramientas y sus esquemas antes y después.); [GATE] ✗ rust: 03_test_rust.py fall
- Causa: [GATE] ✗ [rust] cargo test falló src/mass_kick/tests.rs:86:9: error: couldn't read `src/mass_kick/../mcp.rs`: No such file or directory (os error 2) src/mcp/tests_4.rs:547:1: error: unexpected closing delimiter: `}`: unexpected closing delimiter error: could not compile `argus` (lib test) due to 2 previous errors [GATE] ✗ juez: criterio NO cumplido (Falta el test que compare la lista completa de herramientas y sus esquemas antes y después.) [GATE] ⏱ 01_package_node.py: 0.0 s [GATE] ⏱ 02_check_rust.py: 3.5 s [GATE] ⏱ 02_lint_node.py: 0.0 s [GATE] ⏱ 03_test_node.py: 13.6 s [GATE] ⏱ 03_test_rust.
- Prevención: Evita exactamente ese fallo y compruébalo con `.dedalo/estado/gate --solo 03_test_rust.py` antes de terminar (03_test_rust.py, 98_criterio.sh).
