import { useState, type ReactNode } from 'react';
import { ChevronDown, ChevronRight, FolderPlus, Hash, MessageSquare, Plus } from 'lucide-react';
import type { Channel, ChannelCategory, Server, VoiceRoom } from '@dorham/contracts';
import { request } from './api';
import { t } from './i18n';
import { VoiceDuration } from './VoiceDuration';
import { VoiceChannelIcon } from './CallParticipants';

const COLLAPSED_KEY = 'dorham.collapsed-categories';

function loadCollapsed(): Record<string, boolean> {
  try {
    const raw = localStorage.getItem(COLLAPSED_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

export function DiscordChannelSidebar({
  server,
  categories,
  channels,
  conversationId,
  room,
  connected,
  voiceBusy,
  voiceStarts,
  voiceCount,
  unread,
  canManageChannels,
  onSelectText,
  onSelectVoice,
  onOpenVoiceChat,
  onAddChannel,
  onRefresh,
  onError,
  renderVoiceDetails,
  dropProps,
}: {
  server: Server;
  categories: ChannelCategory[];
  channels: Channel[];
  conversationId: string | null;
  room: VoiceRoom | null;
  connected: boolean;
  voiceBusy: boolean;
  voiceStarts: Map<string, number | undefined>;
  voiceCount: (channelId: string) => number;
  unread: (cv: string | null) => boolean;
  canManageChannels: boolean;
  onSelectText: (channel: Channel) => void;
  onSelectVoice: (channel: Channel) => void;
  onOpenVoiceChat: (channel: Channel) => void;
  onAddChannel: (kind: 'text' | 'voice') => void;
  onRefresh: () => Promise<void>;
  onError: (err: unknown) => void;
  renderVoiceDetails: (channel: Channel) => ReactNode;
  dropProps: (channel: Channel) => Record<string, unknown>;
}) {
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>(loadCollapsed);
  const [creatingCat, setCreatingCat] = useState(false);
  const [catName, setCatName] = useState('');
  const [busyCat, setBusyCat] = useState(false);

  function toggleCollapse(key: string) {
    setCollapsed(prev => {
      const next = { ...prev, [key]: !prev[key] };
      try { localStorage.setItem(COLLAPSED_KEY, JSON.stringify(next)); } catch { /* ignore */ }
      return next;
    });
  }

  async function submitCategory(e: React.FormEvent) {
    e.preventDefault();
    const name = catName.trim();
    if (!name || busyCat) return;
    setBusyCat(true);
    try {
      await request(`/servers/${server.id}/categories`, { name });
      setCatName('');
      setCreatingCat(false);
      await onRefresh();
    } catch (err) {
      onError(err);
    } finally {
      setBusyCat(false);
    }
  }

  const serverCats = categories.filter(c => c.serverId === server.id);
  const serverChannels = channels.filter(c => c.serverId === server.id);
  const catIds = new Set(serverCats.map(c => c.id));
  const uncategorizedText = serverChannels.filter(c => (!c.categoryId || !catIds.has(c.categoryId)) && c.kind === 'text');
  const uncategorizedVoice = serverChannels.filter(c => (!c.categoryId || !catIds.has(c.categoryId)) && c.kind === 'voice');

  function renderChannel(channel: Channel) {
    const isText = channel.kind === 'text';
    const isSelected = conversationId === channel.conversationId;
    const isInVoice = room?.channelId === channel.id;
    const hasUnread = unread(channel.conversationId);
    const occupants = !isText ? voiceCount(channel.id) : 0;

    return (
      <div key={channel.id} className="discord-channel-wrap">
        <div className={`discord-channel-row ${isSelected ? 'selected' : ''} ${isInVoice ? 'voice-active' : ''} ${hasUnread ? 'unread' : ''}`}>
          <button
            type="button"
            {...dropProps(channel)}
            className="discord-channel-main"
            aria-label={isText ? undefined : channel.name}
            aria-description={occupants ? t('People in voice: {count}', { count: occupants }) : undefined}
            disabled={!isText && voiceBusy}
            onClick={() => (isText ? onSelectText(channel) : onSelectVoice(channel))}
          >
            {hasUnread && <span className="discord-unread-pill" aria-hidden="true" />}
            {isText ? <Hash size={18} className="discord-ch-icon" /> : <VoiceChannelIcon count={occupants}/>}
            <span className="discord-ch-name" dir="auto">{channel.name}</span>
            {!isText && connected && <VoiceDuration startedAt={voiceStarts.get(channel.id)} />}
          </button>
          {!isText && channel.conversationId && (
            <button
              type="button"
              className={`discord-voice-chat-btn ${isSelected ? 'active' : ''}`}
              title={t('Open voice text chat')}
              aria-label={t('Open voice text chat')}
              aria-description={hasUnread ? t('Unread voice messages') : undefined}
              onClick={e => {
                e.stopPropagation();
                onOpenVoiceChat(channel);
              }}
            >
              <MessageSquare size={15} />
              {hasUnread && <i className="discord-mini-unread" />}
            </button>
          )}
        </div>
        {!isText && renderVoiceDetails(channel)}
      </div>
    );
  }

  return (
    <div className="discord-channel-tree">
      {serverCats.map(cat => {
        const isCollapsed = Boolean(collapsed[cat.id]);
        const list = serverChannels.filter(c => c.categoryId === cat.id);
        return (
          <div key={cat.id} className="discord-category-group">
            <div className="discord-category-header">
              <button
                type="button"
                className="discord-category-toggle"
                aria-expanded={!isCollapsed}
                onClick={() => toggleCollapse(cat.id)}
              >
                {isCollapsed ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
                <span dir="auto">{cat.name}</span>
              </button>
              {canManageChannels && (
                <button
                  type="button"
                  className="discord-cat-add"
                  title={t('Add channel')}
                  onClick={() => onAddChannel('text')}
                >
                  <Plus size={14} />
                </button>
              )}
            </div>
            {!isCollapsed && list.map(renderChannel)}
          </div>
        );
      })}

      {(uncategorizedText.length > 0 || serverCats.length === 0) && (
        <div className="discord-category-group">
          <div className="discord-category-header">
            <button
              type="button"
              className="discord-category-toggle"
              aria-expanded={!collapsed[`${server.id}:text`]}
              onClick={() => toggleCollapse(`${server.id}:text`)}
            >
              {collapsed[`${server.id}:text`] ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
              <span>{t('TEXT CHANNELS')}</span>
            </button>
            {canManageChannels && (
              <button
                type="button"
                className="discord-cat-add"
                title={t('Add {kind} channel', { kind: t('Text') })}
                onClick={() => onAddChannel('text')}
              >
                <Plus size={14} />
              </button>
            )}
          </div>
          {!collapsed[`${server.id}:text`] && uncategorizedText.map(renderChannel)}
        </div>
      )}

      {(uncategorizedVoice.length > 0 || serverCats.length === 0) && (
        <div className="discord-category-group">
          <div className="discord-category-header">
            <button
              type="button"
              className="discord-category-toggle"
              aria-expanded={!collapsed[`${server.id}:voice`]}
              onClick={() => toggleCollapse(`${server.id}:voice`)}
            >
              {collapsed[`${server.id}:voice`] ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
              <span>{t('VOICE CHANNELS')}</span>
            </button>
            {canManageChannels && (
              <button
                type="button"
                className="discord-cat-add"
                title={t('Add {kind} channel', { kind: t('Voice') })}
                onClick={() => onAddChannel('voice')}
              >
                <Plus size={14} />
              </button>
            )}
          </div>
          {!collapsed[`${server.id}:voice`] && uncategorizedVoice.map(renderChannel)}
        </div>
      )}

      {canManageChannels && (
        <div className="discord-category-creator">
          {creatingCat ? (
            <form onSubmit={e => { void submitCategory(e); }} className="discord-cat-inline-form">
              <input
                autoFocus
                dir="auto"
                placeholder={t('Category name')}
                value={catName}
                onChange={e => setCatName(e.target.value)}
                maxLength={64}
              />
              <button type="submit" className="primary" disabled={busyCat || !catName.trim()}>{t('Create')}</button>
              <button type="button" className="secondary" onClick={() => { setCreatingCat(false); setCatName(''); }}>{t('Cancel')}</button>
            </form>
          ) : (
            <button type="button" className="discord-new-category-btn" onClick={() => setCreatingCat(true)}>
              <FolderPlus size={14} />
              <span>{t('Create category')}</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}
