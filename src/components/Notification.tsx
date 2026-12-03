import React, { useEffect } from 'react';
import { useNotifications, useHideNotification, useStore } from '../store/useStore';
import { notificacionesVisibles, textoContador, type ToastItem, type ToastType } from '../notificaciones';
import { t } from '../i18n';
import { CheckCircle, AlertCircle, Info, AlertTriangle, X } from 'lucide-react';

const DURACION_MS: Record<ToastType, number> = { success: 4000, info: 4000, warning: 6000, error: 8000 };

const icons: Record<ToastType, any> = {
  success: CheckCircle,
  error: AlertCircle,
  info: Info,
  warning: AlertTriangle,
};

const colors: Record<ToastType, string> = {
  success: 'var(--success)',
  error: 'var(--danger)',
  info: 'var(--info)',
  warning: 'var(--warning)',
};

const Toast: React.FC<{ toast: ToastItem; onClose: (id: number) => void }> = ({ toast, onClose }) => {
  // Una repetición agrupada (count sube) vuelve a contar el tiempo desde cero.
  useEffect(() => {
    const timer = setTimeout(() => onClose(toast.id), DURACION_MS[toast.type]);
    return () => clearTimeout(timer);
  }, [toast.id, toast.type, toast.count, onClose]);

  const Icon = icons[toast.type];
  const contador = textoContador(toast);
  return (
    <div
      className={`toast toast-${toast.type}`}
      role={toast.type === 'error' ? 'alert' : 'status'}
      style={{ '--toast-color': colors[toast.type] } as React.CSSProperties}
    >
      <Icon size={18} className="toast__icono" />
      <span className="toast__texto">{toast.message}</span>
      {contador && <span className="toast__contador" title={t('Repeated {count} times', { count: toast.count })}>{contador}</span>}
      {toast.operationId && toast.botId === useStore.getState().config.active_bot_id && <button onClick={() => { useStore.getState().openActivityOperation(toast.operationId!); onClose(toast.id); }}>{t('View operation')}</button>}
      <button className="icon-btn" aria-label={t('Close notification')} onClick={() => onClose(toast.id)}>
        <X size={14} />
      </button>
    </div>
  );
};

export const Notification: React.FC = () => {
  const notifications = useNotifications();
  const hideNotification = useHideNotification();

  if (notifications.length === 0) return null;

  return (
    <div className="toasts" aria-live="polite">
      {notificacionesVisibles(notifications).map((n) => (
        <Toast key={n.id} toast={n} onClose={hideNotification} />
      ))}
    </div>
  );
};
