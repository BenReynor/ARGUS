/**
 * Estado de los botones de la vista Roles (lógica pura, sin React ni i18n,
 * para poder probarla con `node --test`).
 *
 * - Sin el permiso «Gestionar roles» del bot, crear, editar, borrar, subir,
 *   bajar y duplicar quedan desactivados y su tooltip es el motivo (que nombra
 *   el permiso que falta).
 * - @everyone no se puede borrar ni mover en Discord: esos botones no se muestran.
 */

export type AccionRol = 'subir' | 'bajar' | 'editar' | 'borrar' | 'duplicar';

export interface EstadoBoton {
  visible: boolean;
  desactivado: boolean;
  /** Motivo de que esté desactivado (para el tooltip), o null si se puede usar. */
  motivo: string | null;
}

export interface VecinoRol { bloqueado: boolean; esEveryone: boolean }

export interface EntradaAccionesRol {
  esEveryone: boolean;
  /** Texto de permiso ausente («Gestionar roles»), o null si el bot lo tiene o se desconoce. */
  motivoGestion: string | null;
  /** Texto de jerarquía si el rol está a la altura del rol más alto del bot o por encima, o null. */
  motivoJerarquia: string | null;
  /** Texto si hay una búsqueda activa (no se puede reordenar una lista filtrada), o null. */
  motivoBusqueda: string | null;
  moviendo: boolean;
  /** Rol inmediatamente por encima en la lista (null si es el primero). */
  sobre: VecinoRol | null;
  /** Rol inmediatamente por debajo en la lista (null si es el último). */
  bajo: VecinoRol | null;
}

const activo = (): EstadoBoton => ({ visible: true, desactivado: false, motivo: null });
const oculto = (): EstadoBoton => ({ visible: false, desactivado: true, motivo: null });
const desactivado = (motivo: string | null): EstadoBoton => ({ visible: true, desactivado: true, motivo });

/** Botón «Crear rol» de la cabecera. */
export const estadoCrearRol = (motivoGestion: string | null, hayServidor: boolean): EstadoBoton =>
  motivoGestion ? desactivado(motivoGestion) : hayServidor ? activo() : desactivado(null);

export const accionesRol = (e: EntradaAccionesRol): Record<AccionRol, EstadoBoton> => {
  // El permiso que falta manda sobre cualquier otro motivo.
  const motivo = e.motivoGestion ?? e.motivoJerarquia;

  const mover = (vecino: VecinoRol | null): EstadoBoton => {
    if (e.esEveryone) return oculto();
    if (motivo) return desactivado(motivo);
    if (e.motivoBusqueda) return desactivado(e.motivoBusqueda);
    if (e.moviendo || !vecino || vecino.bloqueado || vecino.esEveryone) return desactivado(null);
    return activo();
  };

  return {
    subir: mover(e.sobre),
    bajar: mover(e.bajo),
    editar: motivo ? desactivado(motivo) : activo(),
    borrar: e.esEveryone ? oculto() : motivo ? desactivado(motivo) : activo(),
    // Duplicar crea un rol nuevo (al fondo de la jerarquía): solo exige el permiso.
    duplicar: e.motivoGestion ? desactivado(e.motivoGestion) : activo(),
  };
};
