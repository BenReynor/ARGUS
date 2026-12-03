// Refleja src-tauri/src/state.rs y db.rs. Un `Option<T>` de Rust llega como `T | null`.
export interface BotConfig {
  id: string;
  name: string;
  token_ciphertext: string;
  avatar: string | null;
  application_id: string | null;
  allowed_guilds: string[];
  created_at: string;
  updated_at: string;
}

export interface CliAgentConfig {
  id: string;
  name: string;
  mode: string; // "auto" | "manual"
  binary_path: string | null;
  model: string | null;
  config: unknown;
  enabled: boolean;
}

export interface VigilanceConfig {
  preset: string;
  enabled_events: string[];
  filters: unknown;
}

export interface ResponderTriggers {
  mention: boolean;
  slash_command: boolean;
  prefix: string | null;
  allowed_channels: string[];
  blocked_channels: string[];
  respond_to_bots: boolean;
  respond_in_dms: boolean;
}

export interface AlertsConfig {
  enabled: boolean;
  sound: boolean;
  only_when_unfocused: boolean;
  telegram_enabled: boolean;
  telegram_events: string[];
}

export interface BackupConfig {
  enabled: boolean;
  interval_hours: number;
  retention_count: number;
}

export interface Config {
  bots: BotConfig[];
  active_bot_id: string | null;
  active_guild_id: string | null;
  guilds_cache: Guild[];
  multi_guild_mode: boolean;

  llm_chat_provider: string;
  llm_chat_model: string;
  llm_chat_url: string;
  llm_chat_api_key_ciphertext: string;
  plan_provider: string;
  ask_provider: string;
  cli_agents: Record<string, CliAgentConfig>;
  ai_time_limit_minutes: number;
  ai_order_time_limit_minutes: number;

  context_limit_per_user: number;
  context_limit_per_channel: number;
  auto_cleanup_enabled: boolean;
  archive_retention_months: number;

  vigilance: VigilanceConfig;
  backup: BackupConfig;

  language: string;
  auto_update: boolean;
  telemetry_opt_in: boolean;
  anti_spam_cooldown_secs: number;
  responder_triggers: ResponderTriggers;
  alerts: AlertsConfig;

  auto_sync_map: boolean;
  sync_interval_secs: number;
  bot_engine: string;

  ui_theme: string;
  ui_mode: string;
  ui_language: string;
}

// Ajustes solo de la interfaz: no existen en la Config de Rust.
export interface UiSettings {
  auto_start: boolean;
  minimize_to_tray: boolean;
}

export interface BotStatus {
  running: boolean;
  connected: boolean;
  bot_name: string | null;
  guild_name: string | null;
  guild_id: string | null;
  member_count: number | null;
  latency_ms: number | null;
  last_error: string | null;
  warning: string | null;
}

export interface BotRegistrado extends BotConfig {
  warning: string | null;
}

/** Ajustes propios de un servidor (sincronizado con `GuildSettings` de db.rs). */
export interface ChatEspontaneo {
  activo: boolean;
  palabras: string[];
  /** 0–100 */
  probabilidad: number;
  /** Pausa mínima por canal, en minutos (1–1440). */
  pausa_min: number;
}

export interface GuildSettings {
  enabled_connectors: string[];
  moderacion_no_preguntar: boolean;
  alias: string | null;
  notes: string;
  vigilance_enabled: boolean;
  destruction: { enabled: boolean; threshold: number; window_seconds: number; remove_roles: boolean };
  personality_enabled: boolean;
  templates_enabled: boolean;
  /** Conversación del bot: `personality_enabled` es el interruptor. */
  chat_agente: 'claude' | 'opencode' | 'codex';
  chat_modelo: string;
  chat_personalidad: string;
  /** IDs de canales; vacía = todos. */
  chat_canales: string[];
  chat_espera_s: number;
  chat_max_diario: number;
  chat_respuestas_hoy: number;
  /** Mensajes previos que se pasan al agente (máximo 30). */
  chat_contexto: number;
  /** Máximo de caracteres del contexto del servidor en el prompt (500–6000, por defecto 1500). */
  chat_contexto_max: number;
  chat_memoria: boolean;
  /** Respuestas sin mención (desactivadas por defecto). */
  chat_espontaneo: ChatEspontaneo;
  /** IDs de usuarios a los que responde; vacía = todos. */
  chat_usuarios: string[];
  chat_roles: string[];
  chat_consultas: boolean;
  chat_consultas_usuarios: string[];
  chat_consultas_roles: string[];
  /** Permite dar órdenes desde Discord. */
  chat_ordenes: boolean;
  /** IDs que pueden dar órdenes; vacía = nadie. */
  chat_ordenes_usuarios: string[];
  chat_ordenes_roles: string[];
  chat_ordenes_confirmar: boolean;
  chat_personaje: boolean;
  chat_sesion_continua: boolean;
  ordenes_max_acciones: number;
  ordenes_permitidas: {
    estructura: boolean;
    borrar_canales_roles: boolean;
    silenciar: boolean;
    expulsar: boolean;
    banear: boolean;
    borrar_mensajes: boolean;
    avisos: boolean;
  };
  ordenes_agente: 'claude' | 'opencode' | 'codex';
  ordenes_modelo: string;
}

export interface Guild {
  id: string;
  name: string;
  member_count: number;
  icon: string | null;
  joined_at: string | null;
}

export interface Channel {
  id: string;
  name: string;
  channel_type: number;
  parent_id: string | null;
  position: number;
  overwrites: Overwrite[] | null;
  permissions_bitfield: string | null;
  topic?: string | null;
}

export interface Overwrite {
  id: string;
  type_: number; // 0 = rol, 1 = miembro
  allow: string;
  deny: string;
}

export interface Member {
  user_id: string;
  username: string;
  nickname: string | null;
  roles: string[];
  bot: boolean;
  joined_at: string | null;
  avatar: string | null;
  flags: number | null;
}

export interface Role {
  id: string;
  name: string;
  color: number;
  position: number;
  permissions: string;
  permissions_bitfield: string | null;
  member_count: number;
  mentionable: boolean;
  hoist: boolean;
}

export interface ServerMap {
  guild: Guild;
  channels: Channel[];
  members: Member[];
  roles: Role[];
  categories: Record<string, Channel[]>;
  last_updated: string;
}

export type ChannelType = 
  | 'GUILD_TEXT' 
  | 'DM' 
  | 'GUILD_VOICE' 
  | 'GROUP_DM' 
  | 'GUILD_CATEGORY' 
  | 'GUILD_NEWS' 
  | 'GUILD_STORE' 
  | 'GUILD_NEWS_THREAD' 
  | 'GUILD_PUBLIC_THREAD' 
  | 'GUILD_PRIVATE_THREAD' 
  | 'GUILD_STAGE_VOICE' 
  | 'GUILD_DIRECTORY' 
  | 'GUILD_FORUM' 
  | 'GUILD_MEDIA';

/** Ajustes del servidor en Discord (sincronizado con `AjustesServidor` de discord.rs). */
export interface AjustesServidor {
  name: string;
  description: string | null;
  verification_level: number;
  explicit_content_filter: number;
  default_message_notifications: number;
  system_channel_id: string | null;
  afk_channel_id: string | null;
  afk_timeout: number;
}

/** Entrada del registro de auditoría (sincronizado con `EntradaAuditoria` de discord.rs). */
export interface EntradaAuditoria {
  id: string;
  action_type: number;
  accion: string;
  autor: string;
  objetivo: string;
  reason: string | null;
  fecha: string;
}

// Asistente IA (sincronizado con asistente.rs, propuesta.rs y db.rs)
export interface AvisoReciente { user_id: string; total: number; motivo: string; fecha: string }
export interface AgenteIa { agente: string; ruta: string; modelos: string[] }
export interface AccionPropuesta { herramienta: string; args: unknown; descripcion: string }
export interface Propuesta { resumen: string; acciones: AccionPropuesta[] }
export interface ErrorValidacion { indice: number; herramienta: string; mensaje: string }
export interface Validacion { cambios: string[]; errores: ErrorValidacion[] }
export interface EventoPropuesta { propuesta: Propuesta; validacion: Validacion }
export interface ResumenPlan { roles: number; categorias: number; canales: number; texto_libre: number; tiene_estructura: boolean; avisos: string[] }
export interface ResultadoConstruccion {
  propuesta: Propuesta; validacion: Validacion; desde_estructura: number; descripciones_ia: number; texto_libre: number; avisos: string[];
}
export interface LineaDiff { tipo: 'same' | 'added' | 'removed'; texto: string }
export interface CambiosPlan { lineas: LineaDiff[]; anadidas: number; quitadas: number; avisos: string[] }
export interface EventoPlan { plan: string }
export type EstadoAccion ='ok' | 'error' | 'omitida';
export interface AvanceAccion { indice: number; total: number; descripcion: string; estado: EstadoAccion; mensaje: string }
export interface ResultadoAccion { indice: number; herramienta: string; descripcion: string; estado: EstadoAccion; mensaje: string }
export interface ResumenPropuesta {
  operation_id: string | null; operation_status: string | null;
  total: number; hechas: number; fallidas: number; omitidas: number; canceladas: number; resultados: ResultadoAccion[];
}
export type EventoAsistente =
  | { tipo: 'texto'; texto: string }
  | { tipo: 'herramienta'; id: string; nombre: string; ok: boolean | null }
  | { tipo: 'error'; mensaje: string }
  | { tipo: 'fin'; sesion: string | null; cancelado: boolean };
export interface ConversacionAsistente {
  agente: string; modelo: string; session_id: string | null; mensajes: unknown; lectura_confirmada: number;
}
