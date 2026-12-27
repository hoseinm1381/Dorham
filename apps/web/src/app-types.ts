import type {
  Channel,
  ChannelCategory,
  Message,
  PublicUser,
  Server,
  VoicePresence,
} from '@dorham/contracts';
import { serverUrl } from './api';
import { t as tr } from './i18n';

export type Snapshot = {
  me: PublicUser;
  servers: Server[];
  categories?: ChannelCategory[];
  channels: Channel[];
  dms: {
    id: string;
    user: PublicUser;
    lastMessageAt?: number;
    blocked?: boolean;
    blockedByMe?: boolean;
  }[];
  blockedUsers?: PublicUser[];
  users: PublicUser[];
  deletedUserIds?: string[];
  unread: Record<string, { sequence: number; readSequence: number }>;
  mediaTransport: 'mesh' | 'livekit';
  directCalls?: boolean;
  screenPolicy?: { maxBitrate: number; maxFrameRate: number };
  voicePresence?: VoicePresence[];
  bootstrapVersion?: string;
};

export type UnchangedSnapshot = {
  unchanged: true;
  bootstrapVersion: string;
  voicePresence?: VoicePresence[];
};

export type ModalType = 'server' | 'join' | 'settings' | 'manage' | 'people' | 'diagnostics' | null;

export const missingBrowserShareAudio =
  'Sharing without sound. Enable audio in the browser picker next time.';

export function messageLink(message: Message): string {
  const url = new URL('/', serverUrl() || location.origin);
  url.searchParams.set('conversation', message.conversationId);
  url.searchParams.set('message', message.id);
  return url.href;
}

export function deletedAuthor(id: string): PublicUser {
  return {
    id,
    username: '',
    displayName: tr('Deleted account'),
    bio: '',
    avatar: null,
    status: 'offline',
    deleted: true,
  };
}
