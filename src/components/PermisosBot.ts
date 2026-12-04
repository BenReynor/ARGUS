// Lista de permisos del bot en el Panel. En `.ts` (con `React.createElement`)
// para que los tests de Node la rendericen sin compilar JSX.
import React from 'react';
import { CircleCheck, TriangleAlert } from 'lucide-react';
import { t } from '../i18n.ts';

/** Nombre visible de cada permiso (la clave es el nombre que devuelve el backend). */
export const nombrePermiso = (permiso: string): string => {
  switch (permiso) {
    case 'Ver canales': return t('View channels');
    case 'Enviar mensajes': return t('Send messages');
    case 'Leer el historial de mensajes': return t('Read message history');
    case 'Gestionar canales': return t('Manage channels');
    case 'Gestionar roles': return t('Manage roles');
    case 'Moderar miembros': return t('Moderate members');
    case 'Expulsar miembros': return t('Kick members');
    case 'Banear miembros': return t('Ban members');
    default: return permiso;
  }
};

/** Por qué importa cada permiso del bot; se muestra solo cuando falta. */
export const explicacionPermiso = (permiso: string): string => {
  switch (permiso) {
    case 'Ver canales': return t('Without it the bot cannot see the channels or sync the map.');
    case 'Enviar mensajes': return t('It will not be able to send messages or replies.');
    case 'Leer el historial de mensajes': return t('It will not be able to read earlier messages in channels.');
    case 'Gestionar canales': return t('It will not be able to create, edit or delete channels.');
    case 'Gestionar roles': return t('It will not be able to create, edit or assign roles.');
    case 'Moderar miembros': return t('It will not be able to time out members.');
    case 'Expulsar miembros': return t('It will not be able to kick members.');
    case 'Banear miembros': return t('It will not be able to ban members.');
    default: return t('Some actions will be disabled.');
  }
};

export interface PermisosBotProps {
  /** Permisos que el Panel comprueba, en orden. */
  requeridos: readonly string[];
  /** Permisos que el bot tiene en el servidor. */
  concedidos: readonly string[];
}

/**
 * Cada permiso lleva un icono y una palabra de estado: correcto + «Granted» si
 * lo tiene, aviso + «Missing» y la explicación si falta. Sin recuadros que
 * parezcan casillas.
 */
export const PermisosBot: React.FC<PermisosBotProps> = ({ requeridos, concedidos }) => {
  const h = React.createElement;
  const faltan = requeridos.filter((p) => !concedidos.includes(p));
  return h(React.Fragment, null,
    h('ul', { className: 'dash__permisos' },
      requeridos.map((permiso) => {
        const tiene = concedidos.includes(permiso);
        const Icono = tiene ? CircleCheck : TriangleAlert;
        return h('li', { key: permiso, className: `dash__permiso dash__permiso--${tiene ? 'concedido' : 'falta'}` },
          h('span', { className: 'dash__permiso-estado' },
            h(Icono, { size: 16, 'aria-hidden': true, className: 'dash__permiso-icono' }),
            h('span', { className: 'dash__permiso-etiqueta' }, tiene ? t('Granted') : t('Missing')),
          ),
          h('span', { className: 'dash__permiso-nombre' }, nombrePermiso(permiso)),
          tiene ? null : h('span', { className: 'dash__permiso-nota' }, explicacionPermiso(permiso)),
        );
      }),
    ),
    faltan.length > 0
      ? h('p', { className: 'dash__permiso-nota' }, t('{count} permissions missing: grant them to the bot role in Discord to enable those actions.', { count: faltan.length }))
      : null,
  );
};
