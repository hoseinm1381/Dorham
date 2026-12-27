import type { ReactNode } from 'react';
import {
  Hash,
  Inbox,
  Menu,
  MessageCircle,
  PanelRightClose,
  PanelRightOpen,
  Phone,
  Pin,
  Search,
  Users,
  Volume2,
  X,
} from 'lucide-react';
import type { Channel, PublicUser } from '@dorham/contracts';
import type { Page } from './ActivityCenter';
import { AndroidChatNotifications } from './AndroidNotifications';
import { request, serverUrl } from './api';
import { IconButton } from './AppPrimitives';
import { toggleUserBlock } from './AppProfileDialog';
import type { Snapshot } from './app-types';
import { t as tr } from './i18n';
import { ReleaseActions } from './ReleaseActions';

export function AppTopbar({
  snapshot,
  isDiscord,
  compact,
  mobileNav,
  voiceActive,
  conversationId,
  activeChannel,
  activeDM,
  connected,
  online,
  inCall,
  transfersBusy,
  membersCollapsed,
  unread,
  pingSelf,
  onToggleMobileNav,
  onOpenCenter,
  onOpenFinder,
  onStartDirectCall,
  onCloseDM,
  onRefresh,
  onRun,
  onToggleMembers,
}: {
  snapshot: Snapshot;
  isDiscord: boolean;
  compact: boolean;
  mobileNav: boolean;
  voiceActive: boolean;
  conversationId: string | null;
  activeChannel: Channel | undefined;
  activeDM: Snapshot['dms'][number] | undefined;
  connected: boolean;
  online: Set<string>;
  inCall: boolean;
  transfersBusy: boolean;
  membersCollapsed: boolean;
  unread: (cv: string | null) => boolean;
  pingSelf: ReactNode;
  onToggleMobileNav: () => void;
  onOpenCenter: (page: Page) => void;
  onOpenFinder: (mode: 'search' | 'pins') => void;
  onStartDirectCall: (dmId: string) => void;
  onCloseDM: (dmId: string) => void;
  onRefresh: () => Promise<void>;
  onRun: (fn: () => Promise<unknown>) => Promise<void>;
  onToggleMembers: () => void;
}) {
  const hasUnread = Object.keys(snapshot.unread).some(id => unread(id));

  return (
    <header className="topbar">
      <button
        type="button"
        className="icon-button"
        title={tr('Toggle navigation')}
        aria-label={tr('Toggle navigation')}
        aria-expanded={mobileNav}
        onClick={onToggleMobileNav}
      >
        <span className="voice-navigation-icon">
          <Menu />
          {voiceActive && <i title={tr('Active voice channels')} />}
        </span>
      </button>

      <span className="topbar-symbol">
        {conversationId ? (
          activeDM ? (
            <MessageCircle />
          ) : activeChannel?.kind === 'voice' ? (
            <Volume2 />
          ) : (
            <Hash />
          )
        ) : (
          <Users />
        )}
      </span>

      <strong>
        {activeChannel?.name ||
          activeDM?.user.displayName ||
          (isDiscord ? tr('Friends') : tr('People'))}
      </strong>
      <span className="topbar-divider" />
      <span className="topbar-description">
        {activeDM
          ? tr('A conversation just for you two')
          : activeChannel?.kind === 'voice'
            ? tr('Voice channel text chat')
            : conversationId
              ? tr('A little conversation goes a long way.')
              : tr('Your people, all in one place.')}
      </span>

      <div className="topbar-actions">
        <button
          className="icon-button activity-trigger"
          aria-label={tr('Activity center')}
          title={tr('Quick switcher') + ' · Ctrl+K / ' + tr('Inbox') + ' · Ctrl+I'}
          onClick={() => onOpenCenter(hasUnread ? 'Inbox' : 'Switch')}
        >
          <Inbox size={18} />
          {hasUnread && <i />}
        </button>

        {conversationId && (
          <>
            <IconButton title={tr('Search messages')} onClick={() => onOpenFinder('search')}>
              <Search size={18} />
            </IconButton>
            <IconButton title={tr('Pinned messages')} onClick={() => onOpenFinder('pins')}>
              <Pin size={18} />
            </IconButton>
          </>
        )}

        {conversationId && (
          <AndroidChatNotifications accountId={snapshot.me.id} conversationId={conversationId} />
        )}

        <ReleaseActions
          inCall={inCall}
          pending={transfersBusy}
          draftPrefix={snapshot.me.id + '\n' + (serverUrl() || location.origin) + '\n'}
        />

        {activeDM && (
          <>
            {snapshot.directCalls &&
              !snapshot.me.guest &&
              !activeDM.user.guest &&
              !activeDM.user.deleted &&
              !activeDM.blocked && (
                <IconButton
                  title={tr('Start voice call')}
                  disabled={!connected || !online.has(activeDM.user.id) || inCall}
                  onClick={() => onStartDirectCall(activeDM.id)}
                >
                  <Phone />
                </IconButton>
              )}
            <IconButton
              title={tr('Close chat')}
              onClick={() => {
                void onRun(async () => {
                  await request(`/dms/${activeDM.id}/close`, {});
                  onCloseDM(activeDM.id);
                  await onRefresh();
                });
              }}
            >
              <X />
            </IconButton>
            {!activeDM.user.deleted && (
              <button
                className="chat-block-button"
                onClick={() => {
                  void onRun(() =>
                    toggleUserBlock(activeDM.user.id, Boolean(activeDM.blockedByMe), onRefresh),
                  );
                }}
              >
                {tr(activeDM.blockedByMe ? 'Unblock person' : 'Block person')}
              </button>
            )}
          </>
        )}

        <span className={`connection-pill ${connected ? '' : 'disconnected'}`}>
          <i />
          {connected ? tr('All connected') : tr('Reconnecting')}
          {connected && pingSelf}
        </span>

        <IconButton
          title={tr(
            compact
              ? 'Show members panel'
              : membersCollapsed
                ? 'Show members panel'
                : 'Minimize members panel',
          )}
          onClick={onToggleMembers}
        >
          {membersCollapsed ? <PanelRightOpen /> : <PanelRightClose />}
        </IconButton>
      </div>
    </header>
  );
}

export type AppTopbarUser = PublicUser;
