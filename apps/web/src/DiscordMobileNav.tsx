import { Home, MessageCircle, UserRound, Users } from 'lucide-react';
import { t } from './i18n';

export function DiscordMobileNav({
  activeTab,
  unreadDms,
  onServers,
  onMessages,
  onMembers,
  onYou,
}: {
  activeTab: 'servers' | 'messages' | 'members' | 'you';
  unreadDms: boolean;
  onServers: () => void;
  onMessages: () => void;
  onMembers: () => void;
  onYou: () => void;
}) {
  return (
    <nav className="discord-mobile-nav" aria-label={t('Navigation')}>
      <button type="button" className={activeTab === 'servers' ? 'active' : ''} onClick={onServers}>
        <Home size={20} />
        <span>{t('Servers')}</span>
      </button>
      <button type="button" className={activeTab === 'messages' ? 'active' : ''} onClick={onMessages}>
        <span className="discord-mob-icon-wrap">
          <MessageCircle size={20} />
          {unreadDms && <i className="discord-mob-badge" />}
        </span>
        <span>{t('Messages')}</span>
      </button>
      <button type="button" className={activeTab === 'members' ? 'active' : ''} onClick={onMembers}>
        <Users size={20} />
        <span>{t('Members')}</span>
      </button>
      <button type="button" className={activeTab === 'you' ? 'active' : ''} onClick={onYou}>
        <UserRound size={20} />
        <span>{t('You')}</span>
      </button>
    </nav>
  );
}
