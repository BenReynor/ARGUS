import { operationNotice } from '../activity';
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { confirm, open, save } from '@tauri-apps/plugin-dialog';
import { readTextFile, writeTextFile } from '@tauri-apps/plugin-fs';
import { BookOpen, Check, CircleDashed, FilePlus, Download, Hammer, Info, Loader2, Square, TriangleAlert, Undo2, Upload, X } from 'lucide-react';
import { useActiveGuildId, useShowNotification, useStore } from '../store/useStore';
import {
  prepararLecturaModeracion, type EstimacionLectura, listarAgentesIa, enviarAlAsistente, leerPlanServidor, guardarPlanServidor, leerConversacion,
  guardarConversacion, nuevaConversacion, aplicarPropuesta, listarAvisosRecientes, listMembers,
  type TipoAsistente, cancelarAsistente, resumirPlan, costeDescripcionesPlan, construirDesdePlan, compararPlan, onAsistentePlan,
  onAsistenteEvento, onAsistentePropuesta, onAsistenteAccion,
} from '../api/tauri';
import type { AccionPropuesta, AgenteIa, AvanceAccion, AvisoReciente, Member, CambiosPlan, EstadoAccion, EventoPropuesta, ResultadoConstruccion, ResumenPlan, ResumenPropuesta } from '../types';
import { Badge, Button, Cargando, ConfirmarPeligroso, Dialogo, EstadoVacio, ErrorPanel, Input, Select } from './ui';
import { seguridadPropuesta } from '../propuestaSeguridad';
import { confirmarDescripciones } from '../costeDescripciones';
import { t } from '../i18n';
import { RespuestasDiscord } from './RespuestasDiscord';
import { ContextoPersonalidad } from './ContextoPersonalidad';
import './Asistente.css';
import { DiffView } from './DiffView';
import { TemplateTransfer } from './TemplateTransfer';
import { SugerenciaPlantilla } from './SugerenciaPlantilla';
import { GuardarPlantilla, type PlantillaGuardada } from './GuardarPlantilla';
import { invoke } from '@tauri-apps/api/core';

type Modo = 'read' | 'plan' | 'execute';
interface Herramienta { id: string; nombre: string; ok: boolean | null }
interface Mensaje { id: string; rol: 'user' | 'assistant'; texto: string; herramientas: Herramienta[]; error?: string }

const ESPERA_GUARDADO_MS = 800;
const PANEL_MIN = 25;
const PANEL_MAX = 75;

const mensajeError = (e: unknown, defecto: string) => (typeof e === 'string' ? e : e instanceof Error ? e.message : defecto);
let contador = 0;
const nuevoId = () => `m${Date.now()}-${contador++}`;

/** Lo guardado en BD es JSON libre: se queda solo con lo que tiene forma de mensaje. */
const comoMensajes = (v: unknown): Mensaje[] =>
  Array.isArray(v)
    ? v.filter((m) => m && (m.rol === 'user' || m.rol === 'assistant') && typeof m.texto === 'string')
      .map((m) => ({ id: String(m.id ?? nuevoId()), rol: m.rol, texto: m.texto, herramientas: Array.isArray(m.herramientas) ? m.herramientas : [], error: m.error }))
    : [];

// Mismo orden seguro que `ordenar_propuesta` (propuesta.rs): roles → categorías → canales → permisos → roles de miembros → resto.
const GRUPOS = () => [t('Roles'), t('Categories'), t('Channels'), t('Permissions'), t('Member roles'), t('Other')];
const esCategoria = (a: AccionPropuesta) => {
  const tipo = (a.args as { tipo?: unknown } | null)?.tipo;
  if (typeof tipo !== 'string') return false;
  const clave = tipo.trim().toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '');
  return clave === 'categoria' || clave === 'category';
};
const grupoDe = (a: AccionPropuesta): number => {
  switch (a.herramienta) {
    case 'crear_rol': case 'editar_rol': return 0;
    case 'crear_canal': return esCategoria(a) ? 1 : 2;
    case 'editar_canal': return 2;
    case 'permiso_canal': case 'quitar_permiso_canal': return 3;
    case 'dar_rol': case 'quitar_rol': return 4;
    default: return 5;
  }
};
const ordenar = (acciones: AccionPropuesta[]) =>
  acciones.map((a, i) => ({ a, g: grupoDe(a), i })).sort((x, y) => x.g - y.g || x.i - y.i);

const esErrorSinSesion = (m: string) => m.startsWith(t('The AI agent is not signed in. Sign in with its command line and try again'));

const LIMITE_POR_DEFECTO = 100;
/** «Todos»: el historial completo de cada canal, hasta este tope (igual que el backend). */
const LIMITE_TODOS = 5000;
const LIMITES_MENSAJES = [50, 100, 200, 500, 1000, LIMITE_TODOS];

/** Nombre de archivo a partir de `@title = …` (o `@titulo`); si no hay, «server-plan». */
function nombreArchivoDelPlan(plan: string): string {
  const m = /^[ \t]*@(?:title|titulo|t\u00edtulo)[ \t]*[=:][ \t]*(.+)$/imu.exec(plan);
  const titulo = (m?.[1] ?? '').replace(/[\u0022\u201C\u201D]/g, '').replace(/[\\/:*?<>|]/g, '-').trim().slice(0, 80);
  return titulo || 'server-plan';
}

/** Primer valor de texto no vacío de los argumentos de una acción, probando varias claves. */
const argTexto = (args: unknown, claves: string[]): string => {
  const o = (args ?? {}) as Record<string, unknown>;
  for (const k of claves) {
    const v = o[k];
    if (typeof v === 'string' && v.trim()) return v.trim();
    if (typeof v === 'number') return String(v);
  }
  return '';
};

const ChatAsistente: React.FC<{ tipo: TipoAsistente }> = ({ tipo }) => {
  const moderacion = tipo === 'moderacion';
  const guildId = useActiveGuildId();
  const guild = useStore((s) => s.guildPanel.guild);
  const nombreServidor = guild?.id === guildId ? guild.name : '';
  const showNotification = useShowNotification();

  const [miembros, setMiembros] = useState<Member[]>([]);
  const [avisos, setAvisos] = useState<AvisoReciente[]>([]);
  const [limite, setLimite] = useState(LIMITE_POR_DEFECTO);
  const [confirmacionLectura, setConfirmacionLectura] = useState<EstimacionLectura | null>(null);
  const [noPreguntar, setNoPreguntar] = useState(false);
  const [preparandoLectura, setPreparandoLectura] = useState(false);
  const preparandoRef = useRef(false);

  const cargarAvisos = useCallback(async (id: string) => {
    try { setAvisos(await listarAvisosRecientes(id)); } catch { setAvisos([]); }
  }, []);
  useEffect(() => {
    if (!moderacion || !guildId) return;
    let vigente = true;
    listMembers(guildId).then((m) => { if (vigente) setMiembros(m); }).catch(() => { if (vigente) setMiembros([]); });
    void cargarAvisos(guildId);
    return () => { vigente = false; };
  }, [moderacion, guildId, cargarAvisos]);

  const nombreMiembro = (idONombre: string) => {
    const m = miembros.find((x) => x.user_id === idONombre);
    return m ? (m.nickname || m.username) : idONombre;
  };

  const [agentes, setAgentes] = useState<AgenteIa[] | null>(null);
  const [errorAgentes, setErrorAgentes] = useState<string | null>(null);
  const [agente, setAgente] = useState('');
  const [modelo, setModelo] = useState('');
  const [modo, setModo] = useState<Modo>('read');

  const [cargandoServidor, setCargandoServidor] = useState(false);
  const [errorServidor, setErrorServidor] = useState<string | null>(null);
  const [recargaServidor, setRecargaServidor] = useState(0);
  const [plan, setPlan] = useState('');
  const [estadoGuardado, setEstadoGuardado] = useState<'idle' | 'pendiente' | 'guardando' | 'guardado' | 'error'>('idle');

  const [mensajes, setMensajes] = useState<Mensaje[]>([]);
  const [texto, setTexto] = useState('');
  const [enviando, setEnviando] = useState(false);
  const [sinSesion, setSinSesion] = useState(false);

  const [propuesta, setPropuesta] = useState<EventoPropuesta | null>(null);
  const [confirmacionAplicar, setConfirmacionAplicar] = useState<{ propuesta: EventoPropuesta; guildId: string; nombre: string } | null>(null);
  useEffect(() => { setConfirmacionAplicar(null); }, [propuesta, guildId, nombreServidor]);
  const [aplicando, setAplicando] = useState(false);
  const [deteniendo, setDeteniendo] = useState(false);
  const [avances, setAvances] = useState<Record<number, AvanceAccion>>({});
  const [resumen, setResumen] = useState<ResumenPropuesta | null>(null);
  const [errorAplicar, setErrorAplicar] = useState<string | null>(null);

  const [estructura, setEstructura] = useState<ResumenPlan | null>(null);
  const [construyendo, setConstruyendo] = useState(false);
  // Origen de la propuesta mostrada cuando sale de «Build from plan» (se compara por referencia).
  const [construccion, setConstruccion] = useState<{ ev: EventoPropuesta; res: ResultadoConstruccion } | null>(null);

  // Plan propuesto por la IA (modo Plan): vista de cambios frente al editor y plan previo para deshacer.
  const [cambios, setCambios] = useState<{ propuesto: string; vista: CambiosPlan } | null>(null);
  const [planPrevio, setPlanPrevio] = useState<string | null>(null);
  const [guardandoPlantilla, setGuardandoPlantilla] = useState(false);
  const areaPlan = useRef<HTMLTextAreaElement>(null);
  const [manualAbierto, setManualAbierto] = useState(false);

  const [ancho, setAncho] = useState(50);
  const contenedor = useRef<HTMLDivElement>(null);
  const finMensajes = useRef<HTMLDivElement>(null);

  // Referencias al último valor para los manejadores de eventos y los guardados diferidos.
  const refs = useRef({ guildId, plan, mensajes, agente, modelo, limite });
  refs.current = { guildId, plan, mensajes, agente, modelo, limite };
  const planCargado = useRef<{ guildId: string; contenido: string } | null>(null);
  const temporizador = useRef<ReturnType<typeof setTimeout> | null>(null);

  const cargarAgentes = useCallback(async () => {
    setErrorAgentes(null);
    try {
      setAgentes(await listarAgentesIa());
    } catch (e) {
      setErrorAgentes(mensajeError(e, t('Could not detect AI agents')));
    }
  }, []);
  useEffect(() => { void cargarAgentes(); }, [cargarAgentes]);

  // Agente y modelo siempre válidos respecto a lo instalado.
  const agenteActual = agentes?.find((a) => a.agente === agente) ?? null;
  useEffect(() => {
    if (!agentes || agentes.length === 0) return;
    const a = agentes.find((x) => x.agente === agente) ?? agentes[0];
    if (a.agente !== agente) {
      setAgente(a.agente);
      setModelo(modeloPorDefecto(a.agente, a.modelos));
    } else if (!modelo && a.modelos.length > 0) {
      setModelo(modeloPorDefecto(a.agente, a.modelos));
    }
  }, [agentes, agente, modelo]);

  // Plan y conversación del servidor activo.
  useEffect(() => {
    if (!guildId) return;
    let vigente = true;
    setCargandoServidor(true);
    setErrorServidor(null);
    setMensajes([]);
    setPropuesta(null);
    setResumen(null);
    setAvances({});
    setEstadoGuardado('idle');
    (async () => {
      try {
        const [p, c] = await Promise.all([
          moderacion ? Promise.resolve('') : leerPlanServidor(guildId),
          leerConversacion(guildId, undefined, tipo),
        ]);
        if (!vigente) return;
        if (!moderacion) {
          planCargado.current = { guildId, contenido: p };
          setPlan(p);
        }
        if (c) {
          setMensajes(comoMensajes(c.mensajes));
          setAgente(c.agente);
          setModelo(c.modelo);
        }
      } catch (e) {
        if (vigente) setErrorServidor(mensajeError(e, moderacion ? t('Could not load the conversation') : t('Could not load the plan and the conversation')));
      } finally {
        if (vigente) setCargandoServidor(false);
      }
    })();
    return () => { vigente = false; };
  }, [guildId, moderacion, tipo, recargaServidor]);

  const volcarPlan = useCallback(async (id: string, contenido: string) => {
    setEstadoGuardado('guardando');
    try {
      await guardarPlanServidor(id, contenido);
      planCargado.current = { guildId: id, contenido };
      setEstadoGuardado('guardado');
    } catch (e) {
      setEstadoGuardado('error');
      showNotification(mensajeError(e, t('Could not save the plan')), 'error');
    }
  }, [showNotification]);

  // Guardado automático tras una pausa al escribir; al cambiar de servidor o salir se guarda lo pendiente.
  const cambiarPlan = (contenido: string) => {
    setPlan(contenido);
    if (!guildId) return;
    setEstadoGuardado('pendiente');
    if (temporizador.current) clearTimeout(temporizador.current);
    temporizador.current = setTimeout(() => { void volcarPlan(guildId, contenido); }, ESPERA_GUARDADO_MS);
  };
  useEffect(() => () => {
    if (!temporizador.current) return;
    clearTimeout(temporizador.current);
    temporizador.current = null;
    const { guildId: id, plan: contenido } = refs.current;
    const base = planCargado.current;
    if (id && base && base.guildId === id && base.contenido !== contenido) {
      void guardarPlanServidor(id, contenido).catch(() => {});
    }
  }, [guildId]);

  // Eventos del agente y de la aplicación de la propuesta.
  useEffect(() => {
    const editarUltimo = (f: (m: Mensaje) => Mensaje) =>
      setMensajes((ms) => (ms.length && ms[ms.length - 1].rol === 'assistant' ? [...ms.slice(0, -1), f(ms[ms.length - 1])] : ms));
    const bajas = [
      onAsistenteEvento((e) => {
        if (e.tipo === 'texto') {
          editarUltimo((m) => ({ ...m, texto: m.texto ? `${m.texto}\n${e.texto}` : e.texto }));
        } else if (e.tipo === 'herramienta') {
          editarUltimo((m) => ({
            ...m,
            herramientas: m.herramientas.some((h) => h.id === e.id)
              ? m.herramientas.map((h) => (h.id === e.id ? { ...h, ok: e.ok } : h))
              : [...m.herramientas, { id: e.id, nombre: e.nombre, ok: e.ok }],
          }));
        } else if (e.tipo === 'error') {
          if (esErrorSinSesion(e.mensaje)) setSinSesion(true);
          editarUltimo((m) => ({ ...m, error: e.mensaje }));
        }
      }),
      onAsistentePropuesta((p) => { setPropuesta(p); setResumen(null); setAvances({}); setErrorAplicar(null); }),
      onAsistentePlan((e) => {
        // Se compara siempre con lo que haya en el editor en este momento.
        compararPlan(refs.current.plan, e.plan)
          .then((vista) => setCambios({ propuesto: e.plan, vista }))
          .catch((err) => showNotification(mensajeError(err, t('Could not compare the plans')), 'error'));
      }),
      onAsistenteAccion((a) => setAvances((v) => ({ ...v, [a.indice]: a }))),
    ];
    return () => { bajas.forEach((b) => b.then((fn) => fn()).catch(() => {})); };
  }, []);

  useEffect(() => { finMensajes.current?.scrollIntoView({ block: 'end' }); }, [mensajes, propuesta, avances]);

  useEffect(() => {
    setConfirmacionLectura(null);
    setNoPreguntar(false);
  }, [guildId, agente, limite]);

  const enviar = async (confirmarLectura = false) => {
    const contenido = texto.trim();
    if (!guildId || !contenido || enviando || aplicando || cargandoServidor || !agente || !modelo || preparandoRef.current) return;
    if (confirmacionLectura && !confirmarLectura) return;
    if (moderacion && limite >= 500) {
      preparandoRef.current = true;
      setPreparandoLectura(true);
      try {
        const estimacion = await prepararLecturaModeracion(guildId, agente, modelo, limite, confirmarLectura, noPreguntar);
        if (refs.current.guildId !== guildId || refs.current.agente !== agente || refs.current.limite !== limite) return;
        if (estimacion.requiere_confirmacion && !confirmarLectura) {
          setNoPreguntar(false);
          setConfirmacionLectura(estimacion);
          return;
        }
        if (confirmarLectura && noPreguntar) await useStore.getState().loadGuildSettings(guildId);
        if (refs.current.guildId !== guildId || refs.current.agente !== agente || refs.current.limite !== limite) return;
        setConfirmacionLectura(null);
      } catch (e) {
        showNotification(mensajeError(e, t('Could not prepare the message history reading')), 'error');
        return;
      } finally {
        preparandoRef.current = false;
        setPreparandoLectura(false);
      }
    }
    setTexto('');
    setSinSesion(false);
    setCambios(null);
    setPropuesta(null);
    setResumen(null);
    setAvances({});
    setEnviando(true);
    setMensajes((ms) => [
      ...ms,
      { id: nuevoId(), rol: 'user', texto: contenido, herramientas: [] },
      { id: nuevoId(), rol: 'assistant', texto: '', herramientas: [] },
    ]);
    try {
      if (moderacion) await enviarAlAsistente(contenido, agente, modelo, modo, undefined, tipo, limite);
      else await enviarAlAsistente(contenido, agente, modelo, modo, plan);
    } catch (e) {
      const msg = mensajeError(e, t('The assistant could not answer'));
      if (esErrorSinSesion(msg)) setSinSesion(true);
      setMensajes((ms) => (ms.length && ms[ms.length - 1].rol === 'assistant' && !ms[ms.length - 1].error
        ? [...ms.slice(0, -1), { ...ms[ms.length - 1], error: msg }]
        : ms));
    } finally {
      setEnviando(false);
    }
  };

  // Al terminar un turno se guarda la conversación (ya con la respuesta completa).
  const turnoPrevio = useRef(false);
  useEffect(() => {
    if (turnoPrevio.current && !enviando) {
      const r = refs.current;
      if (r.guildId && r.agente) void guardarConversacion(r.guildId, r.agente, r.modelo, r.mensajes, tipo).catch(() => {});
    }
    turnoPrevio.current = enviando;
  }, [enviando]);

  // ¿Tiene el plan estructura? Decide si se ofrece «Build from plan».
  useEffect(() => {
    if (!plan.trim()) { setEstructura(null); return; }
    let vigente = true;
    const espera = setTimeout(() => {
      resumirPlan(plan).then((r) => { if (vigente) setEstructura(r); }).catch(() => { if (vigente) setEstructura(null); });
    }, 300);
    return () => { vigente = false; clearTimeout(espera); };
  }, [plan]);

  const insertarPlantilla = () => {
    if (plan.trim() && !window.confirm(t('Replace the current plan with the example template?'))) return;
    const lineas = [
      t('// Example plan. Lines starting with // are comments and are ignored.'),
      t('// The title names the file when you export the plan.'),
      `@title = ${t('My server')}`,
      '',
      t('// Roles are created in the order written, highest first.'),
      '## Role: Admin | color: #E74C3C | permissions: Administrator | hoist',
      '## Role: Moderator | color: #3498DB | permissions: KickMembers, ManageMessages | mentionable: no',
      '## Role: Member | color: #95A5A6',
      '',
      t('// A variable is declared once and used as $name.'),
      '@var staff = Moderator',
      '',
      t('// A category and its channels (written right below it).'),
      '## Category: Welcome | description: "Start here"',
      '- text: rules | description: "Server rules" | read only: Member',
      '- announcements: news | description: generate: short news channel for members',
      '',
      t('// Private category: only these roles can see it.'),
      '## Category: Staff | hide from: @everyone | view: Admin, $staff',
      '- text: staff-chat | description: "Private chat for the team"',
      '',
      t('// A range creates several channels at once: Table-01 … Table-03.'),
      '## Category: Voice',
      '- voice: Table-{01..03} | description: "Voice room {n}"',
      '',
      t('Any other line is free text: ARGUS will not build it, but the assistant can read it.'),
    ];
    escribirEnEditor(lineas.join('\n'));
  };

  const construir = async () => {
    if (!guildId || construyendo || enviando || aplicando || !agente || !modelo) return;
    setConstruyendo(true);
    setPropuesta(null);
    setResumen(null);
    setAvances({});
    setErrorAplicar(null);
    setSinSesion(false);
    try {
      const coste = await costeDescripcionesPlan(plan);
      if (!await confirmarDescripciones(coste, () => confirm(t('Generate {descriptions} descriptions with approximately {calls} AI calls? This may incur costs. Continue?', {
        descriptions: coste.descripciones, calls: coste.llamadas,
      }), { kind: 'warning', okLabel: t('Continue'), cancelLabel: t('Cancel') }))) return;
      const res = await construirDesdePlan(agente, modelo, plan, coste.confirmar ? coste.descripciones : undefined);
      const ev: EventoPropuesta = { propuesta: res.propuesta, validacion: res.validacion };
      setConstruccion({ ev, res });
      setPropuesta(ev);
    } catch (e) {
      setConstruccion(null);
      setErrorAplicar(t('Could not build from the plan'));
      showNotification(mensajeError(e, t('Could not build from the plan')), 'error');
    } finally {
      setConstruyendo(false);
    }
  };

  // Sustituye el editor por el plan de la IA. Con execCommand se conserva el Ctrl+Z nativo del textarea.
  const escribirEnEditor = (nuevo: string) => {
    const area = areaPlan.current;
    if (area) {
      area.focus();
      area.select();
      if (document.execCommand('insertText', false, nuevo)) return;
    }
    cambiarPlan(nuevo);
  };

  const aplicarAlPlan = () => {
    if (!cambios) return;
    setPlanPrevio(plan);
    escribirEnEditor(cambios.propuesto);
    setCambios(null);
  };

  const deshacerPlan = () => {
    if (planPrevio === null) return;
    escribirEnEditor(planPrevio);
    setPlanPrevio(null);
  };

  const detener = () => {
    if (aplicando) setDeteniendo(true);
    void cancelarAsistente().catch((e) => {
      setDeteniendo(false);
      showNotification(mensajeError(e, t('Could not stop the assistant')), 'error');
    });
  };

  const reiniciar = async (id: string) => {
    try {
      await nuevaConversacion(id, tipo);
      setMensajes([]);
      setPropuesta(null);
      setResumen(null);
      setAvances({});
      setSinSesion(false);
    } catch (e) {
      showNotification(mensajeError(e, t('Could not start a new conversation')), 'error');
    }
  };

  const cambiarAgente = (nombre: string) => {
    if (nombre === agente) return;
    const a = agentes?.find((x) => x.agente === nombre);
    setAgente(nombre);
    setModelo(modeloPorDefecto(nombre, a?.modelos ?? []));
    // La sesión de un agente no vale para otro: la conversación empieza de cero.
    if (guildId && mensajes.length > 0) void reiniciar(guildId);
  };

  const aplicar = async (confirmada = false) => {
    if (!propuesta || aplicando) return;
    if (seguridadPropuesta(propuesta.propuesta.acciones).requiereNombre && !confirmada) {
      if (!guildId || !nombreServidor) {
        setErrorAplicar(t('The server name is not available. Reload the server before applying this proposal.'));
        return;
      }
      setConfirmacionAplicar({ propuesta, guildId, nombre: nombreServidor });
      return;
    }
    const operationBot = useStore.getState().config.active_bot_id;
    setAplicando(true);
    setDeteniendo(false);
    const anteriores = resumen?.resultados.filter((r) => r.estado === 'ok') ?? [];
    setAvances(Object.fromEntries(anteriores.map((r) => [r.indice, { ...r, total: propuesta.propuesta.acciones.length }])));
    setErrorAplicar(null);
    try {
      const r = await aplicarPropuesta(propuesta.propuesta, anteriores);
      setResumen(r);
      if (r.operation_id) {
        const status = r.operation_status ?? 'unverified';
        const message = status === 'correct' ? t('Operation verified') : status === 'partial' ? t('Operation partially completed') : status === 'failed' ? t('Operation failed') : t('Operation completed with unresolved steps');
        showNotification(message, operationNotice(status), r.operation_id, operationBot ?? undefined);
      }
      const detalle = propuesta.propuesta.acciones.map((a, i) => {
        const resultado = r.resultados.find((x) => x.indice === i);
        const estado = resultado ? { ok: t('Done'), error: t('Error'), omitida: t('Skipped') }[resultado.estado] : t('Cancelled');
        return `${i + 1}. ${a.descripcion || a.herramienta}: ${estado}${resultado && resultado.estado !== 'ok' ? ` — ${resultado.mensaje}` : ''}`;
      });
      useStore.getState().addLog(`${t('Done: {done}, failed: {failed}, skipped: {skipped}, cancelled: {cancelled}', { done: r.hechas, failed: r.fallidas, skipped: r.omitidas, cancelled: r.canceladas })}\n${detalle.join('\n')}`);
      setAvances(Object.fromEntries(r.resultados.map((x) => [x.indice, { ...x, total: r.total }])));
    } catch (e) {
      setErrorAplicar(mensajeError(e, t('Could not apply the proposal')));
    } finally {
      setAplicando(false);
      if (moderacion && guildId) void cargarAvisos(guildId);
    }
  };

  const importar = async () => {
    if (!guildId) return;
    try {
      const ruta = await open({ multiple: false, filters: [{ name: 'Markdown', extensions: ['md', 'markdown', 'txt'] }] });
      if (typeof ruta !== 'string') return;
      if (plan.trim() && !window.confirm(t('Replace the current plan with the imported file?'))) return;
      cambiarPlan(await readTextFile(ruta));
    } catch (e) {
      showNotification(mensajeError(e, t('Could not import the file')), 'error');
    }
  };

  const exportar = async () => {
    try {
      const ruta = await save({ defaultPath: `${nombreArchivoDelPlan(plan)}.md`, filters: [{ name: 'Markdown', extensions: ['md'] }] });
      if (!ruta) return;
      await writeTextFile(ruta, plan);
      showNotification(t('Plan exported'), 'success');
    } catch (e) {
      showNotification(mensajeError(e, t('Could not export the plan')), 'error');
    }
  };

  const arrastrar = (e: React.PointerEvent<HTMLDivElement>) => {
    const caja = contenedor.current;
    if (!caja) return;
    e.preventDefault();
    const mover = (ev: PointerEvent) => {
      const r = caja.getBoundingClientRect();
      setAncho(Math.min(PANEL_MAX, Math.max(PANEL_MIN, ((ev.clientX - r.left) / r.width) * 100)));
    };
    const soltar = () => {
      window.removeEventListener('pointermove', mover);
      window.removeEventListener('pointerup', soltar);
    };
    window.addEventListener('pointermove', mover);
    window.addEventListener('pointerup', soltar);
  };

  const accionesOrdenadas = useMemo(() => (propuesta ? ordenar(propuesta.propuesta.acciones) : []), [propuesta]);
  const seguridad = useMemo(() => seguridadPropuesta(propuesta?.propuesta.acciones ?? []), [propuesta]);

  if (!guildId) {
    return <EstadoVacio titulo={t('No server selected')} descripcion={t('Pick a server in the left column to write its plan and talk to the assistant.')} />;
  }
  if (errorAgentes) return <ErrorPanel mensaje={errorAgentes} onReintentar={() => { void cargarAgentes(); }} />;
  if (!agentes) return <Cargando lineas={4} />;
  if (agentes.length === 0) {
    return (
      <EstadoVacio titulo={t('No AI agent installed')} descripcion={t('The assistant needs the claude, codex or opencode command line. Install one of them, sign in with it, and press Check again.')}>
        <ul className="asistente__instalar">
          <li><strong>claude</strong>: <code>npm install -g @anthropic-ai/claude-code</code>, {t('then run')} <code>claude</code> {t('and sign in')}</li>
          <li><strong>codex</strong>: <code>npm install -g @openai/codex</code>, {t('then run')} <code>codex login</code></li>
          <li><strong>opencode</strong>: <code>npm install -g opencode-ai</code>, {t('then run')} <code>opencode auth login</code></li>
        </ul>
        <Button variante="secundario" onClick={() => { setAgentes(null); void cargarAgentes(); }}>{t('Check again')}</Button>
      </EstadoVacio>
    );
  }
  if (errorServidor) return <ErrorPanel titulo={moderacion ? t('Could not load the conversation') : t('Could not load the plan and the conversation')} mensaje={errorServidor} onReintentar={() => setRecargaServidor((n) => n + 1)} />;
  if (cargandoServidor) return <Cargando lineas={4} />;

  const hayMensajes = mensajes.length > 0;
  const total = accionesOrdenadas.length;
  const hechas = Object.keys(avances).length;
  const textoGuardado = {
    idle: '', pendiente: t('Unsaved changes…'), guardando: t('Saving…'), guardado: t('Saved'), error: t('Not saved'),
  }[estadoGuardado];

  return (
    <div className="vista vista--llena asistente">
      <div className="asistente__paneles" ref={contenedor}>
        {!moderacion && (<>
        <section className="asistente__panel" style={{ flexBasis: `${ancho}%` }} aria-label={t('Server plan')}>
          <header className="asistente__cabecera">
            <h3>{t('Server plan')}</h3>
            <div className="asistente__acciones">
              {modo === 'execute' && estructura?.tiene_estructura && (
                <Button tamano="sm" disabled={construyendo || enviando || aplicando || !modelo} onClick={() => { void construir(); }}>
                  {construyendo ? <Loader2 size={14} className="asistente__giro" /> : <Hammer size={14} />} {construyendo ? t('Building…') : t('Build from plan')}
                </Button>
              )}
              {errorAplicar && <Button tamano="sm" onClick={() => useStore.getState().setActiveTab('settings')}>{t('Run diagnostics')}</Button>}
              {planPrevio !== null && (
                <Button variante="secundario" tamano="sm" onClick={deshacerPlan}><Undo2 size={14} /> {t('Undo')}</Button>
              )}
              <Button variante="secundario" tamano="sm" onClick={() => setManualAbierto((v) => !v)}><BookOpen size={14} /> {t('Manual')}</Button>
              <Button variante="secundario" tamano="sm" onClick={insertarPlantilla}><FilePlus size={14} /> {t('Insert template')}</Button>
              <Button variante="secundario" tamano="sm" onClick={() => { void importar(); }}><Upload size={14} /> {t('Import .md')}</Button>
              <Button variante="secundario" tamano="sm" onClick={() => { void exportar(); }}><Download size={14} /> {t('Export .md')}</Button>
              {estructura?.tiene_estructura && <Button variante="secundario" tamano="sm" onClick={() => setGuardandoPlantilla(true)}><FilePlus size={14} /> {t('Save as template')}</Button>}
            </div>
          </header>
          <GuardarPlantilla abierto={guardandoPlantilla} nombreInicial={nombreArchivoDelPlan(plan) === 'server-plan' ? '' : nombreArchivoDelPlan(plan)} onCerrar={() => setGuardandoPlantilla(false)}
            guardar={(nombre, descripcion, etiquetas) => invoke<PlantillaGuardada>('crear_plantilla_desde_plan', { plan, nombre, descripcion, etiquetas })} />
          {manualAbierto && (
            <div className="asistente__aviso asistente__aviso--info" role="region" aria-label={t('Plan manual')} style={{ display: 'block', maxHeight: '40%', overflow: 'auto' }}>
              <strong>{t('Plan manual')}</strong>
              <p>{t('Write one item per line. Lines that do not follow the syntax are free text: ARGUS keeps them but does not build them.')}</p>
              <ul>
                <li><strong>{t('Roles')}</strong>: <code>## Role: Name | color: #RRGGBB | permissions: ManageMessages, KickMembers | hoist | mentionable: no</code></li>
                <li><strong>{t('Categories')}</strong>: <code>## Category: Name | description: "text"</code></li>
                <li><strong>{t('Private category')}</strong>: <code>## Category: Staff | hide from: @everyone | view: Admin, Moderator</code></li>
                <li><strong>{t('Channels')}</strong>: <code>- text: name</code>, <code>- voice: name</code>, <code>- announcements: name</code>, <code>- forum: name</code>. {t('They belong to the last category above them.')}</li>
                <li><strong>{t('Ranges')}</strong>: <code>- voice: Table-{'{01..05}'}</code> {t('creates Table-01 … Table-05; use')} <code>{'{n}'}</code> {t('in a quoted description for the number.')}</li>
                <li><strong>{t('Literal description')}</strong>: <code>description: "Welcome!"</code></li>
                <li><strong>{t('AI-written description')}</strong>: <code>description: generate: short hint</code></li>
                <li><strong>{t('Permissions')}</strong>: <code>view: Role1, Role2</code> · <code>write: Role</code> · <code>read only: Role</code> · <code>hide from: @everyone</code></li>
                <li><strong>{t('Title')}</strong>: <code>@title = {t('My server')}</code> {t('names the file when you export the plan.')}</li>
                <li><strong>{t('Variables and comments')}</strong>: <code>@var name = value</code> {t('used as $name;')} <code>// {t('comment')}</code></li>
                <li><strong>{t('Free text')}</strong>: {t('any other line is notes for you and the assistant; it is never built.')}</li>
              </ul>
              <strong>{t('Tips to spend fewer tokens')}</strong>
              <ul>
                <li>{t('Use the structured syntax and press Build from plan: it builds without asking the AI.')}</li>
                <li>{t('Use ranges instead of listing similar channels one by one.')}</li>
                <li>{t('Write literal descriptions; use generate: only where you really want the AI to write.')}</li>
                <li>{t('Keep the plan short and remove free text you no longer need.')}</li>
              </ul>
            </div>
          )}
          <textarea
            className="ui-control asistente__plan"
            ref={areaPlan}
            value={plan}
            spellCheck={false}
            aria-label={t('Server plan')}
            placeholder={t('Describe your server in Markdown: categories, channels with their description, roles with permissions, and the permissions of each role in each channel.')}
            onChange={(e) => cambiarPlan(e.target.value)}
          />
          {estructura && estructura.avisos.length > 0 && (
            <div className="asistente__aviso asistente__aviso--advertencia" role="note" style={{ maxHeight: '20%', overflow: 'auto' }}>
              <TriangleAlert size={14} />
              <span><strong>{t('Plan warnings')}</strong>{estructura.avisos.map((a, i) => <small key={i} style={{ display: 'block' }}>{t('Line {warning}', { warning: a })}</small>)}</span>
            </div>
          )}
          <footer className="asistente__pie">
            <span>{t('{count} characters', { count: plan.length.toLocaleString() })}</span>
            <span role="status">{textoGuardado}</span>
          </footer>
        </section>

        <div
          className="asistente__divisor"
          role="separator"
          aria-orientation="vertical"
          aria-label={t('Resize panels')}
          aria-valuenow={Math.round(ancho)}
          aria-valuemin={PANEL_MIN}
          aria-valuemax={PANEL_MAX}
          tabIndex={0}
          onPointerDown={arrastrar}
          onKeyDown={(e) => {
            if (e.key === 'ArrowLeft') setAncho((a) => Math.max(PANEL_MIN, a - 2));
            if (e.key === 'ArrowRight') setAncho((a) => Math.min(PANEL_MAX, a + 2));
          }}
        />
        </>)}

        <section className="asistente__panel asistente__panel--chat" aria-label={t('Chat')}>
          <header className="asistente__cabecera asistente__cabecera--chat">
            <Select etiqueta={t('Agent')} value={agente} onChange={(e) => cambiarAgente(e.target.value)} disabled={enviando}>
              {agentes.map((a) => <option key={a.agente} value={a.agente}>{a.agente}</option>)}
            </Select>
            {agenteActual && agenteActual.modelos.length > 0 ? (
              <Select etiqueta={t('Model')} value={modelo} onChange={(e) => setModelo(e.target.value)} disabled={enviando}>
                {!agenteActual.modelos.includes(modelo) && modelo && <option value={modelo}>{modelo}</option>}
                {agenteActual.modelos.map((m) => <option key={m} value={m}>{m}</option>)}
              </Select>
            ) : (
              <Input etiqueta={t('Model')} value={modelo} placeholder={t('Model name')} onChange={(e) => setModelo(e.target.value)} disabled={enviando} />
            )}
            <div className="asistente__modo" role="group" aria-label={t('Mode')}>
              <button type="button" className={modo === 'read' ? 'activo' : ''} aria-pressed={modo === 'read'} disabled={enviando} onClick={() => setModo('read')}>{t('Read')}</button>
              {!moderacion && <button type="button" className={modo === 'plan' ? 'activo' : ''} aria-pressed={modo === 'plan'} disabled={enviando} onClick={() => setModo('plan')}>{t('Plan')}</button>}
              <button type="button" className={modo === 'execute' ? 'activo' : ''} aria-pressed={modo === 'execute'} disabled={enviando} onClick={() => setModo('execute')}>{t('Execute')}</button>
            </div>
            {moderacion && (
              <label className="asistente__limite">
                {t('Messages to read per channel')}
                <select
                  className="ui-control"
                  value={limite}
                  disabled={enviando}
                  onChange={(e) => setLimite(Number(e.target.value))}
                >
                  {LIMITES_MENSAJES.map((n) => (
                    <option key={n} value={n}>{n === LIMITE_TODOS ? t('All (up to {n})', { n }) : n}</option>
                  ))}
                </select>
              </label>
            )}
            <Button variante="ghost" tamano="sm" disabled={enviando || aplicando || !hayMensajes} onClick={() => { void reiniciar(guildId); }}>{t('New conversation')}</Button>
          </header>

          {moderacion && limite >= 500 && (
            <p className="asistente__aviso asistente__aviso--lectura" role="status">
              <TriangleAlert size={18} aria-hidden="true" />
              {t('Reading more messages takes longer, uses more tokens, and exposes more messages to the model provider.')}
            </p>
          )}
          <Dialogo
            abierto={confirmacionLectura !== null}
            titulo={t('Confirm message history reading')}
            descripcion={confirmacionLectura ? t('Read up to {n} messages per channel in {m} channels: ~{x} requests to Discord. Continue?', {
              n: confirmacionLectura.limite, m: confirmacionLectura.canales, x: confirmacionLectura.peticiones,
            }) : undefined}
            onCerrar={() => { if (!preparandoLectura) setConfirmacionLectura(null); }}
            pie={<>
              <Button variante="secundario" disabled={preparandoLectura} onClick={() => setConfirmacionLectura(null)}>{t('Cancel')}</Button>
              <Button disabled={preparandoLectura} onClick={() => { void enviar(true); }}>{t('Continue')}</Button>
            </>}
          >
            <p>{t('Estimate for one history scan, using pages of 100 messages. Short histories need fewer requests; other tools and retries may add requests.')}</p>
            <label><input type="checkbox" checked={noPreguntar} disabled={preparandoLectura} onChange={(e) => setNoPreguntar(e.target.checked)} /> {t('Do not ask again in this server')}</label>
          </Dialogo>
          <div className="asistente__mensajes" aria-live="polite">
            {!hayMensajes && (
              <EstadoVacio
                titulo={t('Talk to the assistant')}
                descripcion={moderacion
                  ? (modo === 'execute'
                    ? t('Execute mode: ask for a moderation action (warn, mute, kick, ban…). It proposes the actions and you approve them.')
                    : t('Read mode: ask about members and messages, for example who said something. The assistant cannot change anything.'))
                  : modo === 'read'
                  ? t('Read mode: ask about your server or your plan. The assistant cannot change anything.')
                  : modo === 'plan'
                    ? t('Plan mode: ask it to write or improve your plan. You review the changes and accept them.')
                    : t('Execute mode: ask it to build your plan. It proposes the changes and you approve them.')}
              />
            )}
            {sinSesion && (
              <div className="asistente__aviso asistente__aviso--error" role="alert">
                <TriangleAlert size={16} />
                <span>{t('The AI agent is not signed in. Sign in with its command line and try again')}: <code>{agente === 'opencode' ? 'opencode auth login' : agente === 'codex' ? 'codex login' : 'claude'}</code></span>
              </div>
            )}
            {mensajes.map((m) => (
              <article key={m.id} className={`asistente__mensaje asistente__mensaje--${m.rol}`}>
                {m.herramientas.length > 0 && (
                  <div className="asistente__chips">
                    {m.herramientas.map((h) => (
                      <Badge key={h.id} tono={h.ok === null ? 'info' : h.ok ? 'exito' : 'peligro'}>{h.nombre}</Badge>
                    ))}
                  </div>
                )}
                {(m.rol === 'assistant' ? textoVisible(m.texto) : m.texto) && (
                  <p className="asistente__texto">{m.rol === 'assistant' ? textoVisible(m.texto) : m.texto}</p>
                )}
                {!m.texto && !m.error && m.rol === 'assistant' && enviando && <span className="ui-skeleton" style={{ width: '40%' }} />}
                {m.error && <p className="asistente__error" role="alert">{m.error}</p>}
                {!moderacion && !enviando && !m.error && m.rol === 'assistant' && <SugerenciaPlantilla texto={m.texto} />}
              </article>
            ))}

            {cambios && (
              <section className="asistente__cambios" aria-label={t('Plan changes')}>
                <h4>{t('Plan changes')}</h4>
                <p>{t('+{added} / −{removed} lines', { added: cambios.vista.anadidas, removed: cambios.vista.quitadas })}</p>
                {cambios.vista.anadidas + cambios.vista.quitadas === 0 ? (
                  <p>{t('The proposed plan is identical to the editor.')}</p>
                ) : (
                  <DiffView lineas={cambios.vista.lineas} label={t('Plan changes')} />
                )}
                {cambios.vista.avisos.length > 0 && (
                  <div className="asistente__aviso asistente__aviso--advertencia" role="note">
                    <TriangleAlert size={16} />
                    <span>{cambios.vista.avisos.map((a) => <span key={a} style={{ display: 'block' }}>{a}</span>)}</span>
                  </div>
                )}
                <div className="asistente__acciones">
                  <Button onClick={aplicarAlPlan} disabled={cambios.vista.anadidas + cambios.vista.quitadas === 0}>{t('Apply to plan')}</Button>
                  <Button variante="secundario" onClick={() => setCambios(null)}>{t('Discard')}</Button>
                </div>
              </section>
            )}

            {propuesta && (
              <section className="asistente__propuesta" aria-label={t('Proposal')}>
                {seguridad.irreversibles.length > 0 && (
                  <div className="asistente__irreversibles" role="note">
                    <strong><TriangleAlert size={16} aria-hidden="true" /> {t('Irreversible actions — review before applying')}</strong>
                    <ul>
                      {seguridad.irreversibles.map(({ accion, indice }) => (
                        <li key={indice}>{indice + 1}. {accion.descripcion || accion.herramienta} <code>{accion.herramienta}</code> <small>{JSON.stringify(accion.args)}</small></li>
                      ))}
                    </ul>
                  </div>
                )}
                <h4>{t('Proposal')}</h4>
                {seguridad.segundosEstimados !== null && (
                  <p role="note">{t('Estimated duration: ≈{seconds} s (≈2 s per Discord request). Permission checks and rate limits may take longer.', { seconds: seguridad.segundosEstimados })}</p>
                )}
                {propuesta.propuesta.resumen && <p>{propuesta.propuesta.resumen}</p>}
                {construccion && construccion.ev === propuesta && (
                  <>
                    <p>{t('{actions} actions from the plan structure, {descriptions} descriptions written by the AI', {
                      actions: construccion.res.desde_estructura, descriptions: construccion.res.descripciones_ia,
                    })}</p>
                    {construccion.res.texto_libre > 0 && (
                      <div className="asistente__aviso asistente__aviso--info" role="note">
                        <Info size={16} />
                        <span>{t('The plan also has {count} lines of free text that were not built. Ask the assistant in the chat to handle them.', { count: construccion.res.texto_libre })}</span>
                      </div>
                    )}
                    {construccion.res.avisos.length > 0 && (
                      <div className="asistente__aviso asistente__aviso--advertencia" role="note">
                        <TriangleAlert size={16} />
                        <span><strong>{t('Plan warnings')}</strong>{construccion.res.avisos.map((a, i) => <small key={i} style={{ display: 'block' }}>{a}</small>)}</span>
                      </div>
                    )}
                  </>
                )}
                <div className="asistente__chips">
                  {propuesta.validacion.cambios.map((c) => <Badge key={c} tono="acento">{c}</Badge>)}
                </div>
                {(aplicando || hechas > 0) && (
                  <div className="asistente__progreso">
                    <div role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-valuenow={hechas} aria-label={t('Progress')}>
                      <div style={{ width: `${total ? (hechas / total) * 100 : 0}%` }} />
                    </div>
                    <span>{t('{done} of {total}', { done: hechas, total })}</span>
                  </div>
                )}
                {moderacion && (
                  <ul>
                    {accionesOrdenadas.map(({ a, i }) => {
                      const quien = argTexto(a.args, ['user_id', 'usuario', 'miembro', 'user']);
                      const motivo = argTexto(a.args, ['motivo', 'reason', 'razon']);
                      return (
                        <FilaAccion
                          key={i}
                          texto={a.descripcion || a.herramienta}
                          detalle={[
                            quien ? t('Member: {name}', { name: nombreMiembro(quien) }) : '',
                            motivo ? t('Reason: {reason}', { reason: motivo }) : '',
                          ].filter(Boolean).join(' · ')}
                          avance={avances[i]}
                          activa={aplicando && !avances[i] && i === accionesOrdenadas.find((x) => !avances[x.i])?.i}
                        />
                      );
                    })}
                  </ul>
                )}
                {!moderacion && GRUPOS().map((nombre, g) => {
                  const del = accionesOrdenadas.filter(({ a }) => grupoDe(a) === g);
                  if (del.length === 0) return null;
                  return (
                    <div key={nombre} className="asistente__grupo">
                      <h5>{nombre} <span>{del.length}</span></h5>
                      <ul>
                        {del.map(({ a, i }) => (
                          <FilaAccion key={i} texto={a.descripcion || a.herramienta} avance={avances[i]} activa={aplicando && !avances[i] && i === accionesOrdenadas.find((x) => !avances[x.i])?.i} />
                        ))}
                      </ul>
                    </div>
                  );
                })}
                {resumen && !aplicando && (
                  <p className="asistente__resumen" role="status">
                    {t('Done: {done}, failed: {failed}, skipped: {skipped}, cancelled: {cancelled}', { done: resumen.hechas, failed: resumen.fallidas, skipped: resumen.omitidas, cancelled: resumen.canceladas })}
                  </p>
                )}
                {(errorAplicar || (resumen && (resumen.fallidas > 0))) && <div><p className="asistente__error" role="alert">{errorAplicar}</p><Button onClick={() => useStore.getState().setActiveTab('settings')}>{t('Run diagnostics')}</Button></div>}
                <div className="asistente__acciones">
                  {aplicando ? (
                    <Button variante="peligro" onClick={detener} disabled={deteniendo}><Square size={14} /> {deteniendo ? t('Stopping after the current action…') : t('Stop')}</Button>
                  ) : resumen ? (
                    <>
                      <Button onClick={() => { void aplicar(); }} disabled={resumen.hechas === total}>{t('Apply')}</Button>
                      <Button variante="secundario" onClick={() => { setPropuesta(null); setResumen(null); setAvances({}); }}>{t('Close')}</Button>
                    </>
                  ) : (
                    <>
                      <Button onClick={() => { void aplicar(); }} disabled={total === 0}>{t('Apply')}</Button>
                      <Button variante="secundario" onClick={() => setPropuesta(null)}>{t('Cancel')}</Button>
                    </>
                  )}
                </div>
                <ConfirmarPeligroso
                  abierto={confirmacionAplicar?.propuesta === propuesta && confirmacionAplicar?.guildId === guildId && confirmacionAplicar?.nombre === nombreServidor}
                  titulo={t('Confirm destructive proposal')}
                  descripcion={t('This proposal deletes more than 5 channels/roles or bans more than 3 members. Type the server name to apply it.')}
                  nombre={nombreServidor}
                  textoConfirmar={t('Apply')}
                  onCerrar={() => setConfirmacionAplicar(null)}
                  onConfirmar={() => {
                    if (confirmacionAplicar?.propuesta !== propuesta || confirmacionAplicar?.guildId !== useStore.getState().activeGuildId || confirmacionAplicar?.nombre !== nombreServidor) return;
                    setConfirmacionAplicar(null);
                    return aplicar(true);
                  }}
                />
              </section>
            )}
            <div ref={finMensajes} />
          </div>

          <form className="asistente__entrada" onSubmit={(e) => { e.preventDefault(); void enviar(); }}>
            <textarea
              className="ui-control"
              rows={2}
              value={texto}
              aria-label={t('Message')}
              placeholder={t('Write a message (Enter to send, Shift+Enter for a new line)')}
              onChange={(e) => setTexto(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void enviar();
                }
              }}
            />
            {enviando ? (
              <Button variante="peligro" onClick={detener}><Square size={14} /> {t('Stop')}</Button>
            ) : (
              <Button type="submit" disabled={!texto.trim() || !modelo || aplicando || preparandoLectura || cargandoServidor}>{t('Send')}</Button>
            )}
          </form>
        </section>

        {moderacion && (
          <aside className="asistente__panel asistente__panel--avisos" aria-label={t('Recent warnings')}>
            <header className="asistente__cabecera">
              <h3>{t('Recent warnings')}</h3>
              <Button variante="ghost" tamano="sm" onClick={() => { void cargarAvisos(guildId); }}>{t('Refresh')}</Button>
            </header>
            {avisos.length === 0 ? (
              <p>{t('No warnings in this server yet.')}</p>
            ) : (
              <ul className="asistente__avisos">
                {avisos.map((a) => (
                  <li key={a.user_id}>
                    <strong>{nombreMiembro(a.user_id)}</strong>
                    <span>{a.total === 1 ? t('1 warning') : t('{count} warnings', { count: a.total })}</span>
                    <small>{t('Last reason: {reason}', { reason: a.motivo })}</small>
                  </li>
                ))}
              </ul>
            )}
          </aside>
        )}
      </div>
    </div>
  );
};

/**
 * Texto del asistente tal como se muestra: sin el bloque ```json de la
 * propuesta (es para ARGUS; la propuesta ya se ve en su tarjeta), incluido uno
 * que aún está llegando en streaming.
 */
export function textoVisible(texto: string): string {
  return texto
    .replace(/```(?:json|plan)[\s\S]*?```/gi, '')
    .replace(/```(?:json|plan)[\s\S]*$/i, '')
    .trim();
}

const FilaAccion: React.FC<{ texto: string; detalle?: string; avance?: AvanceAccion; activa: boolean }> = ({ texto, detalle, avance, activa }) => {
  const estado: EstadoAccion | 'pendiente' = avance ? avance.estado : 'pendiente';
  const etiqueta = { pendiente: t('Pending'), ok: t('Done'), error: t('Error'), omitida: t('Skipped') }[estado];
  return (
    <li className={`asistente__accion asistente__accion--${estado}`}>
      <span className="asistente__icono" role="img" aria-label={etiqueta}>
        {estado === 'ok' ? <Check size={14} /> : estado === 'pendiente' ? (activa ? <Loader2 size={14} className="asistente__giro" /> : <CircleDashed size={14} />) : <X size={14} />}
      </span>
      <span>
        {texto}
        {detalle && <small>{detalle}</small>}
        {avance && estado !== 'ok' && avance.mensaje && <small>{avance.mensaje}</small>}
      </span>
    </li>
  );
};

export const AsistenteView: React.FC = () => {
  type Pestana = 'build' | 'moderacion' | 'contexto' | 'discord';
  const [pestana, setPestana] = useState<Pestana>('build');
  return (
    <div className="vista vista--llena" style={{ padding: 0 }}>
      <div className="pestanas" role="tablist" aria-label={t('Assistant sections')} style={{ margin: 0, padding: '0 var(--sp-3)' }}>
        {([['build', t('Build')], ['moderacion', t('Moderation')], ['contexto', t('Context & personality')], ['discord', t('Discord replies')]] as [Pestana, string][]).map(([id, etiqueta]) => (
          <button key={id} role="tab" aria-selected={pestana === id} className="pestanas__tab" onClick={() => setPestana(id)}>{etiqueta}</button>
        ))}
      </div>
      {pestana === 'build' ? <><ChatAsistente key="construccion" tipo="construccion" /><TemplateTransfer /></> : pestana === 'moderacion' ? <ChatAsistente key="moderacion" tipo="moderacion" /> : pestana === 'contexto' ? <ContextoPersonalidad /> : <RespuestasDiscord onAbrirPersonalidad={() => setPestana('contexto')} />}
    </div>
  );
};

/** Default model for the assistant: sonnet on claude (good quality and price to
 *  build and moderate; opus costs much more), otherwise the first one listed. */
export function modeloPorDefecto(agente: string, modelos: string[]): string {
  if (agente === 'claude' && modelos.includes('sonnet')) return 'sonnet';
  return modelos[0] ?? '';
}
