/**
 * Cola de notificaciones (toasts): lógica pura, sin React ni store, para
 * poder probarla sola.
 *
 * - Dos avisos seguidos con el mismo texto y tipo se agrupan en uno con
 *   contador («×4») en vez de apilarse.
 * - Los errores recuerdan la sección donde se produjeron y se descartan al
 *   cambiar de sección (ya no hablan de lo que el usuario está viendo).
 * - Solo se ven `MAX_VISIBLES` a la vez; el resto espera en la cola y aparece
 *   cuando se cierra uno de los visibles.
 */

export type ToastType = 'info' | 'success' | 'error' | 'warning';

export interface ToastItem {
  id: number;
  message: string;
  type: ToastType;
  operationId?: string;
  botId?: string;
  /** Veces que se ha repetido seguido (1 = sin repetir). */
  count: number;
  /** Sección (pestaña) donde se produjo; solo importa en los errores. */
  section?: string;
}

/** Notificaciones visibles a la vez como mucho. */
export const MAX_VISIBLES = 3;
/** Tamaño máximo de la cola (visibles + en espera); se descartan las más antiguas. */
export const MAX_COLA = 10;

export interface NuevaNotificacion {
  message: string;
  type: ToastType;
  operationId?: string;
  botId?: string;
  section?: string;
}

/** Añade una notificación; si la última de la cola tiene el mismo texto y tipo, suma su contador. */
export const agregarNotificacion = (cola: ToastItem[], nueva: NuevaNotificacion, id: number): ToastItem[] => {
  const ultima = cola[cola.length - 1];
  if (ultima && ultima.message === nueva.message && ultima.type === nueva.type) {
    const agrupada: ToastItem = {
      ...ultima,
      count: ultima.count + 1,
      operationId: nueva.operationId ?? ultima.operationId,
      botId: nueva.operationId ? nueva.botId : ultima.botId,
      section: nueva.section ?? ultima.section,
    };
    return [...cola.slice(0, -1), agrupada];
  }
  return [...cola, { id, ...nueva, count: 1 }].slice(-MAX_COLA);
};

/** Quita la notificación con ese id. */
export const quitarNotificacion = (cola: ToastItem[], id: number): ToastItem[] => cola.filter((n) => n.id !== id);

/** Al pasar a otra sección se descartan los errores producidos en una sección distinta. */
export const descartarErroresDeOtraSeccion = (cola: ToastItem[], seccion: string): ToastItem[] => {
  const filtrada = cola.filter((n) => n.type !== 'error' || n.section === undefined || n.section === seccion);
  return filtrada.length === cola.length ? cola : filtrada;
};

/** Las que se muestran: las más antiguas de la cola, hasta `MAX_VISIBLES`. */
export const notificacionesVisibles = (cola: ToastItem[]): ToastItem[] => cola.slice(0, MAX_VISIBLES);

/** Texto del contador de repeticiones («×4»), o null si no se repite. */
export const textoContador = (n: ToastItem): string | null => (n.count > 1 ? `×${n.count}` : null);
