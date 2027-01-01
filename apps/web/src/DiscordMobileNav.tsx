import { Home, MessageCircle, UserRound, Users } from 'lucide-react';
import { t } from './i18n';

export function DiscordMobileNav({
  activeTab,
  unreadDms,
  voiceActive,
  onServers,
  onMessages,
  onMembers,
  onYou,
}: {
  activeTab: 'servers' | 'messages' | 'members' | 'you';
  unreadDms: boolean;
  voiceActive?: boolean;
  onServers: () => void;
  onMessages: () => void;
  onMembers: () => void;
  onYou: () => void;
}) {
  return (
    <nav className="discord-mobile-nav" aria-label={t('Navigation')}>
      <button type="button" aria-current={activeTab === 'servers' ? 'page' : undefined} className={activeTab === 'servers' ? 'active' : ''} onClick={onServers}>
        <span className="voice-navigation-icon"><Home size={20}/>{voiceActive && <i title={t('Active voice channels')}/>}</span>
        <span>{t('Servers')}</span>
      </button>
      <button type="button" aria-current={activeTab === 'messages' ? 'page' : undefined} className={activeTab === 'messages' ? 'active' : ''} onClick={onMessages}>
        <span className="discord-mob-icon-wrap">
          <MessageCircle size={20} />
          {unreadDms && <i className="discord-mob-badge" />}
        </span>
        <span>{t('Messages')}</span>
      </button>
      <button type="button" aria-current={activeTab === 'members' ? 'page' : undefined} className={activeTab === 'members' ? 'active' : ''} onClick={onMembers}>
        <Users size={20} />
        <span>{t('Members')}</span>
      </button>
      <button type="button" aria-current={activeTab === 'you' ? 'page' : undefined} className={activeTab === 'you' ? 'active' : ''} onClick={onYou}>
        <UserRound size={20} />
        <span>{t('You')}</span>
      </button>
    </nav>
  );
}
