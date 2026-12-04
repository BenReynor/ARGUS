// Celda «Permisos clave» de la tabla de Roles. En `.ts` (con `React.createElement`)
// para que los tests de Node la rendericen sin compilar JSX.
import React from 'react';
import { t, idiomaActual } from '../i18n.ts';
import { GRUPOS_PERMISOS, nombrePermiso } from '../i18n/permisos.ts';

/** Máximo de permisos clave visibles en la celda; el resto va como «+N». */
export const MAX_CLAVE = 3;

const BIT_ADMIN = 3;

/**
 * Permisos clave en orden de importancia: [bits de Discord, etiqueta].
 * «Moderate» agrupa expulsar, banear y aislar (timeout).
 */
// Los de un solo bit usan el traductor compartido de permisos (nombre oficial de
// Discord en inglés, catálogo en español), igual que el tooltip y el resto de la app.
const NOMBRE_POR_BIT = new Map<number, string>(GRUPOS_PERMISOS.flatMap(({ permisos }) => permisos));
const p = (bit: number): [number[], () => string] =>
  [[bit], () => nombrePermiso(NOMBRE_POR_BIT.get(bit) ?? String(bit), idiomaActual())];
// Servidor, roles, canales, (moderar), mensajes, webhooks, apodos, auditoría, @everyone.
const CLAVE: [number[], () => string][] = [
  [[BIT_ADMIN], () => t('Administrator')],
  p(5), p(28), p(4),
  [[1, 2, 40], () => t('Moderate')],
  p(13), p(29), p(27), p(7), p(17),
];

export interface ResumenClave {
  /** El campo de bits no se pudo leer. */
  desconocido: boolean;
  admin: boolean;
  /** Todos los permisos clave del rol, en orden de importancia. */
  claves: string[];
  /** Los que caben en la celda (como mucho MAX_CLAVE). */
  visibles: string[];
  /** Cuántos permisos clave quedan fuera de la celda. */
  resto: number;
  /** Detalle completo para el tooltip: cada permiso concedido, con su nombre. */
  detalle: string;
}

/** Calcula los permisos clave de un rol a partir de su campo de bits (texto). */
export const permisosClave = (permisos: string | null | undefined): ResumenClave => {
  let bits: bigint;
  try {
    bits = BigInt(permisos || '0');
  } catch {
    const texto = t('Unknown permissions');
    return { desconocido: true, admin: false, claves: [], visibles: [], resto: 0, detalle: texto };
  }
  const tiene = (bit: number) => ((bits >> BigInt(bit)) & 1n) === 1n;
  const admin = tiene(BIT_ADMIN);
  const claves = CLAVE.filter(([b]) => b.some(tiene)).map(([, etiqueta]) => etiqueta());
  const visibles = claves.slice(0, MAX_CLAVE);

  // Detalle: todos los permisos concedidos con nombre conocido, y cuántos más hay.
  const idioma = idiomaActual();
  const conocidos = new Set<number>([BIT_ADMIN]);
  const nombres: string[] = [];
  for (const { permisos: lista } of GRUPOS_PERMISOS) {
    for (const [bit, nombre] of lista) {
      conocidos.add(bit);
      if (tiene(bit)) nombres.push(nombrePermiso(nombre, idioma));
    }
  }
  let otros = 0;
  for (let b = 0; (bits >> BigInt(b)) > 0n; b++) if (tiene(b) && !conocidos.has(b)) otros++;
  const lineas: string[] = [];
  if (admin) lineas.push(t('Administrator: every permission, ignoring channel overwrites'));
  if (nombres.length) lineas.push(...nombres);
  if (otros) lineas.push(t('{count} other permissions', { count: otros }));
  if (!lineas.length) lineas.push(t('No permissions'));

  return { desconocido: false, admin, claves, visibles, resto: claves.length - visibles.length, detalle: lineas.join('\n') };
};

export interface PermisosClaveRolProps {
  /** Campo de bits de permisos del rol (texto, como lo envía Discord). */
  permisos: string | null | undefined;
}

/**
 * Hasta tres permisos clave del rol y «+N» si hay más; el detalle completo va en
 * el tooltip. Sin permisos clave dice «No special permissions».
 */
export const PermisosClaveRol: React.FC<PermisosClaveRolProps> = ({ permisos }) => {
  const h = React.createElement;
  const r = permisosClave(permisos);
  const title = r.claves.length ? `${r.claves.join(', ')}\n\n${r.detalle}` : r.detalle;
  if (r.desconocido) return h('span', { className: 'rol-claves rol-claves--vacio', title }, r.detalle);
  if (!r.claves.length) return h('span', { className: 'rol-claves rol-claves--vacio', title }, t('No special permissions'));
  return h('span', { className: 'rol-claves', title },
    r.visibles.map((nombre, i) => h('span', {
      key: nombre,
      className: `rol-clave${i === 0 && r.admin ? ' rol-clave--admin' : ''}`,
    }, nombre)),
    r.resto > 0
      ? h('span', { className: 'rol-clave rol-clave--mas', 'aria-label': t('{count} more', { count: r.resto }) }, `+${r.resto}`)
      : null,
  );
};
