// Aviso de error de carga de una sección: título traducido, explicación,
// detalle técnico plegado y botón «Reintentar». Sin JSX, hooks ni CSS para
// poder renderizarlo en los tests de `node --test` (los estilos están en
// ui.css, que importa ui/index.tsx).
import React from 'react';
import { t } from '../../i18n.ts';

export interface AvisoErrorProps {
  /** Detalle técnico del fallo (texto del backend); va dentro del desplegable. */
  mensaje?: string | null;
  /** Título ya traducido; por defecto «Could not load this section». */
  titulo?: string;
  /** Explicación ya traducida; por defecto una sugerencia genérica. */
  descripcion?: string;
  /** Vuelve a pedir los datos de la sección. */
  onReintentar: () => void;
  /** Desactiva el botón mientras se reintenta. */
  reintentando?: boolean;
}

const h = React.createElement;

export const AvisoError = ({ mensaje, titulo, descripcion, onReintentar, reintentando = false }: AvisoErrorProps): React.ReactElement => {
  const detalle = (mensaje ?? '').trim();
  return h(
    'div',
    { className: 'ui-estado ui-estado--error ui-aviso-error', role: 'alert' },
    h('span', { className: 'ui-estado__titulo' }, titulo ?? t('Could not load this section')),
    h('span', { className: 'ui-aviso-error__descripcion' }, descripcion ?? t('Check the connection and the bot permissions, then try again.')),
    detalle
      ? h(
          'details',
          { className: 'ui-aviso-error__detalle' },
          h('summary', null, t('Technical details')),
          h('pre', null, detalle),
        )
      : null,
    h(
      'button',
      {
        type: 'button',
        className: 'ui-btn ui-btn--secundario',
        disabled: reintentando,
        'aria-busy': reintentando,
        onClick: () => onReintentar(),
      },
      t('Retry'),
    ),
  );
};
