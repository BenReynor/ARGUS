import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import { setIdioma, t, idiomaActual } from '../i18n';
import { nombrePermiso } from '../i18n/permisos';
import { recuentoMiembros, type RecuentoMiembros } from '../miembros';
import { guildInfo, saveConfig as guardarConfigBackend, botPermissions, getGuildSettings, refreshServerMap as cargarMapaRest, setActiveGuild as fijarGuildBackend } from '../api/tauri';
import { agregarNotificacion, quitarNotificacion, descartarErroresDeOtraSeccion, type ToastItem, type ToastType } from '../notificaciones';
import type { GuildSettings, Config, UiSettings, BotStatus, ServerMap, Channel, Member, Role, Guild } from '../types';

/** Datos del servidor activo y permisos del bot en él. */
export interface GuildPanel {
  loading: boolean;
  guild: Guild | null;
  /** Permisos efectivos del bot; null mientras no se conocen. */
  permissions: string[] | null;
  error: string | null;
}

/** Permisos que ARGUS pide al invitar al bot (nombres en español, como los da Rust). */
export const PERMISOS_REQUERIDOS: string[] = [
  'Ver canales',
  'Enviar mensajes',
  'Leer el historial de mensajes',
  'Gestionar canales',
  'Gestionar roles',
  'Moderar miembros',
  'Expulsar miembros',
  'Banear miembros',
];

/** Texto que explica por qué una acción está desactivada, o null si se puede usar. */
export const motivoPermisoAusente = (permissions: string[] | null, requerido: string): string | null =>
  permissions && !permissions.includes(requerido)
    ? t('The bot does not have the “{permission}” permission on this server', { permission: nombrePermiso(requerido, idiomaActual()) })
    : null;

export type { ToastType, ToastItem } from '../notificaciones';
export interface LogEntry { ts: string; texto: string }

let siguienteToast = 1;

interface AppState {
  // Panel del servidor activo
  guildPanel: GuildPanel;
  loadGuildPanel: (guildId: string | null) => Promise<void>;

  // Ajustes propios del servidor activo
  guildSettings: GuildSettings | null;
  setGuildSettings: (settings: GuildSettings | null) => void;
  loadGuildSettings: (guildId: string | null) => Promise<void>;

  // Config
  config: Config;
  setConfig: (config: Partial<Config>) => void;
  uiSettings: UiSettings;
  setUiSettings: (settings: Partial<UiSettings>) => void;
  loadConfig: () => Promise<void>;
  saveConfig: () => Promise<void>;
  /** Cambia el idioma de la UI: repinta al instante y lo guarda con save_config. */
  setUiLanguage: (lang: string) => Promise<void>;

  // Bot status
  botStatus: BotStatus;
  setBotStatus: (status: Partial<BotStatus>) => void;

  // Guild activa
  activeGuildId: string | null;
  setActiveGuildId: (id: string | null) => void;

  // Server data
  serverMap: ServerMap | null;
  setServerMap: (map: ServerMap) => void;
  refreshServerMap: () => Promise<void>;

  // UI state
  activeTab: 'permission-audit' | 'activity' | 'backups' | 'dashboard' | 'channels' | 'members' | 'roles' | 'servidor' | 'asistente' | 'settings' | 'logs' | 'manual';
  setActiveTab: (tab: AppState['activeTab']) => void;
  /** Vista desde la que se abrió el manual con el botón «?». */
  manualVista: string;
  openManual: (vista: string) => void;
  
  selectedChannel: Channel | null;
  setSelectedChannel: (channel: Channel | null) => void;

  selectedMember: Member | null;
  setSelectedMember: (member: Member | null) => void;

  // Logs
  logs: LogEntry[];
  addLog: (log: string) => void;
  clearLogs: () => void;

  // Notifications
  notifications: ToastItem[];
  showNotification: (message: string, type: ToastType, operationId?: string, botId?: string) => void;
  activityOperationId: string | null;
  openActivityOperation: (id: string) => void;
  hideNotification: (id: number) => void;

  // Loading states
  isLoading: boolean;
  setIsLoading: (loading: boolean) => void;
}

// Debe coincidir con Config::default() de src-tauri/src/state.rs
const defaultConfig = (): Config => ({
  bots: [],
  active_bot_id: null,
  active_guild_id: null,
  guilds_cache: [],
  multi_guild_mode: false,

  llm_chat_provider: 'nemotron',
  llm_chat_model: 'nvidia/nemotron-3-ultra',
  llm_chat_url: 'https://openrouter.ai/api/v1',
  llm_chat_api_key_ciphertext: '',
  plan_provider: 'auto',
  ask_provider: 'auto',
  ai_time_limit_minutes: 5,
  ai_order_time_limit_minutes: 3,
  cli_agents: {
    opencode: { id: 'opencode', name: 'opencode', mode: 'auto', binary_path: null, model: 'auto', config: {}, enabled: true },
    codex: { id: 'codex', name: 'codex', mode: 'auto', binary_path: null, model: null, config: {}, enabled: true },
    claude: { id: 'claude', name: 'claude', mode: 'auto', binary_path: null, model: 'sonnet', config: {}, enabled: true },
  },

  context_limit_per_user: 10,
  context_limit_per_channel: 50,
  auto_cleanup_enabled: true,
  archive_retention_months: 12,

  vigilance: { preset: '', enabled_events: [], filters: null },
  backup: { enabled: true, interval_hours: 24, retention_count: 30 },

  language: 'es',
  auto_update: true,
  telemetry_opt_in: false,
  anti_spam_cooldown_secs: 30,
  responder_triggers: {
    mention: true,
    slash_command: true,
    prefix: '!',
    allowed_channels: [],
    blocked_channels: [],
    respond_to_bots: false,
    respond_in_dms: true,
  },
  alerts: {
    enabled: true,
    sound: true,
    only_when_unfocused: true,
    telegram_enabled: false,
    telegram_events: ['critical', 'ban', 'role_change'],
  },

  auto_sync_map: true,
  sync_interval_secs: 300,
  bot_engine: 'rust',

  ui_theme: 'discord',
  ui_mode: '',
  ui_language: 'en',
});

export const useStore = create<AppState>()(
  persist(
    (set, get) => ({
      // Config
      config: defaultConfig(),
      uiSettings: {
        auto_start: false,
        minimize_to_tray: true,
      },
      setUiSettings: (settings) => set((state) => ({ uiSettings: { ...state.uiSettings, ...settings } })),
      setConfig: (config) => set((state) => ({ config: { ...state.config, ...config } })),
      loadConfig: async () => {
        // Cargar desde tauri store
      },
      saveConfig: async () => {
        // Guardar en tauri store
      },
      setUiLanguage: async (lang) => {
        const previo = get().config.ui_language;
        setIdioma(lang);
        set((state) => ({ config: { ...state.config, ui_language: lang } }));
        try {
          await guardarConfigBackend(get().config);
        } catch (e) {
          setIdioma(previo);
          set((state) => ({ config: { ...state.config, ui_language: previo } }));
          throw e;
        }
      },

      // Bot status
      botStatus: {
        running: false,
        connected: false,
        bot_name: null,
        guild_name: null,
        guild_id: null,
        member_count: null,
        latency_ms: null,
        last_error: null,
        warning: null,
      },
      setBotStatus: (status) => set((state) => ({ botStatus: { ...state.botStatus, ...status } })),

      // Panel del servidor activo
      guildPanel: { loading: false, guild: null, permissions: null, error: null },
      loadGuildPanel: async (guildId) => {
        if (!guildId) {
          set({ guildPanel: { loading: false, guild: null, permissions: null, error: null } });
          return;
        }
        // El mapa de otro servidor no debe verse mientras carga el nuevo.
        set({ guildPanel: { loading: true, guild: null, permissions: null, error: null }, serverMap: null });
        // La UI recuerda el servidor entre sesiones pero el backend arranca sin
        // ninguno: se le informa siempre (idempotente) antes de pedir datos, o
        // todo fallaba con «No hay servidor seleccionado».
        try {
          await fijarGuildBackend(guildId);
        } catch (e) {
          set({ guildPanel: { loading: false, guild: null, permissions: null, error: String(e) } });
          return;
        }
        // Canales, roles y miembros por REST al elegir el servidor: antes solo
        // llegaban con el Gateway encendido y las vistas quedaban vacías.
        void get().refreshServerMap();
        try {
          const [guild, permissions] = await Promise.all([guildInfo(guildId), botPermissions(guildId)]);
          if (get().activeGuildId !== guildId) return; // el usuario cambió de servidor
          set({ guildPanel: { loading: false, guild, permissions, error: null } });
        } catch (e) {
          if (get().activeGuildId !== guildId) return;
          set({ guildPanel: { loading: false, guild: null, permissions: null, error: String(e) } });
        }
      },

      // Ajustes propios del servidor activo
      guildSettings: null,
      setGuildSettings: (settings) => set({ guildSettings: settings }),
      loadGuildSettings: async (guildId) => {
        set({ guildSettings: null });
        if (!guildId) return;
        try {
          const settings = await getGuildSettings(guildId);
          if (get().activeGuildId !== guildId) return; // el usuario cambió de servidor
          set({ guildSettings: settings });
        } catch {
          // sin ajustes legibles la sección muestra el error al guardar
        }
      },

      // Guild activa
      activeGuildId: null,
      setActiveGuildId: (id) => set({ activeGuildId: id }),

      // Server data
      serverMap: null,
      setServerMap: (map) => set({ serverMap: map }),
      refreshServerMap: async () => {
        const guildId = get().activeGuildId;
        if (!guildId) return;
        try {
          const map = await cargarMapaRest();
          if (get().activeGuildId === guildId) set({ serverMap: map });
        } catch (e) {
          get().addLog(`[WARN] No se pudieron leer los datos del servidor: ${String(e)}`);
        }
      },

      // UI state
      activeTab: 'dashboard',
      setActiveTab: (tab) =>
        set((state) => ({ activeTab: tab, manualVista: 'manual', notifications: descartarErroresDeOtraSeccion(state.notifications, tab) })),
      manualVista: 'manual',
      openManual: (vista) =>
        set((state) => ({ manualVista: vista, activeTab: 'manual', notifications: descartarErroresDeOtraSeccion(state.notifications, 'manual') })),
      selectedChannel: null,
      setSelectedChannel: (channel) => set({ selectedChannel: channel }),
      selectedMember: null,
      setSelectedMember: (member) => set({ selectedMember: member }),

      // Logs
      logs: [],
      addLog: (log) => set((state) => ({ logs: [...state.logs.slice(-999), { ts: new Date().toISOString(), texto: log }] })),
      clearLogs: () => set({ logs: [] }),

      // Notifications
      notifications: [],
      activityOperationId: null,
      openActivityOperation: (id) =>
        set((state) => ({ activeTab: 'activity', activityOperationId: id, notifications: descartarErroresDeOtraSeccion(state.notifications, 'activity') })),
      showNotification: (message, type, operationId, botId) =>
        set((state) => ({
          notifications: agregarNotificacion(state.notifications, { message, type, operationId, botId, section: state.activeTab }, siguienteToast++),
        })),
      hideNotification: (id) => set((state) => ({ notifications: quitarNotificacion(state.notifications, id) })),

      // Loading
      isLoading: false,
      setIsLoading: (loading) => set({ isLoading: loading }),
    }),
    {
      name: 'argus-storage',
      version: 2,
      // v0 guardaba una Config con otra forma (discord_token, server_id...)
      migrate: (persisted: any, version) => {
        if (version < 1 && persisted) {
          const { config: old, ...rest } = persisted;
          return {
            ...rest,
            // el token en claro de v0 se descarta: se reintroduce y el backend lo cifra
            config: { ...defaultConfig(), active_guild_id: old?.server_id ?? defaultConfig().active_guild_id },
            uiSettings: {
              auto_start: old?.auto_start ?? false,
              minimize_to_tray: old?.minimize_to_tray ?? true,
            },
          };
        }
        if (version < 2 && persisted?.config && !persisted.config.ui_language) {
          return { ...persisted, config: { ...persisted.config, ui_language: 'en' } };
        }
        return persisted;
      },
      partialize: (state) => ({
        config: state.config,
        uiSettings: state.uiSettings,
        activeGuildId: state.activeGuildId,
        activeTab: state.activeTab,
      }),
    }
  )
);

// Selectors
export const useConfig = () => useStore((s) => s.config);
export const useUiSettings = () => useStore((s) => s.uiSettings);
export const useBotStatus = () => useStore((s) => s.botStatus);
export const useGuildPanel = () => useStore((s) => s.guildPanel);
export const useGuildSettings = () => useStore((s) => s.guildSettings);
export const useLoadGuildPanel =() => useStore((s) => s.loadGuildPanel);
export const useActiveGuildId = () => useStore((s) => s.activeGuildId);
export const useSetActiveGuildId = () => useStore((s) => s.setActiveGuildId);
export const useServerMap = () => useStore((s) => s.serverMap);

/** Recuento de miembros compartido por el Panel y la cabecera (misma fuente y mismo aviso de aproximación). */
export const useRecuentoMiembros = (): RecuentoMiembros | null => {
  const serverMap = useStore((s) => s.serverMap);
  const guildPanel = useStore((s) => s.guildPanel);
  const botStatus = useStore((s) => s.botStatus);
  const total = guildPanel.guild?.member_count ?? serverMap?.guild.member_count ?? botStatus.member_count ?? null;
  return recuentoMiembros(serverMap ? serverMap.members.length : null, total);
};
export const useActiveTab = () => useStore((s) => s.activeTab);
export const useSetActiveTab = () => useStore((s) => s.setActiveTab);
export const useSelectedChannel = () => useStore((s) => s.selectedChannel);
export const useSetSelectedChannel = () => useStore((s) => s.setSelectedChannel);
export const useSelectedMember = () => useStore((s) => s.selectedMember);
export const useSetSelectedMember = () => useStore((s) => s.setSelectedMember);
export const useLogs = () => useStore((s) => s.logs);
export const useAddLog = () => useStore((s) => s.addLog);
export const useClearLogs = () => useStore((s) => s.clearLogs);
export const useNotifications = () => useStore((s) => s.notifications);
export const useShowNotification = () => useStore((s) => s.showNotification);
export const useHideNotification = () => useStore((s) => s.hideNotification);
export const useIsLoading = () => useStore((s) => s.isLoading);