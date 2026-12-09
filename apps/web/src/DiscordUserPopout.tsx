import { useEffect, useRef, useState, type FormEvent } from 'react';
import { MessageCircle, Phone, ShieldBan, Send, X } from 'lucide-react';
import type { PublicUser, ServerMember } from '@dorham/contracts';
import { Avatar } from './UserAvatar';
import { RankBadge } from './Features';
import { assetUrl } from './api';
import { t } from './i18n';

export function DiscordUserPopout({
  user,
  meId,
  online,
  member,
  blocked,
  canCall,
  onClose,
  onStartDM,
  onQuickMessage,
  onStartCall,
  onToggleBlock,
  ping,
}: {
  user: PublicUser;
  meId: string;
  online: boolean;
  member?: ServerMember;
  blocked?: boolean;
  canCall?: boolean;
  onClose: () => void;
  onStartDM: (user: PublicUser) => void;
  onQuickMessage: (user: PublicUser, text: string) => Promise<void>;
  onStartCall?: (user: PublicUser) => void;
  onToggleBlock?: (user: PublicUser) => void;
  ping?: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [quickText, setQuickText] = useState('');
  const [sending, setSending] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  async function submitQuick(e: FormEvent) {
    e.preventDefault();
    const text = quickText.trim();
    if (!text || sending) return;
    setSending(true);
    try {
      await onQuickMessage(user, text);
      setQuickText('');
      onClose();
    } finally {
      setSending(false);
    }
  }

  const isMe = user.id === meId;
  const hasVisibleRoles = Boolean(
    (member?.role && member.role !== 'member') ||
    (member?.customRoles && member.customRoles.length > 0) ||
    (user.tags && user.tags.length > 0)
  );
  const statusLabel = !online
    ? t('Offline')
    : user.status === 'busy'
      ? t('Do not disturb')
      : user.status === 'idle'
        ? t('Idle')
        : t('Online');

  return (
    <div className="discord-popout-backdrop" onMouseDown={e => { if (e.target === e.currentTarget) onClose(); }}>
      <div ref={ref} className="discord-user-popout" role="dialog" aria-label={user.displayName}>
        <div
          className="discord-popout-banner large"
          style={
            user.profileBanner
              ? { backgroundImage: `url(${assetUrl(user.profileBanner)})`, backgroundSize: 'cover', backgroundPosition: 'center' }
              : { background: user.profileAccent || 'linear-gradient(135deg, #5865f2 0%, #3b42a8 100%)' }
          }
        >
          <button type="button" className="discord-popout-close" aria-label={t('Close dialog')} onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="discord-popout-body">
          <div className="discord-popout-avatar-row">
            <div className="discord-popout-avatar-ring">
              <Avatar user={user} online={online} />
            </div>
            {!isMe && !user.deleted && (
              <div className="discord-popout-quick-actions">
                <button type="button" className="discord-round-action" title={t('Direct message')} onClick={() => onStartDM(user)}>
                  <MessageCircle size={16} />
                </button>
                {canCall && onStartCall && (
                  <button type="button" className="discord-round-action" title={t('Start voice call')} onClick={() => onStartCall(user)}>
                    <Phone size={16} />
                  </button>
                )}
                {onToggleBlock && (
                  <button
                    type="button"
                    className={`discord-round-action ${blocked ? 'danger' : ''}`}
                    title={blocked ? t('Unblock person') : t('Block person')}
                    onClick={() => onToggleBlock(user)}
                  >
                    <ShieldBan size={16} />
                  </button>
                )}
              </div>
            )}
          </div>

          <div className="discord-popout-card-inner">
            <div className="discord-popout-names">
              <h3 dir="auto">
                {user.displayName}
                {user.rankBadge && user.rankBadge !== 'none' && <RankBadge user={user} />}
              </h3>
              <div className="discord-popout-handle">
                <span dir="ltr">@{user.username}</span>
                <span className="discord-popout-status-pill">
                  <i className={`discord-dot ${online ? user.status : 'offline'}`} />
                  {statusLabel}
                </span>
                {ping}
              </div>
            </div>

            {user.bio && (
              <div className="discord-popout-block">
                <span className="discord-popout-label">{t('ABOUT ME')}</span>
                <p dir="auto">{user.bio}</p>
              </div>
            )}

            {hasVisibleRoles && (
              <div className="discord-popout-block">
                <span className="discord-popout-label">{t('ROLES')}</span>
                <div className="discord-role-pills">
                  {member?.role && member.role !== 'member' && (
                    <span className="discord-role-pill">
                      <i style={{ background: member.role === 'owner' ? '#f0b232' : '#5865f2' }} />
                      {t(member.role)}
                    </span>
                  )}
                  {member?.customRoles?.map(role => (
                    <span key={role.id} className="discord-role-pill">
                      <i style={{ background: role.color }} />
                      {role.name}
                    </span>
                  ))}
                  {user.tags?.map(tag => (
                    <span key={tag.id} className="discord-role-pill">
                      <i style={{ background: tag.color }} />
                      {tag.name}
                    </span>
                  ))}
                </div>
              </div>
            )}

            {!isMe && !user.deleted && !blocked && (
              <form className="discord-popout-dm-form" onSubmit={e => { void submitQuick(e); }}>
                <input
                  dir="auto"
                  placeholder={t('Message @{name}', { name: user.displayName })}
                  value={quickText}
                  onChange={e => setQuickText(e.target.value)}
                  disabled={sending}
                />
                {quickText.trim() && (
                  <button type="submit" disabled={sending} aria-label={t('Send')}>
                    <Send size={15} />
                  </button>
                )}
              </form>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
